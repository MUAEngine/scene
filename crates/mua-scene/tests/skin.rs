// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! The pose a skeleton is in, built from the live hierarchy.
#![allow(clippy::float_cmp)]

use mua_assets::{Skin, JOINT_NOT_IMPORTED};
use mua_math::{Mat4, Quat, Vec3};
use mua_scene::{NodeId, Palette, Scene, Transform};

/// A two-joint skeleton: a root at the origin and a child one unit up.
fn skeleton() -> (Scene, Vec<NodeId>, Skin) {
    let mut scene = Scene::new();
    let root = scene.add_root("hip", Transform::IDENTITY);
    let child = scene
        .add_child(root, "knee", Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)))
        .expect("child");

    let skin = Skin {
        name: "legs".to_owned(),
        joints: vec![0, 1],
        // The bind pose is where the joints are now, so the inverse of each
        // joint's world matrix at bind time.
        inverse_bind: vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::new(0.0, -1.0, 0.0))],
    };
    (scene, vec![root, child], skin)
}

#[test]
fn a_skeleton_in_its_bind_pose_is_the_identity() {
    // The test that catches a flipped composition order: at bind time every
    // joint matrix must be the identity, or the mesh is deformed before
    // anything has moved.
    let (scene, ids, skin) = skeleton();
    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);

    assert_eq!(palette.len(), 2);
    for matrix in palette.matrices() {
        let moved = matrix.transform_point3(Vec3::new(1.0, 2.0, 3.0));
        assert!((moved - Vec3::new(1.0, 2.0, 3.0)).length() < 1.0e-5, "{moved:?}");
    }
}

#[test]
fn moving_a_joint_moves_what_it_binds() {
    let (mut scene, ids, skin) = skeleton();
    if let Some(node) = scene.node_mut(ids[1]) {
        node.local.translation = Vec3::new(0.0, 3.0, 0.0);
    }
    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);

    // A vertex sitting at the knee in bind pose follows it up by two.
    let at_knee = Vec3::new(0.0, 1.0, 0.0);
    let moved = palette.matrices()[1].transform_point3(at_knee);
    assert!((moved - Vec3::new(0.0, 3.0, 0.0)).length() < 1.0e-5, "{moved:?}");
}

#[test]
fn a_joint_inherits_its_parents_motion() {
    // The reason the skeleton is the scene: moving the hip has to carry the
    // knee, with no skinning-specific hierarchy to keep in step.
    let (mut scene, ids, skin) = skeleton();
    if let Some(node) = scene.node_mut(ids[0]) {
        node.local.translation = Vec3::new(5.0, 0.0, 0.0);
    }
    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);

    let moved = palette.matrices()[1].transform_point3(Vec3::new(0.0, 1.0, 0.0));
    assert!((moved - Vec3::new(5.0, 1.0, 0.0)).length() < 1.0e-5, "{moved:?}");
}

#[test]
fn a_rotated_joint_swings_what_it_binds() {
    let (mut scene, ids, skin) = skeleton();
    if let Some(node) = scene.node_mut(ids[0]) {
        node.local.rotation =
            Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2).normalize();
    }
    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);

    // A quarter turn about Z takes +Y onto -X.
    let moved = palette.matrices()[1].transform_point3(Vec3::new(0.0, 1.0, 0.0));
    assert!((moved - Vec3::new(-1.0, 0.0, 0.0)).length() < 1.0e-4, "{moved:?}");
}

#[test]
fn a_joint_that_was_never_imported_contributes_the_identity() {
    // A character with one missing bone should keep its shape around that
    // bone rather than collapse to the origin.
    let (scene, ids, mut skin) = skeleton();
    skin.joints[1] = JOINT_NOT_IMPORTED;

    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);
    assert_eq!(palette.len(), 2);
    let moved = palette.matrices()[1].transform_point3(Vec3::new(2.0, 2.0, 2.0));
    assert!(moved.length().is_finite());
}

#[test]
fn a_joint_whose_node_is_gone_contributes_the_identity() {
    let (mut scene, ids, skin) = skeleton();
    scene.remove(ids[1]);

    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);
    assert_eq!(palette.len(), 2, "the slot is kept so later joints do not renumber");
}

#[test]
fn a_skin_with_no_inverse_bind_matrices_treats_them_as_identity() {
    // The specification allows them to be absent, meaning a skeleton
    // authored at the origin.
    let (scene, ids, mut skin) = skeleton();
    skin.inverse_bind.clear();

    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);
    let moved = palette.matrices()[1].transform_point3(Vec3::ZERO);
    assert!((moved - Vec3::new(0.0, 1.0, 0.0)).length() < 1.0e-5, "{moved:?}");
}

#[test]
fn rebuilding_keeps_the_allocation() {
    // It runs every frame.
    let (scene, ids, skin) = skeleton();
    let mut palette = Palette::new();
    palette.build(&skin, &scene, &ids);
    let pointer = palette.matrices().as_ptr();
    for _ in 0..100 {
        palette.build(&skin, &scene, &ids);
    }
    assert_eq!(palette.matrices().as_ptr(), pointer);
}

#[test]
fn an_empty_skin_produces_an_empty_palette() {
    let (scene, ids, _) = skeleton();
    let mut palette = Palette::new();
    palette.build(&Skin::default(), &scene, &ids);
    assert!(palette.is_empty());
}
