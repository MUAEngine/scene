// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! Building a scene from an imported file.

use mua_assets::{Mesh, Node, Scene as AssetScene};
use mua_math::{Mat4, Vec3};
use mua_scene::{from_asset_scene, SceneIr};

fn node(name: &str, local: Mat4) -> Node {
    Node { name: name.to_owned(), local, ..Node::default() }
}

/// A torso with one arm, meshes in local space — what the importer now yields.
fn asset_character() -> AssetScene {
    let mesh = |name: &str| Mesh {
        name: name.to_owned(),
        positions: vec![Vec3::ZERO],
        normals: vec![Vec3::Y],
        uvs: vec![mua_math::Vec2::ZERO],
        indices: Vec::new(),
        material: None,
        ..Mesh::default()
    };
    AssetScene {
        meshes: vec![mesh("torso"), mesh("arm")],
        nodes: vec![
            Node {
                children: vec![1],
                meshes: vec![0],
                ..node("torso", Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)))
            },
            Node {
                parent: Some(0),
                meshes: vec![1],
                ..node("arm", Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)))
            },
        ],
        roots: vec![0],
        ..AssetScene::default()
    }
}

#[test]
fn an_imported_hierarchy_becomes_a_scene() {
    let imported = from_asset_scene(&asset_character());
    assert_eq!(imported.scene.len(), 2);
    assert_eq!(imported.meshes.len(), 2);

    let torso = imported.node_ids[0];
    let arm = imported.node_ids[1];
    assert_eq!(imported.scene.node(arm).expect("alive").parent(), Some(torso));
    assert_eq!(imported.scene.node(torso).expect("alive").children(), &[arm]);
    assert_eq!(imported.scene.node(arm).expect("alive").meshes, vec![1]);
}

#[test]
fn the_imported_scene_lowers_to_world_space() {
    // End to end: a file's hierarchy, imported, lowered, placed.
    let imported = from_asset_scene(&asset_character());
    let mut ir = SceneIr::new();
    ir.lower(&imported.scene);

    assert_eq!(ir.len(), 2);
    let arm = ir.items().iter().find(|i| i.mesh == 1).expect("the arm");
    assert_eq!(
        arm.transform.transform_point3(Vec3::ZERO),
        Vec3::new(0.5, 1.0, 0.0),
        "the arm is placed by the torso's transform and its own"
    );
}

#[test]
fn a_child_listed_before_its_parent_still_imports() {
    // glTF does not require nodes to be in any order, so a depth-first import
    // that assumed parents came first would place children at the origin.
    let mut asset = asset_character();
    asset.nodes.swap(0, 1);
    asset.nodes[0].parent = Some(1);
    asset.nodes[0].children.clear();
    asset.nodes[1].parent = None;
    asset.nodes[1].children = vec![0];
    asset.roots = vec![1];

    let imported = from_asset_scene(&asset);
    assert_eq!(imported.scene.len(), 2);
    let child = imported.node_ids[0];
    let world = imported.scene.world_matrix(child).expect("alive");
    assert_eq!(world.transform_point3(Vec3::ZERO), Vec3::new(0.5, 1.0, 0.0));
}

#[test]
fn a_node_no_root_reaches_is_imported_as_a_root() {
    // A malformed file can list one. Dropping it loses geometry silently,
    // which is worse than placing it where the problem is visible.
    let mut asset = asset_character();
    asset.nodes.push(Node { meshes: vec![0], ..node("orphan", Mat4::IDENTITY) });

    let imported = from_asset_scene(&asset);
    assert_eq!(imported.scene.len(), 3);
    let orphan = imported.node_ids[2];
    assert_eq!(imported.scene.node(orphan).expect("alive").parent(), None);
}

#[test]
fn a_cycle_in_an_imported_file_terminates() {
    // Two nodes each claiming the other as a child. Nothing validates this.
    let mut asset = asset_character();
    asset.nodes[1].children = vec![0];
    let imported = from_asset_scene(&asset);
    assert_eq!(imported.scene.len(), 2, "each node imported once");
    // And the result is still a tree, so lowering terminates too.
    let mut ir = SceneIr::new();
    ir.lower(&imported.scene);
    assert_eq!(ir.len(), 2);
}

#[test]
fn an_empty_file_yields_an_empty_scene() {
    let imported = from_asset_scene(&AssetScene::default());
    assert!(imported.scene.is_empty());
    assert!(imported.meshes.is_empty());
}

#[test]
fn bounds_come_from_the_meshes_the_scene_refers_to() {
    let mut asset = asset_character();
    asset.meshes[1].positions = vec![Vec3::new(-1.0, -1.0, -1.0), Vec3::ONE];
    asset.meshes[1].normals = vec![Vec3::Y; 2];
    asset.meshes[1].uvs = vec![mua_math::Vec2::ZERO; 2];

    let imported = from_asset_scene(&asset);
    let mut ir = SceneIr::new();
    ir.lower(&imported.scene);
    let (lo, hi) = ir.bounds(|m| imported.mesh_bounds(m)).expect("bounds");
    // The arm's box, moved to (0.5, 1, 0).
    assert!(hi.x >= 1.5 - 1e-4 && lo.y <= 0.0 + 1e-4, "{lo:?} {hi:?}");
}
