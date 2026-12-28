// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! The hierarchy, the lowering pass, and the ways both can hang.

use mua_math::{Quat, Vec3};
use mua_scene::{Scene, SceneIr, Transform};

fn translated(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_translation(Vec3::new(x, y, z))
}

/// A torso with two arms — the shape of a rigid segmented character, which is
/// what this whole change exists for.
fn character() -> (Scene, [mua_scene::NodeId; 3]) {
    let mut scene = Scene::new();
    let torso = scene.add_root("torso", translated(0.0, 1.0, 0.0));
    let left = scene.add_child(torso, "arm.left", translated(-0.5, 0.0, 0.0)).expect("torso");
    let right = scene.add_child(torso, "arm.right", translated(0.5, 0.0, 0.0)).expect("torso");
    (scene, [torso, left, right])
}

#[test]
fn a_child_moves_with_its_parent() {
    let (mut scene, [torso, left, _]) = character();
    assert_eq!(
        scene.world_matrix(left).expect("alive").transform_point3(Vec3::ZERO),
        Vec3::new(-0.5, 1.0, 0.0)
    );

    scene.node_mut(torso).expect("alive").local = translated(10.0, 1.0, 0.0);
    assert_eq!(
        scene.world_matrix(left).expect("alive").transform_point3(Vec3::ZERO),
        Vec3::new(9.5, 1.0, 0.0),
        "moving the torso must move the arm"
    );
}

#[test]
fn rotating_a_parent_swings_its_children() {
    // The thing a baked hierarchy cannot do, and the reason the importer
    // stopped baking.
    let (mut scene, [torso, left, _]) = character();
    scene.node_mut(torso).expect("alive").local =
        Transform::from_rotation(Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2));
    let p = scene.world_matrix(left).expect("alive").transform_point3(Vec3::ZERO);
    // A quarter turn about +Y takes -X to +Z.
    assert!(p.x.abs() < 1e-5 && (p.z - 0.5).abs() < 1e-5, "{p:?}");
}

#[test]
fn removing_a_node_takes_its_subtree_with_it() {
    // Orphaning instead would leave a node whose parent is gone, which every
    // later walk has to defend against.
    let (mut scene, [torso, left, _]) = character();
    assert_eq!(scene.len(), 3);
    assert_eq!(scene.remove(torso), 3);
    assert_eq!(scene.len(), 0);
    assert!(scene.node(left).is_none(), "the child went with it");
    assert!(scene.roots().is_empty());
}

#[test]
fn a_handle_to_a_removed_node_does_not_resolve_to_its_replacement() {
    // Generational, like every other handle in the engine.
    let mut scene = Scene::new();
    let first = scene.add_root("first", Transform::IDENTITY);
    scene.remove(first);
    let second = scene.add_root("second", Transform::IDENTITY);
    assert!(scene.node(first).is_none(), "the slot was reused, the handle was not");
    assert_eq!(scene.node(second).expect("alive").name, "second");
}

#[test]
fn reparenting_moves_a_subtree() {
    let (mut scene, [torso, left, right]) = character();
    assert!(scene.reparent(left, Some(right)));
    assert_eq!(scene.node(left).expect("alive").parent(), Some(right));
    assert_eq!(scene.node(torso).expect("alive").children(), &[right]);
    assert_eq!(scene.node(right).expect("alive").children(), &[left]);
}

#[test]
fn a_node_cannot_become_its_own_ancestor() {
    // Not a wrong picture — an infinite walk in every pass that touches the
    // scene, and the editor's drag-and-drop will try it on the first day.
    let (mut scene, [torso, left, _]) = character();
    assert!(!scene.reparent(torso, Some(left)), "that would be a cycle");
    assert!(!scene.reparent(torso, Some(torso)), "nor its own parent");
    assert!(scene.is_ancestor(torso, left));
    assert!(!scene.is_ancestor(left, torso));

    // And the scene is still walkable afterwards.
    assert_eq!(scene.iter_depth_first().count(), 3);
}

#[test]
fn reparenting_to_none_makes_a_root() {
    let (mut scene, [_, left, _]) = character();
    assert!(scene.reparent(left, None));
    assert_eq!(scene.node(left).expect("alive").parent(), None);
    assert_eq!(scene.roots().len(), 2);
}

#[test]
fn depth_first_order_is_stable() {
    // An editor's outliner that reorders itself between frames is unusable,
    // and anything built from a scene walk has to be reproducible (NFR-06).
    let (scene, _) = character();
    let first: Vec<_> = scene.iter_depth_first().collect();
    let second: Vec<_> = scene.iter_depth_first().collect();
    assert_eq!(first, second);
    assert_eq!(first.len(), 3);
    let names: Vec<&str> =
        first.iter().map(|id| scene.node(*id).expect("alive").name.as_str()).collect();
    assert_eq!(names, ["torso", "arm.left", "arm.right"]);
}

#[test]
fn hiding_a_parent_hides_what_is_under_it() {
    let (mut scene, [torso, left, _]) = character();
    assert!(scene.is_visible(left));
    scene.node_mut(torso).expect("alive").visible = false;
    assert!(!scene.is_visible(left), "that is what hiding a thing means");
}

// ---------------------------------------------------------------------------
// Lowering
// ---------------------------------------------------------------------------

#[test]
fn lowering_produces_one_item_per_mesh_in_world_space() {
    let (mut scene, [torso, left, right]) = character();
    scene.node_mut(torso).expect("alive").meshes = vec![0];
    scene.node_mut(left).expect("alive").meshes = vec![1];
    scene.node_mut(right).expect("alive").meshes = vec![1];

    let mut ir = SceneIr::new();
    ir.lower(&scene);
    assert_eq!(ir.len(), 3, "the arms share a mesh and are still two items");

    let positions: Vec<Vec3> =
        ir.items().iter().map(|i| i.transform.transform_point3(Vec3::ZERO)).collect();
    assert_eq!(positions[0], Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(positions[1], Vec3::new(-0.5, 1.0, 0.0));
    assert_eq!(positions[2], Vec3::new(0.5, 1.0, 0.0));
}

#[test]
fn lowering_skips_hidden_subtrees() {
    let (mut scene, [torso, left, right]) = character();
    for id in [torso, left, right] {
        scene.node_mut(id).expect("alive").meshes = vec![0];
    }
    let mut ir = SceneIr::new();
    ir.lower(&scene);
    assert_eq!(ir.len(), 3);

    scene.node_mut(torso).expect("alive").visible = false;
    ir.lower(&scene);
    assert!(ir.is_empty(), "hiding the root hides everything");
}

#[test]
fn lowering_reuses_its_storage() {
    // This runs sixty times a second; a renderer that allocates per frame is a
    // renderer with a stutter.
    let (mut scene, [torso, _, _]) = character();
    scene.node_mut(torso).expect("alive").meshes = vec![0];
    let mut ir = SceneIr::new();
    ir.lower(&scene);
    let first = ir.items().as_ptr();
    for _ in 0..100 {
        ir.lower(&scene);
    }
    assert_eq!(ir.items().as_ptr(), first, "the item buffer was reallocated");
}

#[test]
fn a_nodes_normal_matrix_is_not_its_transform_under_non_uniform_scale() {
    // Using the transform for normals tilts them the wrong way, which reads as
    // broken lighting rather than broken geometry.
    let mut scene = Scene::new();
    let id = scene.add_root("squashed", Transform::IDENTITY.with_scale(Vec3::new(1.0, 0.25, 1.0)));
    scene.node_mut(id).expect("alive").meshes = vec![0];

    let mut ir = SceneIr::new();
    ir.lower(&scene);
    let item = ir.items()[0];

    let n = Vec3::new(0.0, 1.0, 1.0).normalize();
    let m = item.normal_matrix;
    let transformed = Vec3::new(
        m[0][0] * n.x + m[1][0] * n.y + m[2][0] * n.z,
        m[0][1] * n.x + m[1][1] * n.y + m[2][1] * n.z,
        m[0][2] * n.x + m[1][2] * n.y + m[2][2] * n.z,
    )
    .normalize();
    assert!(transformed.y > 0.9, "squashing Y should tilt the normal towards Y: {transformed:?}");
}

#[test]
fn lowering_a_deep_chain_is_linear_not_quadratic() {
    // One multiply per node against an already-computed parent, rather than a
    // walk up the chain. The test is that a thousand-deep chain finishes at
    // all — the quadratic version takes a visible moment.
    let mut scene = Scene::new();
    let mut parent = scene.add_root("0", translated(1.0, 0.0, 0.0));
    for i in 1..1_000 {
        parent =
            scene.add_child(parent, &format!("{i}"), translated(1.0, 0.0, 0.0)).expect("alive");
    }
    scene.node_mut(parent).expect("alive").meshes = vec![0];

    let started = std::time::Instant::now();
    let mut ir = SceneIr::new();
    ir.lower(&scene);
    let elapsed = started.elapsed();

    assert_eq!(ir.len(), 1);
    let tip = ir.items()[0].transform.transform_point3(Vec3::ZERO);
    assert!((tip.x - 1000.0).abs() < 0.5, "a thousand unit steps: {tip:?}");
    assert!(elapsed.as_millis() < 200, "lowering took {elapsed:?}");
}

#[test]
fn bounds_cover_a_rotated_box() {
    // Transforming only the two corners of an AABB gives a box that can be far
    // too small once anything is rotated.
    let mut scene = Scene::new();
    let id = scene.add_root(
        "spun",
        Transform::from_rotation(Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_4)),
    );
    scene.node_mut(id).expect("alive").meshes = vec![0];

    let mut ir = SceneIr::new();
    ir.lower(&scene);
    let unit = (Vec3::new(-1.0, -1.0, -1.0), Vec3::ONE);
    let (lo, hi) = ir.bounds(|_| Some(unit)).expect("bounds");
    // A unit cube turned 45 degrees about Y spans sqrt(2) on X and Z.
    assert!(hi.x > 1.3 && lo.x < -1.3, "{lo:?} {hi:?}");
    assert!((hi.y - 1.0).abs() < 1e-4, "and is unchanged on Y");
}

#[test]
fn bounds_of_an_empty_scene_are_none() {
    let ir = SceneIr::new();
    assert!(ir.bounds(|_| Some((Vec3::ZERO, Vec3::ONE))).is_none());
}
