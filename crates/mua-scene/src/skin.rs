// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! Deforming a mesh around a skeleton.
//!
//! The skeleton is the scene. A skin names which nodes are its joints, the
//! animation moves those nodes like any others, and this turns the result into
//! vertices.
//!
//! What lives here is the **pose**: the matrix per joint that takes a
//! bind-pose vertex to where it is now. Deforming vertices with it lives in
//! `mua_render`, because a vertex is the renderer's type and the scene has no
//! business knowing its layout — the same boundary ADR-0013 drew for
//! materials.
//!
//! On the CPU, for the reasons in
//! [ADR-0014](https://github.com/MUAEngine/docs/blob/main/adr/0014-cpu-skinning.md):
//! the alternative is twenty-four bytes on every vertex in the engine — HUD
//! quads and particles included — for a feature almost none of them use.

use mua_assets::{Skin, JOINT_NOT_IMPORTED};
use mua_math::Mat4;

use crate::{NodeId, Scene};

/// One pose: a matrix per joint, taking a bind-pose vertex to where it is now.
///
/// Rebuilt each frame from the hierarchy rather than stored, because a stored
/// pose is a second source of truth for where a character is — and the first
/// one, the scene, is what an editor edits and a clip animates.
#[derive(Clone, Debug, Default)]
pub struct Palette {
    matrices: Vec<Mat4>,
}

impl Palette {
    /// An empty palette.
    #[must_use]
    pub const fn new() -> Self {
        Self { matrices: Vec::new() }
    }

    /// The matrices, one per joint of the skin it was built for.
    #[must_use]
    pub fn matrices(&self) -> &[Mat4] {
        &self.matrices
    }

    /// How many joints.
    #[must_use]
    pub fn len(&self) -> usize {
        self.matrices.len()
    }

    /// `true` when it has none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.matrices.is_empty()
    }

    /// Rebuilds the pose from the scene, keeping the allocation.
    ///
    /// `node_ids` maps the importer's node indices onto live nodes — the same
    /// map a [`crate::Player`] uses, and the same one
    /// [`crate::ImportedScene`] hands out.
    ///
    /// A joint that no longer exists, or that was never imported, contributes
    /// the identity. A character with one missing bone should keep its shape
    /// around that bone rather than collapse to the origin.
    pub fn build(&mut self, skin: &Skin, scene: &Scene, node_ids: &[NodeId]) {
        self.matrices.clear();
        self.matrices.reserve(skin.joints.len());

        for (slot, joint) in skin.joints.iter().enumerate() {
            let inverse_bind = skin.inverse_bind.get(slot).copied().unwrap_or(Mat4::IDENTITY);
            let world = if *joint == JOINT_NOT_IMPORTED {
                None
            } else {
                node_ids
                    .get(*joint)
                    .copied()
                    .filter(|id| *id != NodeId::NONE)
                    .and_then(|id| scene.world_matrix(id))
            };
            // The joint matrix undoes the bind pose, then applies where the
            // joint is now. Composed in that order — the other way puts the
            // mesh inside out, which is a bug you can see and not explain.
            self.matrices.push(world.unwrap_or(Mat4::IDENTITY).mul_mat4(&inverse_bind));
        }
    }
}
