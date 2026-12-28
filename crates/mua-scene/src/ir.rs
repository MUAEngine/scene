// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! The lowered form: flat arrays a renderer can walk without thinking.

use mua_math::{Mat4, Vec3};
use mua_profile as profile;

use crate::scene::{NodeId, Scene};

/// One mesh, placed.
///
/// No parent, no children, no name — everything the hierarchy was for has
/// already happened. What remains is what a draw call needs, plus the node it
/// came from so that a click on a pixel can be traced back to a thing a person
/// can select.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawItem {
    /// World transform.
    pub transform: Mat4,
    /// The normal matrix: the inverse transpose of the upper 3×3.
    ///
    /// Carried rather than recomputed per vertex, and *not* the same matrix as
    /// `transform` the moment a node has non-uniform scale — using the
    /// transform for normals tilts them the wrong way, which reads as broken
    /// lighting rather than broken geometry.
    pub normal_matrix: [[f32; 3]; 3],
    /// Index into the caller's mesh table.
    pub mesh: usize,
    /// The node this came from, for picking and selection.
    pub node: NodeId,
}

/// A whole scene, flattened.
///
/// Reused across frames: [`SceneIr::lower`] clears and refills rather than
/// allocating, because this runs sixty times a second and a renderer that
/// allocates per frame is a renderer with a stutter.
#[derive(Clone, Debug, Default)]
pub struct SceneIr {
    items: Vec<DrawItem>,
    /// World matrices by node slot index, as scratch for the walk.
    world: Vec<Mat4>,
}

impl SceneIr {
    /// An empty IR.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What to draw, in depth-first order.
    #[must_use]
    pub fn items(&self) -> &[DrawItem] {
        &self.items
    }

    /// How many items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// `true` when nothing is drawn.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Flattens `scene` into this IR, reusing its storage.
    ///
    /// One pass, parents before children, so each node's world matrix is one
    /// multiply against an already-computed parent rather than a walk up the
    /// chain. For a tree of depth `d` that is the difference between `O(n)` and
    /// `O(n·d)`.
    ///
    /// Hidden nodes and their descendants are skipped entirely — hiding a
    /// parent hides what is under it, which is what a person means by hiding a
    /// thing.
    pub fn lower(&mut self, scene: &Scene) {
        let _scope = profile::scope("scene.lower");
        self.items.clear();
        self.world.clear();
        self.world.resize(scene.slot_count(), Mat4::IDENTITY);

        let mut visited = 0_usize;
        for id in scene.iter_depth_first() {
            let Some(node) = scene.node(id) else {
                continue;
            };
            visited += 1;

            let local = node.local.matrix();
            let world = match node.parent() {
                // The parent was visited first — depth-first order guarantees
                // it — so its world matrix is already in the scratch array.
                Some(parent) => self.world[parent.index as usize].mul_mat4(&local),
                None => local,
            };
            self.world[id.index as usize] = world;

            if !node.visible {
                // Skipping the subtree would need the walk to know about it;
                // instead every descendant checks the chain, which `Scene` can
                // answer directly. Cheaper than it looks: a hidden subtree is
                // usually small, and the common case is one check.
                continue;
            }
            if node.meshes.is_empty() || !scene.is_visible(id) {
                continue;
            }

            let normal_matrix = normal_matrix(&world);
            for &mesh in &node.meshes {
                self.items.push(DrawItem { transform: world, normal_matrix, mesh, node: id });
            }
        }
        profile::counter("scene.nodes_visited").add(visited as u64);
        profile::counter("scene.draw_items").add(self.items.len() as u64);
    }

    /// World-space bounds of the lowered items, given a way to bound a mesh.
    ///
    /// The mesh table is the caller's, so the bound of one mesh is a callback
    /// rather than something this crate can look up.
    #[must_use]
    pub fn bounds(
        &self,
        mesh_bounds: impl Fn(usize) -> Option<(Vec3, Vec3)>,
    ) -> Option<(Vec3, Vec3)> {
        let mut result: Option<(Vec3, Vec3)> = None;
        for item in &self.items {
            let Some((lo, hi)) = mesh_bounds(item.mesh) else {
                continue;
            };
            // All eight corners, because a rotated box's extent is not its
            // transformed extent — transforming only the two corners of an
            // AABB gives a box that can be far too small.
            for i in 0..8 {
                let corner = Vec3::new(
                    if i & 1 == 0 { lo.x } else { hi.x },
                    if i & 2 == 0 { lo.y } else { hi.y },
                    if i & 4 == 0 { lo.z } else { hi.z },
                );
                let p = item.transform.transform_point3(corner);
                result = Some(match result {
                    None => (p, p),
                    Some((min, max)) => (min.min(p), max.max(p)),
                });
            }
        }
        result
    }
}

/// Inverse transpose of a matrix's upper 3×3.
fn normal_matrix(m: &Mat4) -> [[f32; 3]; 3] {
    let c = m.to_cols_array();
    let basis = [[c[0], c[1], c[2]], [c[4], c[5], c[6]], [c[8], c[9], c[10]]];
    let cofactor = [
        [
            basis[1][1] * basis[2][2] - basis[1][2] * basis[2][1],
            basis[1][2] * basis[2][0] - basis[1][0] * basis[2][2],
            basis[1][0] * basis[2][1] - basis[1][1] * basis[2][0],
        ],
        [
            basis[0][2] * basis[2][1] - basis[0][1] * basis[2][2],
            basis[0][0] * basis[2][2] - basis[0][2] * basis[2][0],
            basis[0][1] * basis[2][0] - basis[0][0] * basis[2][1],
        ],
        [
            basis[0][1] * basis[1][2] - basis[0][2] * basis[1][1],
            basis[0][2] * basis[1][0] - basis[0][0] * basis[1][2],
            basis[0][0] * basis[1][1] - basis[0][1] * basis[1][0],
        ],
    ];
    let det =
        basis[0][0] * cofactor[0][0] + basis[0][1] * cofactor[0][1] + basis[0][2] * cofactor[0][2];
    if det.abs() < 1.0e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let inv = 1.0 / det;
    let mut out = [[0.0_f32; 3]; 3];
    for c in 0..3 {
        for r in 0..3 {
            out[c][r] = cofactor[c][r] * inv;
        }
    }
    out
}
