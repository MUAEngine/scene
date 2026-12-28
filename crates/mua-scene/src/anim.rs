// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! Playing a clip against a live hierarchy.
//!
//! The clip and its sampling live in `mua_assets`, because that is where the
//! file is read. What belongs here is the half that needs a scene: advancing
//! time, and writing sampled values into nodes.
//!
//! ```
//! use mua_assets::anim::Clip;
//! use mua_scene::{Player, Scene, Transform};
//!
//! let mut scene = Scene::new();
//! let root = scene.add_root("root", Transform::IDENTITY);
//! let clip = Clip::default();
//!
//! let mut player = Player::new().looping(true);
//! player.advance(&clip, 1.0 / 60.0);
//! player.apply(&clip, &mut scene, &[root]);
//! ```
//!
//! # Only what the clip drives
//!
//! A channel writes one component — translation, rotation or scale — and
//! leaves the rest of the node's transform alone. A clip that only rotates a
//! turret must not reset where the turret is, and a player that wrote a whole
//! `Transform` would do exactly that.

use mua_assets::anim::{Channel, Clip, Path};

use crate::{NodeId, Scene};

/// Where a clip is in time, and how it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    time: f32,
    speed: f32,
    looping: bool,
    finished: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    /// A player at the start, playing forward once.
    #[must_use]
    pub const fn new() -> Self {
        Self { time: 0.0, speed: 1.0, looping: false, finished: false }
    }

    /// Whether it starts again at the end.
    #[must_use]
    pub const fn looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// How fast it plays. Negative runs it backwards.
    #[must_use]
    pub const fn with_speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Where it is, in seconds.
    #[must_use]
    pub const fn time(&self) -> f32 {
        self.time
    }

    /// Moves to a time directly, without playing through what is between.
    pub fn set_time(&mut self, time: f32) {
        self.time = if time.is_finite() { time } else { 0.0 };
        self.finished = false;
    }

    /// Back to the beginning.
    pub fn restart(&mut self) {
        self.time = 0.0;
        self.finished = false;
    }

    /// Changes the playback rate.
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = if speed.is_finite() { speed } else { 0.0 };
    }

    /// `true` when a non-looping clip has reached its end.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    /// Advances by `dt` seconds of wall time.
    ///
    /// A non-finite `dt` is ignored rather than integrated: one NaN here puts
    /// the clip at NaN forever, and every node it drives with it.
    pub fn advance(&mut self, clip: &Clip, dt: f32) {
        if !dt.is_finite() {
            return;
        }
        let duration = clip.duration();
        self.time += dt * self.speed;

        if duration <= 0.0 {
            self.time = 0.0;
            self.finished = true;
            return;
        }
        if self.looping {
            self.time = clip.wrap(self.time);
            return;
        }
        // Clamped at both ends, because a negative speed runs a clip
        // backwards and it has to stop at the start the same way.
        if self.time >= duration {
            self.time = duration;
            self.finished = true;
        } else if self.time <= 0.0 {
            self.time = 0.0;
            self.finished = self.speed < 0.0;
        }
    }

    /// Writes the clip's value at the current time into the scene.
    ///
    /// `node_ids` maps the clip's node indices — which are the importer's —
    /// onto live nodes, and is exactly [`crate::ImportedScene::node_ids`]. A
    /// channel naming a node outside that map, or a node that has since been
    /// removed, is skipped: an animation outliving a node it drove is
    /// ordinary, and a panic for it would take the game down.
    ///
    /// Returns how many channels were applied, which is what a test asserts on
    /// and what tells a tool that a clip and a model do not belong together.
    pub fn apply(&self, clip: &Clip, scene: &mut Scene, node_ids: &[NodeId]) -> usize {
        Self::apply_at(clip, self.time, scene, node_ids)
    }

    /// [`Player::apply`] at an arbitrary time, without a player.
    ///
    /// For a tool that scrubs a timeline, where the time comes from a slider
    /// rather than from a clock.
    pub fn apply_at(clip: &Clip, time: f32, scene: &mut Scene, node_ids: &[NodeId]) -> usize {
        let mut applied = 0;
        for channel in &clip.channels {
            let Some(id) = node_ids.get(channel.node).copied() else { continue };
            if id == NodeId::NONE {
                continue;
            }
            let Some(node) = scene.node_mut(id) else { continue };
            if Self::write(channel, time, node) {
                applied += 1;
            }
        }
        applied
    }

    /// Writes one channel into one node. `true` when it had a value.
    fn write(channel: &Channel, time: f32, node: &mut crate::Node) -> bool {
        match channel.path {
            Path::Translation => match channel.sample_vec3(time) {
                Some(value) => {
                    node.local.translation = value;
                    true
                }
                None => false,
            },
            Path::Scale => match channel.sample_vec3(time) {
                Some(value) => {
                    node.local.scale = value;
                    true
                }
                None => false,
            },
            Path::Rotation => match channel.sample_quat(time) {
                Some(value) => {
                    node.local.rotation = value;
                    true
                }
                None => false,
            },
        }
    }
}
