// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! What a world *is*: a transform hierarchy, and the pass that flattens it.
//!
//! # The one decision this crate exists to make
//!
//! A hierarchy is an **authoring and animation** structure. A gun is attached
//! to a hand; a rigid segmented character — which is what a 1990s arcade
//! shooter's enemies are made of — is a torso with limbs hanging off it. None
//! of that survives being baked into vertices.
//!
//! A renderer wants none of it. It wants a flat list of "draw this mesh with
//! this matrix", bucketed the way the hardware likes.
//!
//! So both exist, and the boundary between them is a **lowering pass**:
//!
//! ```text
//! Scene  (tree, edited and animated)
//!   →  lower()  once per frame
//!   →  SceneIr  (flat arrays, no parents, world matrices)
//!   →  renderer
//! ```
//!
//! This is [Mitsuba 3's `SceneIR`](https://github.com/MUAEngine/study/blob/main/teardowns/mitsuba3.md)
//! arrangement, read at source level and adopted deliberately: their four
//! acceleration backends consume a lowered description and none of them walks
//! the scene. Ours is the same shape for the same reason.
//!
//! # What it is not
//!
//! Not an ECS. [`mua_core`](https://github.com/MUAEngine/core)'s archetype
//! world is where per-entity *behaviour* data lives, and it is deliberately
//! flat and parentless because that is what makes it fast. This is the small,
//! pointer-chasing, human-facing structure next to it — a few thousand nodes
//! that a person arranges, not a million that a system iterates.
//!
//! ```
//! use mua_math::Vec3;
//! use mua_scene::{Scene, Transform};
//!
//! let mut scene = Scene::new();
//! let torso = scene.add_root("torso", Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)));
//! let arm = scene.add_child(torso, "arm", Transform::from_translation(Vec3::new(0.5, 0.0, 0.0)))
//!     .expect("the torso exists");
//!
//! let world = scene.world_matrix(arm).expect("alive");
//! assert_eq!(world.transform_point3(Vec3::ZERO), Vec3::new(0.5, 1.0, 0.0));
//! ```

mod anim;
pub mod format;
mod import;
mod ir;
mod scene;
mod skin;
mod transform;

pub use anim::Player;
pub use format::{DocNode, Document, ModelRef, Reference, SceneError};
pub use import::{from_asset_scene, ImportedScene};
pub use ir::{DrawItem, SceneIr};
pub use scene::{Node, NodeId, Scene};
pub use skin::Palette;
pub use transform::Transform;
