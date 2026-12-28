// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! Playing a clip against a live hierarchy.
#![allow(clippy::float_cmp)]

use mua_assets::anim::{Channel, Clip, Interpolation, Path};
use mua_math::{Quat, Vec3};
use mua_scene::{NodeId, Player, Scene, Transform};

/// A clip that slides node `index` from the origin to x = 10 over one second.
fn slide(index: usize) -> Clip {
    Clip {
        name: "slide".to_owned(),
        channels: vec![Channel {
            node: index,
            path: Path::Translation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 10.0, 0.0, 0.0],
        }],
    }
}

#[test]
fn applying_a_clip_moves_the_node_it_names() {
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);
    let clip = slide(0);

    let mut player = Player::new();
    player.set_time(0.5);
    assert_eq!(player.apply(&clip, &mut scene, &[root]), 1);
    assert_eq!(scene.node(root).expect("alive").local.translation, Vec3::new(5.0, 0.0, 0.0));
}

#[test]
fn a_clip_only_writes_what_it_drives() {
    // A clip that rotates a turret must not reset where the turret is.
    let mut scene = Scene::new();
    let root = scene.add_root("turret", Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)));
    if let Some(node) = scene.node_mut(root) {
        node.local.scale = Vec3::new(2.0, 2.0, 2.0);
    }

    let clip = Clip {
        name: "spin".to_owned(),
        channels: vec![Channel {
            node: 0,
            path: Path::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0],
        }],
    };
    Player::new().apply(&clip, &mut scene, &[root]);

    let node = scene.node(root).expect("alive");
    assert_eq!(node.local.translation, Vec3::new(1.0, 2.0, 3.0), "position untouched");
    assert_eq!(node.local.scale, Vec3::new(2.0, 2.0, 2.0), "scale untouched");
}

#[test]
fn animating_a_parent_carries_its_children() {
    // The whole reason animation drives the hierarchy rather than the meshes.
    let mut scene = Scene::new();
    let parent = scene.add_root("parent", Transform::IDENTITY);
    let child = scene
        .add_child(parent, "child", Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)))
        .expect("child");

    let mut player = Player::new();
    player.set_time(1.0);
    player.apply(&slide(0), &mut scene, &[parent, child]);

    let world = scene.world_matrix(child).expect("alive").transform_point3(Vec3::ZERO);
    assert_eq!(world, Vec3::new(10.0, 1.0, 0.0));
}

#[test]
fn a_looping_player_wraps_and_never_finishes() {
    let clip = slide(0);
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);

    let mut player = Player::new().looping(true);
    for _ in 0..90 {
        player.advance(&clip, 1.0 / 60.0);
    }
    assert!(!player.is_finished());
    assert!(player.time() > 0.4 && player.time() < 0.6, "wrapped to {}", player.time());

    player.apply(&clip, &mut scene, &[root]);
    let x = scene.node(root).expect("alive").local.translation.x;
    assert!(x > 4.0 && x < 6.0, "{x}");
}

#[test]
fn a_one_shot_player_stops_at_the_end_and_says_so() {
    let clip = slide(0);
    let mut player = Player::new();
    for _ in 0..120 {
        player.advance(&clip, 1.0 / 60.0);
    }
    assert_eq!(player.time(), 1.0, "clamped, not run past");
    assert!(player.is_finished());
}

#[test]
fn a_negative_speed_runs_backwards_and_stops_at_the_start() {
    // A clip played in reverse has to stop at its start the same way a
    // forward one stops at its end.
    let clip = slide(0);
    let mut player = Player::new().with_speed(-1.0);
    player.set_time(1.0);
    for _ in 0..120 {
        player.advance(&clip, 1.0 / 60.0);
    }
    assert_eq!(player.time(), 0.0);
    assert!(player.is_finished());
}

#[test]
fn speed_scales_the_clock() {
    let clip = slide(0);
    let mut fast = Player::new().with_speed(2.0);
    fast.advance(&clip, 0.25);
    assert_eq!(fast.time(), 0.5);
}

#[test]
fn a_broken_timestep_is_ignored_rather_than_poisoning_the_clock() {
    // One NaN here puts the clip at NaN forever, and every node it drives.
    let clip = slide(0);
    let mut player = Player::new();
    player.advance(&clip, 0.25);
    player.advance(&clip, f32::NAN);
    assert_eq!(player.time(), 0.25);
}

#[test]
fn a_zero_length_clip_finishes_immediately_without_dividing_by_its_length() {
    let mut player = Player::new().looping(true);
    player.advance(&Clip::default(), 1.0);
    assert_eq!(player.time(), 0.0);
    assert!(player.is_finished());
}

#[test]
fn a_channel_naming_a_node_that_is_not_there_is_skipped() {
    // An animation outliving a node it drove is ordinary; a panic for it
    // would take the game down.
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);

    // Past the end of the map.
    assert_eq!(Player::new().apply(&slide(7), &mut scene, &[root]), 0);
    // Mapped to nothing — which is what the importer writes for a node it
    // did not create.
    assert_eq!(Player::new().apply(&slide(0), &mut scene, &[NodeId::NONE]), 0);
    // Mapped to a node that has since been removed.
    scene.remove(root);
    assert_eq!(Player::new().apply(&slide(0), &mut scene, &[root]), 0);
}

#[test]
fn applying_the_same_time_twice_gives_the_same_result() {
    // Sampling must not accumulate: a player that added deltas would drift
    // whenever a frame was repeated or the time was scrubbed backwards.
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);
    let clip = slide(0);

    Player::apply_at(&clip, 0.3, &mut scene, &[root]);
    let once = scene.node(root).expect("alive").local.translation;
    for _ in 0..10 {
        Player::apply_at(&clip, 0.3, &mut scene, &[root]);
    }
    assert_eq!(scene.node(root).expect("alive").local.translation, once);
}

#[test]
fn scrubbing_backwards_lands_where_playing_forwards_did() {
    // What a timeline in an editor needs.
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);
    let clip = slide(0);

    Player::apply_at(&clip, 0.25, &mut scene, &[root]);
    let forward = scene.node(root).expect("alive").local.translation;
    Player::apply_at(&clip, 0.9, &mut scene, &[root]);
    Player::apply_at(&clip, 0.25, &mut scene, &[root]);
    assert_eq!(scene.node(root).expect("alive").local.translation, forward);
}

#[test]
fn a_rotation_channel_writes_a_unit_quaternion() {
    // A quaternion that drifts off unit length skews the mesh it rotates.
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);
    let quarter = std::f32::consts::FRAC_PI_4;
    let clip = Clip {
        name: String::new(),
        channels: vec![Channel {
            node: 0,
            path: Path::Rotation,
            interpolation: Interpolation::Linear,
            times: vec![0.0, 1.0],
            values: vec![
                0.0,
                0.0,
                0.0,
                1.0, //
                0.0,
                quarter.sin(),
                0.0,
                quarter.cos(),
            ],
        }],
    };
    for t in [0.0, 0.3, 0.5, 0.77, 1.0] {
        Player::apply_at(&clip, t, &mut scene, &[root]);
        let q: Quat = scene.node(root).expect("alive").local.rotation;
        assert!((q.length() - 1.0).abs() < 1.0e-4, "at {t}: {}", q.length());
    }
}

#[test]
fn several_channels_on_one_node_all_apply() {
    let mut scene = Scene::new();
    let root = scene.add_root("box", Transform::IDENTITY);
    let clip = Clip {
        name: String::new(),
        channels: vec![
            Channel {
                node: 0,
                path: Path::Translation,
                interpolation: Interpolation::Linear,
                times: vec![0.0, 1.0],
                values: vec![0.0, 0.0, 0.0, 4.0, 0.0, 0.0],
            },
            Channel {
                node: 0,
                path: Path::Scale,
                interpolation: Interpolation::Linear,
                times: vec![0.0, 1.0],
                values: vec![1.0, 1.0, 1.0, 3.0, 3.0, 3.0],
            },
        ],
    };
    assert_eq!(Player::apply_at(&clip, 1.0, &mut scene, &[root]), 2);
    let node = scene.node(root).expect("alive");
    assert_eq!(node.local.translation, Vec3::new(4.0, 0.0, 0.0));
    assert_eq!(node.local.scale, Vec3::new(3.0, 3.0, 3.0));
}
