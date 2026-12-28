// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! A transform as translation, rotation and scale.

use mua_math::{Mat4, Quat, Vec3};

/// Position, orientation and scale, kept separately.
///
/// # Why not a matrix
///
/// A matrix is what the GPU wants and the wrong thing to *edit*. Scale and
/// rotation are entangled in it, so a slider that drags "rotation" has to
/// decompose, change and recompose — and decomposition is lossy the moment
/// shear appears, which it does after enough recompositions. Animation has the
/// same problem: interpolating two matrices is not interpolating two poses.
///
/// So the scene stores TRS and multiplies out on demand, and the matrix form
/// exists only downstream of that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Position.
    pub translation: Vec3,
    /// Orientation. Kept normalized by the setters.
    pub rotation: Quat,
    /// Scale per axis.
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    /// No translation, no rotation, unit scale.
    pub const IDENTITY: Self =
        Self { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };

    /// A transform at a position.
    #[must_use]
    pub fn from_translation(translation: Vec3) -> Self {
        Self { translation, ..Self::IDENTITY }
    }

    /// A transform with a rotation.
    #[must_use]
    pub fn from_rotation(rotation: Quat) -> Self {
        Self { rotation: rotation.normalize(), ..Self::IDENTITY }
    }

    /// A uniform scale.
    #[must_use]
    pub fn from_scale(scale: f32) -> Self {
        Self { scale: Vec3::new(scale, scale, scale), ..Self::IDENTITY }
    }

    /// Sets the translation.
    #[must_use]
    pub fn with_translation(mut self, translation: Vec3) -> Self {
        self.translation = translation;
        self
    }

    /// Sets the rotation, normalized.
    #[must_use]
    pub fn with_rotation(mut self, rotation: Quat) -> Self {
        self.rotation = rotation.normalize();
        self
    }

    /// Sets the scale.
    #[must_use]
    pub fn with_scale(mut self, scale: Vec3) -> Self {
        self.scale = scale;
        self
    }

    /// The matrix this transform describes.
    #[must_use]
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// Best-effort decomposition of a matrix.
    ///
    /// **Lossy for shear**, which a matrix can express and this cannot. A
    /// sheared matrix comes back as the nearest unsheared transform rather
    /// than an error, because the caller is usually an importer handling a file
    /// that should not have contained shear, and refusing the whole model over
    /// one node helps nobody.
    ///
    /// A negative determinant — a mirrored transform — puts the sign on the X
    /// axis by convention. There is no way to tell which axis was mirrored from
    /// the matrix alone, and picking one consistently at least makes it
    /// reproducible.
    #[must_use]
    pub fn from_matrix(m: &Mat4) -> Self {
        let c = m.to_cols_array();
        let translation = Vec3::new(c[12], c[13], c[14]);
        let x = Vec3::new(c[0], c[1], c[2]);
        let y = Vec3::new(c[4], c[5], c[6]);
        let z = Vec3::new(c[8], c[9], c[10]);

        let mut scale = Vec3::new(x.length(), y.length(), z.length());
        if x.cross(y).dot(z) < 0.0 {
            scale.x = -scale.x;
        }

        let safe = |v: Vec3, s: f32| {
            if s.abs() > 1.0e-8 {
                v / s
            } else {
                Vec3::ZERO
            }
        };
        let bx = safe(x, scale.x);
        let by = safe(y, scale.y);
        let bz = safe(z, scale.z);

        Self { translation, rotation: quat_from_basis(bx, by, bz), scale }
    }

    /// This transform applied after `parent`.
    ///
    /// Composition goes through matrices rather than composing TRS directly,
    /// because a parent's non-uniform scale and a child's rotation do not
    /// produce a TRS at all — they produce shear. Composing TRS would silently
    /// discard it; this keeps it until the decomposition says otherwise.
    #[must_use]
    pub fn then(&self, parent: &Self) -> Mat4 {
        parent.matrix().mul_mat4(&self.matrix())
    }
}

/// A quaternion from three orthonormal basis vectors.
///
/// Shepperd's method: pick the largest of the four possible denominators, so
/// the division is never by something near zero. The naive formula divides by
/// `sqrt(1 + trace)`, which collapses at a 180-degree rotation — a case that
/// turns up as soon as anything faces backwards.
fn quat_from_basis(x: Vec3, y: Vec3, z: Vec3) -> Quat {
    let (m00, m01, m02) = (x.x, x.y, x.z);
    let (m10, m11, m12) = (y.x, y.y, y.z);
    let (m20, m21, m22) = (z.x, z.y, z.z);
    let trace = m00 + m11 + m22;

    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        Quat::new((m12 - m21) / s, (m20 - m02) / s, (m01 - m10) / s, 0.25 * s)
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        Quat::new(0.25 * s, (m10 + m01) / s, (m20 + m02) / s, (m12 - m21) / s)
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        Quat::new((m10 + m01) / s, 0.25 * s, (m21 + m12) / s, (m20 - m02) / s)
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        Quat::new((m20 + m02) / s, (m21 + m12) / s, 0.25 * s, (m01 - m10) / s)
    };
    if q.length_squared() > 1.0e-12 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_transform_is_the_identity_matrix() {
        assert!(Transform::IDENTITY.matrix().approx_eq(&Mat4::IDENTITY));
    }

    #[test]
    fn a_transform_round_trips_through_a_matrix() {
        for t in [
            Transform::from_translation(Vec3::new(1.0, -2.0, 3.0)),
            Transform::from_rotation(Quat::from_axis_angle(Vec3::Y, 0.7)),
            Transform::from_scale(2.5),
            Transform::IDENTITY
                .with_translation(Vec3::new(4.0, 5.0, 6.0))
                .with_rotation(Quat::from_axis_angle(Vec3::new(1.0, 2.0, 3.0).normalize(), 1.1))
                .with_scale(Vec3::new(2.0, 3.0, 0.5)),
        ] {
            let back = Transform::from_matrix(&t.matrix());
            assert!(back.matrix().approx_eq(&t.matrix()), "{t:?} came back as {back:?}");
        }
    }

    #[test]
    fn a_half_turn_decomposes_without_dividing_by_zero() {
        // The naive quaternion-from-matrix formula divides by sqrt(1 + trace),
        // which collapses at 180 degrees — a case that turns up the moment
        // something faces backwards.
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            let t = Transform::from_rotation(Quat::from_axis_angle(axis, std::f32::consts::PI));
            let back = Transform::from_matrix(&t.matrix());
            assert!(back.rotation.length().is_finite());
            let point = Vec3::new(1.0, 2.0, 3.0);
            let a = t.matrix().transform_point3(point);
            let b = back.matrix().transform_point3(point);
            assert!((a - b).length() < 1.0e-4, "about {axis:?}: {a:?} against {b:?}");
        }
    }

    #[test]
    fn a_mirrored_matrix_decomposes_to_a_negative_scale() {
        // There is no way to tell which axis was mirrored, so the sign goes on
        // X by convention — reproducible rather than correct, which is the best
        // available.
        let mirrored = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let t = Transform::from_matrix(&mirrored);
        assert!(t.scale.x < 0.0, "{t:?}");
        assert!(t.matrix().approx_eq(&mirrored), "and it still round-trips");
    }

    #[test]
    fn a_degenerate_matrix_decomposes_without_nan() {
        // Scale zero on an axis — a flattened node, which exporters emit.
        let t = Transform::from_matrix(&Mat4::from_scale(Vec3::new(1.0, 0.0, 1.0)));
        assert!(t.scale.y.abs() < 1.0e-6);
        assert!(t.rotation.length().is_finite());
        assert!(t.translation.x.is_finite());
    }

    #[test]
    fn composition_applies_the_child_inside_the_parent() {
        let parent = Transform::from_translation(Vec3::new(10.0, 0.0, 0.0))
            .with_scale(Vec3::new(2.0, 2.0, 2.0));
        let child = Transform::from_translation(Vec3::new(1.0, 0.0, 0.0));
        let world = child.then(&parent);
        assert_eq!(world.transform_point3(Vec3::ZERO), Vec3::new(12.0, 0.0, 0.0));
    }

    #[test]
    fn rotation_setters_normalize() {
        // An unnormalized quaternion scales everything it touches, which looks
        // like a scale bug rather than a rotation one.
        let t = Transform::from_rotation(Quat::new(0.0, 0.0, 0.0, 5.0));
        assert!((t.rotation.length() - 1.0).abs() < 1.0e-6);
    }
}
