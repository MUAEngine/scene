// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! Turning an imported file into a scene.

use std::collections::HashSet;

use mua_assets::{Material, Mesh, Scene as AssetScene};

use crate::scene::{NodeId, Scene};
use crate::transform::Transform;

/// A scene with the meshes and materials it refers to.
///
/// [`Scene`] stores mesh *indices* and does not own meshes, because a scene
/// outlives any one file and the same mesh is shared between nodes. This pairs
/// the two for the common case: one file, loaded, ready to draw.
pub struct ImportedScene {
    /// The hierarchy.
    pub scene: Scene,
    /// Meshes, in node-local space, indexed by [`crate::Node::meshes`].
    pub meshes: Vec<Mesh>,
    /// Materials, indexed by [`mua_assets::Mesh::material`].
    pub materials: Vec<Material>,
    /// Images the materials refer to.
    pub images: Vec<mua_assets::Image>,
    /// Which [`NodeId`] each imported node index became.
    pub node_ids: Vec<NodeId>,
}

impl ImportedScene {
    /// The bounds of one mesh, for [`crate::SceneIr::bounds`].
    #[must_use]
    pub fn mesh_bounds(&self, index: usize) -> Option<(mua_math::Vec3, mua_math::Vec3)> {
        self.meshes.get(index).and_then(Mesh::bounds)
    }
}

/// Builds a scene from an imported file.
///
/// The hierarchy comes across as it was written: node transforms are
/// decomposed into [`Transform`], which is lossy only for shear — see
/// [`Transform::from_matrix`]. Meshes stay in node-local space, which is the
/// whole reason the importer stopped flattening.
///
/// A node whose parent was not imported — which a malformed file can
/// describe — becomes a root rather than being dropped, because losing
/// geometry silently is worse than placing it at the origin.
#[must_use]
pub fn from_asset_scene(asset: &AssetScene) -> ImportedScene {
    let mut scene = Scene::new();
    let mut node_ids: Vec<NodeId> = vec![NodeId::NONE; asset.nodes.len()];

    // Breadth-first over the imported hierarchy, so a parent always exists
    // before its children ask for it. The file's own order does not guarantee
    // that: glTF nodes may list a child before its parent.
    let mut queue: Vec<(usize, Option<NodeId>)> =
        asset.roots.iter().map(|root| (*root, None)).collect();
    let mut seen: HashSet<usize> = HashSet::new();
    let mut head = 0;

    while head < queue.len() {
        let (index, parent) = queue[head];
        head += 1;
        if !seen.insert(index) {
            // A node reachable twice would otherwise be imported twice, and a
            // cycle would never terminate.
            continue;
        }
        let Some(node) = asset.nodes.get(index) else {
            continue;
        };

        let local = Transform::from_matrix(&node.local);
        let id = match parent {
            Some(parent) => scene.add_child(parent, &node.name, local),
            None => Some(scene.add_root(&node.name, local)),
        };
        let Some(id) = id else {
            continue;
        };
        node_ids[index] = id;

        if let Some(scene_node) = scene.node_mut(id) {
            scene_node.meshes.clone_from(&node.meshes);
        }
        for &child in &node.children {
            queue.push((child, Some(id)));
        }
    }

    // Anything the roots did not reach. A file that lists a node but places it
    // nowhere is malformed; importing it at the origin keeps the geometry
    // visible, which is what makes the problem findable.
    for (index, node) in asset.nodes.iter().enumerate() {
        if node_ids[index] != NodeId::NONE {
            continue;
        }
        let id = scene.add_root(&node.name, Transform::from_matrix(&node.local));
        node_ids[index] = id;
        if let Some(scene_node) = scene.node_mut(id) {
            scene_node.meshes.clone_from(&node.meshes);
        }
    }

    ImportedScene {
        scene,
        meshes: asset.meshes.clone(),
        materials: asset.materials.clone(),
        images: asset.images.clone(),
        node_ids,
    }
}
