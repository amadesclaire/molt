//! 2D affine transforms.

use std::ops::{Mul, MulAssign};

use crate::geometry::{Offset, Rect, lerp};

/// A 2D affine transform.
///
/// Stored as six coefficients `[a, b, c, d, e, f]` that map a point with
///
/// ```text
/// x' = a * x + c * y + e
/// y' = b * x + d * y + f
/// ```
///
/// which is the 3x3 matrix
///
/// ```text
/// | a c e |
/// | b d f |
/// | 0 0 1 |
/// ```
///
/// Flutter uses a 4x4 matrix for transforms. molt is 2D-only for now, so
/// perspective is out of scope.
///
/// # Composition order
///
/// `a * b` is the matrix product, so it applies `b` first and then `a`:
/// `(a * b).transform_point(p) == a.transform_point(b.transform_point(p))`.
/// [`then`](Self::then) reads the other way round: `a.then(b)` applies `a`
/// first and then `b`, and equals `b * a`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    coeffs: [f64; 6],
}

impl Affine {
    /// The transform that leaves every point where it is.
    pub const IDENTITY: Self = Self::new([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// Creates a transform from its coefficients `[a, b, c, d, e, f]`.
    pub const fn new(coeffs: [f64; 6]) -> Self {
        Self { coeffs }
    }

    /// A translation by `offset`.
    pub const fn translate(offset: Offset) -> Self {
        Self::new([1.0, 0.0, 0.0, 1.0, offset.dx, offset.dy])
    }

    /// A scale about the origin by `sx` horizontally and `sy` vertically.
    pub const fn scale(sx: f64, sy: f64) -> Self {
        Self::new([sx, 0.0, 0.0, sy, 0.0, 0.0])
    }

    /// A rotation about the origin by `radians`.
    ///
    /// The y axis points down, so a positive angle turns clockwise on screen,
    /// as in Flutter.
    pub fn rotate(radians: f64) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new([cos, sin, -sin, cos, 0.0, 0.0])
    }

    /// The coefficients `[a, b, c, d, e, f]`.
    pub const fn coeffs(self) -> [f64; 6] {
        self.coeffs
    }

    /// Applies `self` first and then `other`. Equal to `other * self`.
    pub fn then(self, other: Self) -> Self {
        other * self
    }

    /// Applies `self` first and then a translation by `offset`.
    ///
    /// Equal to `Affine::translate(offset) * self`. Only the translation
    /// coefficients change. The name follows `kurbo`, where "pre" refers to
    /// the side of the matrix product the translation lands on.
    pub fn pre_translate(self, offset: Offset) -> Self {
        let [a, b, c, d, e, f] = self.coeffs;
        Self::new([a, b, c, d, e + offset.dx, f + offset.dy])
    }

    /// The determinant of the linear part, `a * d - b * c`.
    ///
    /// Its absolute value is the factor by which the transform scales areas.
    pub fn determinant(self) -> f64 {
        let [a, b, c, d, _, _] = self.coeffs;
        a * d - b * c
    }

    /// The transform that undoes this one.
    ///
    /// Returns `None` when the transform is not invertible: the determinant
    /// is zero or not finite, or the result would not be finite.
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let [a, b, c, d, e, f] = self.coeffs;
        let inv = 1.0 / det;
        let result = Self::new([
            d * inv,
            -b * inv,
            -c * inv,
            a * inv,
            (c * f - d * e) * inv,
            (b * e - a * f) * inv,
        ]);
        result.coeffs.iter().all(|v| v.is_finite()).then_some(result)
    }

    /// Maps a point through the transform.
    pub fn transform_point(self, point: Offset) -> Offset {
        let [a, b, c, d, e, f] = self.coeffs;
        Offset::new(a * point.dx + c * point.dy + e, b * point.dx + d * point.dy + f)
    }

    /// The axis-aligned bounding box of the four transformed corners of `rect`.
    ///
    /// Exact for translations and scales. For rotations and skews it is the
    /// smallest axis-aligned rectangle that contains the transformed rectangle.
    pub fn transform_rect_bbox(self, rect: Rect) -> Rect {
        if let Some(offset) = self.is_translation() {
            // Avoids `0 * inf = NaN` for unbounded rectangles.
            return rect.shift(offset);
        }
        let corners = [
            Offset::new(rect.left, rect.top),
            Offset::new(rect.right, rect.top),
            Offset::new(rect.right, rect.bottom),
            Offset::new(rect.left, rect.bottom),
        ]
        .map(|p| self.transform_point(p));
        let first = Rect::from_points(corners[0], corners[0]);
        corners[1..]
            .iter()
            .fold(first, |acc, &p| acc.expand_to_include(Rect::from_points(p, p)))
    }

    /// Interpolates between two transforms by their parts, as Flutter's
    /// `Matrix4Tween` does.
    ///
    /// Each transform is split the way `vector_math`'s `Matrix4.decompose`
    /// splits a matrix, restricted to 2D:
    ///
    /// - translation `(e, f)`
    /// - scale `sx = |(a, b)|`, negated when the determinant is negative,
    ///   and `sy = |(c, d)|`
    /// - a rotation, from the columns divided by those scales, as the unit
    ///   quaternion `Quaternion.setFromRotation` builds (in 2D only its
    ///   `z` and `w` parts are non-zero)
    ///
    /// Translation and scale are interpolated linearly. The rotation
    /// quaternions are blended linearly and normalized again (Flutter's
    /// nlerp, not a slerp), so `t = 0.5` lands exactly halfway between the
    /// two angles while other values of `t` are slightly uneven in angle.
    /// The result is `translate * rotate * scale`, which keeps a rotation's
    /// determinant at one: a quarter turn at `t = 0.5` is an eighth turn,
    /// where [`lerp_coeffs`](Self::lerp_coeffs) would give a shrunken
    /// matrix.
    ///
    /// Skew does not survive the decomposition: a skewed transform comes
    /// back as the nearest rotation and scale, as in Flutter. To keep the
    /// end points exact, `t == 0.0` returns `a` and `t == 1.0` returns `b`
    /// unchanged (Flutter's `Tween.transform` does the same). Values of `t`
    /// outside `0.0..=1.0` extrapolate translation, scale and the
    /// quaternion blend. A column of zero length (a scale of zero) counts
    /// as unrotated, where Flutter would produce NaN.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        if t == 0.0 {
            return a;
        }
        if t == 1.0 {
            return b;
        }
        let da = Decomposed::of(a);
        let db = Decomposed::of(b);
        let mix = |x: f64, y: f64| lerp(x, y, t);
        let tx = mix(da.translation.dx, db.translation.dx);
        let ty = mix(da.translation.dy, db.translation.dy);
        let sx = mix(da.scale_x, db.scale_x);
        let sy = mix(da.scale_y, db.scale_y);
        let mut z = mix(da.rotation_z, db.rotation_z);
        let mut w = mix(da.rotation_w, db.rotation_w);
        let length = z.hypot(w);
        if length != 0.0 {
            z /= length;
            w /= length;
        }
        // `vector_math`'s `Matrix4.compose` with x = y = 0.
        let cos = 1.0 - 2.0 * z * z;
        let sin = 2.0 * w * z;
        Self::new([cos * sx, sin * sx, -sin * sy, cos * sy, tx, ty])
    }

    /// Interpolates each of the six coefficients on its own.
    ///
    /// Right for translations and scales, and for blending two transforms
    /// that differ only a little. Between rotations the in-between matrices
    /// shrink: half way from the identity to a quarter turn is
    /// `[0.5, 0.5, -0.5, 0.5, 0, 0]`, a rotation by an eighth turn scaled
    /// by `sqrt(0.5)`. Use [`lerp`](Self::lerp) for animations.
    pub fn lerp_coeffs(a: Self, b: Self, t: f64) -> Self {
        let mut coeffs = [0.0; 6];
        for (out, (x, y)) in coeffs.iter_mut().zip(a.coeffs.iter().zip(b.coeffs.iter())) {
            *out = lerp(*x, *y, t);
        }
        Self::new(coeffs)
    }

    /// Whether this is exactly the identity transform.
    pub fn is_identity(self) -> bool {
        self == Self::IDENTITY
    }

    /// The translation, when the transform is a pure translation.
    ///
    /// Returns `None` when the transform also scales, rotates or skews.
    pub fn is_translation(self) -> Option<Offset> {
        let [a, b, c, d, e, f] = self.coeffs;
        (a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0).then_some(Offset::new(e, f))
    }
}

/// A transform split into the parts [`Affine::lerp`] interpolates.
#[derive(Clone, Copy, Debug)]
struct Decomposed {
    translation: Offset,
    scale_x: f64,
    scale_y: f64,
    /// The `z` part of the rotation quaternion.
    rotation_z: f64,
    /// The `w` part of the rotation quaternion.
    rotation_w: f64,
}

impl Decomposed {
    /// `vector_math`'s `Matrix4.decompose` for a 2D transform.
    fn of(transform: Affine) -> Self {
        let [a, b, c, d, e, f] = transform.coeffs;
        let mut scale_x = a.hypot(b);
        let scale_y = c.hypot(d);
        if transform.determinant() < 0.0 {
            scale_x = -scale_x;
        }
        // The rotation matrix: each column divided by its scale. A column
        // of zero length is taken as unrotated.
        let (r00, r10) = if scale_x == 0.0 {
            (1.0, 0.0)
        } else {
            (a / scale_x, b / scale_x)
        };
        let (r01, r11) = if scale_y == 0.0 {
            (0.0, 1.0)
        } else {
            (c / scale_y, d / scale_y)
        };
        // `Quaternion.setFromRotation` on the 3x3 matrix with `r22 = 1`.
        // With unit columns the trace is at most zero only when
        // `r00 = r11 = -1`, where the branch picks `i = 2`.
        let trace = r00 + r11 + 1.0;
        let (rotation_z, rotation_w) = if trace > 0.0 {
            let s = (trace + 1.0).sqrt();
            ((r10 - r01) * (0.5 / s), s * 0.5)
        } else {
            let s = (1.0 - r00 - r11 + 1.0).sqrt();
            (s * 0.5, (r10 - r01) * (0.5 / s))
        };
        Self {
            translation: Offset::new(e, f),
            scale_x,
            scale_y,
            rotation_z,
            rotation_w,
        }
    }
}

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mul for Affine {
    type Output = Self;

    /// The matrix product. `a * b` applies `b` first and then `a`.
    fn mul(self, rhs: Self) -> Self {
        let [a0, b0, c0, d0, e0, f0] = self.coeffs;
        let [a1, b1, c1, d1, e1, f1] = rhs.coeffs;
        Self::new([
            a0 * a1 + c0 * b1,
            b0 * a1 + d0 * b1,
            a0 * c1 + c0 * d1,
            b0 * c1 + d0 * d1,
            a0 * e1 + c0 * f1 + e0,
            b0 * e1 + d0 * f1 + f0,
        ])
    }
}

impl MulAssign for Affine {
    /// `a *= b` sets `a` to `a * b`, so `b` is applied before the old `a`.
    fn mul_assign(&mut self, rhs: Self) {
        *self = *self * rhs;
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_2, PI};

    use super::*;

    const EPS: f64 = 1e-9;

    fn close(a: Offset, b: Offset) -> bool {
        (a.dx - b.dx).abs() < EPS && (a.dy - b.dy).abs() < EPS
    }

    fn close_affine(a: Affine, b: Affine) -> bool {
        a.coeffs()
            .iter()
            .zip(b.coeffs().iter())
            .all(|(x, y)| (x - y).abs() < EPS)
    }

    fn samples() -> Vec<Affine> {
        vec![
            Affine::IDENTITY,
            Affine::translate(Offset::new(3.0, -7.0)),
            Affine::scale(2.0, 0.5),
            Affine::rotate(0.7),
            Affine::new([1.0, 0.3, -0.4, 1.2, 5.0, 6.0]),
            Affine::rotate(-1.1) * Affine::scale(3.0, -2.0) * Affine::translate(Offset::new(1.0, 2.0)),
        ]
    }

    #[test]
    fn identity_and_default() {
        assert!(Affine::IDENTITY.is_identity());
        assert_eq!(Affine::default(), Affine::IDENTITY);
        let p = Offset::new(4.0, -2.0);
        assert_eq!(Affine::IDENTITY.transform_point(p), p);
        assert_eq!(Affine::IDENTITY.is_translation(), Some(Offset::ZERO));
        assert_eq!(Affine::IDENTITY.determinant(), 1.0);
    }

    #[test]
    fn coeffs_round_trip() {
        let c = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        assert_eq!(Affine::new(c).coeffs(), c);
    }

    #[test]
    fn basic_transforms_map_points() {
        let p = Offset::new(2.0, 3.0);
        assert_eq!(
            Affine::translate(Offset::new(10.0, 20.0)).transform_point(p),
            Offset::new(12.0, 23.0)
        );
        assert_eq!(
            Affine::scale(2.0, -1.0).transform_point(p),
            Offset::new(4.0, -3.0)
        );
        // A quarter turn maps +x to +y (clockwise on a y-down screen).
        assert!(close(
            Affine::rotate(FRAC_PI_2).transform_point(Offset::new(1.0, 0.0)),
            Offset::new(0.0, 1.0)
        ));
        assert!(close(
            Affine::rotate(FRAC_PI_2).transform_point(Offset::new(0.0, 1.0)),
            Offset::new(-1.0, 0.0)
        ));
        // General coefficients follow the documented formula.
        let t = Affine::new([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(
            t.transform_point(p),
            Offset::new(2.0 + 9.0 + 5.0, 4.0 + 12.0 + 6.0)
        );
    }

    #[test]
    fn mul_applies_right_operand_first() {
        let t = Affine::translate(Offset::new(10.0, 0.0));
        let s = Affine::scale(2.0, 2.0);
        let p = Offset::new(1.0, 1.0);
        // t * s: scale first, then translate.
        assert_eq!((t * s).transform_point(p), Offset::new(12.0, 2.0));
        // s * t: translate first, then scale.
        assert_eq!((s * t).transform_point(p), Offset::new(22.0, 2.0));
        for a in samples() {
            for b in samples() {
                let q = Offset::new(1.5, -2.5);
                assert!(close(
                    (a * b).transform_point(q),
                    a.transform_point(b.transform_point(q))
                ));
            }
        }
    }

    #[test]
    fn then_applies_self_first() {
        let t = Affine::translate(Offset::new(10.0, 0.0));
        let s = Affine::scale(2.0, 2.0);
        let p = Offset::new(1.0, 1.0);
        assert_eq!(t.then(s).transform_point(p), Offset::new(22.0, 2.0));
        assert_eq!(t.then(s), s * t);
        let mut m = t;
        m *= s;
        assert_eq!(m, t * s);
    }

    #[test]
    fn composition_is_associative() {
        let [a, b, c] = [samples()[3], samples()[4], samples()[5]];
        assert!(close_affine((a * b) * c, a * (b * c)));
    }

    #[test]
    fn pre_translate_applies_after() {
        let s = Affine::scale(2.0, 3.0);
        let off = Offset::new(5.0, 7.0);
        assert_eq!(s.pre_translate(off), Affine::translate(off) * s);
        assert_eq!(
            s.pre_translate(off).transform_point(Offset::new(1.0, 1.0)),
            Offset::new(7.0, 10.0)
        );
    }

    #[test]
    fn determinant_values() {
        assert_eq!(Affine::scale(2.0, 3.0).determinant(), 6.0);
        assert!((Affine::rotate(0.3).determinant() - 1.0).abs() < EPS);
        assert_eq!(Affine::translate(Offset::new(9.0, 9.0)).determinant(), 1.0);
        assert_eq!(Affine::new([1.0, 2.0, 3.0, 4.0, 0.0, 0.0]).determinant(), -2.0);
    }

    #[test]
    fn inverse_round_trips() {
        let points = [Offset::ZERO, Offset::new(3.0, -4.0), Offset::new(-100.0, 0.25)];
        for t in samples() {
            let inv = t.inverse();
            assert!(inv.is_some(), "{t:?} should be invertible");
            let Some(inv) = inv else { continue };
            assert!(close_affine(t * inv, Affine::IDENTITY));
            assert!(close_affine(inv * t, Affine::IDENTITY));
            for p in points {
                assert!(close(inv.transform_point(t.transform_point(p)), p));
                assert!(close(t.transform_point(inv.transform_point(p)), p));
            }
        }
    }

    #[test]
    fn inverse_of_simple_transforms() {
        assert_eq!(
            Affine::translate(Offset::new(3.0, 4.0)).inverse(),
            Some(Affine::translate(Offset::new(-3.0, -4.0)))
        );
        assert_eq!(Affine::scale(2.0, 4.0).inverse(), Some(Affine::scale(0.5, 0.25)));
    }

    #[test]
    fn singular_or_non_finite_has_no_inverse() {
        assert_eq!(Affine::scale(0.0, 1.0).inverse(), None);
        assert_eq!(Affine::new([1.0, 2.0, 2.0, 4.0, 0.0, 0.0]).inverse(), None);
        assert_eq!(Affine::scale(f64::NAN, 1.0).inverse(), None);
        assert_eq!(Affine::scale(f64::INFINITY, 1.0).inverse(), None);
        assert_eq!(Affine::translate(Offset::new(f64::INFINITY, 0.0)).inverse(), None);
    }

    #[test]
    fn rect_bbox() {
        let r = Rect::from_ltrb(0.0, 0.0, 10.0, 20.0);
        assert_eq!(
            Affine::translate(Offset::new(5.0, 5.0)).transform_rect_bbox(r),
            Rect::from_ltrb(5.0, 5.0, 15.0, 25.0)
        );
        // A negative scale flips the rectangle, the box stays well-formed.
        assert_eq!(
            Affine::scale(-2.0, 1.0).transform_rect_bbox(r),
            Rect::from_ltrb(-20.0, 0.0, 0.0, 20.0)
        );
        // A quarter turn swaps width and height.
        let rotated = Affine::rotate(FRAC_PI_2).transform_rect_bbox(r);
        assert!(close(rotated.top_left(), Offset::new(-20.0, 0.0)));
        assert!(close(rotated.bottom_right(), Offset::new(0.0, 10.0)));
        // An eighth turn of a unit square around its center grows the box to the diagonal.
        let sq = Rect::from_ltrb(-1.0, -1.0, 1.0, 1.0);
        let b = Affine::rotate(FRAC_PI_2 / 2.0).transform_rect_bbox(sq);
        assert!((b.width() - 2.0 * 2.0_f64.sqrt()).abs() < EPS);
        assert!((b.height() - 2.0 * 2.0_f64.sqrt()).abs() < EPS);
    }

    #[test]
    fn rect_bbox_unbounded_translation() {
        let r = Rect::from_ltrb(f64::NEG_INFINITY, 0.0, f64::INFINITY, 1.0);
        assert_eq!(
            Affine::translate(Offset::new(1.0, 1.0)).transform_rect_bbox(r),
            Rect::from_ltrb(f64::NEG_INFINITY, 1.0, f64::INFINITY, 2.0)
        );
    }

    #[test]
    fn decomposed_lerp_of_a_quarter_turn_is_an_eighth_turn() {
        let a = Affine::IDENTITY;
        let b = Affine::rotate(FRAC_PI_2);
        let mid = Affine::lerp(a, b, 0.5);
        // cos 45 and sin 45 degrees, determinant one.
        let h = 0.5_f64.sqrt();
        assert!(close_affine(mid, Affine::new([h, h, -h, h, 0.0, 0.0])), "{mid:?}");
        assert!((mid.determinant() - 1.0).abs() < EPS);
        // The plain coefficient lerp shrinks it.
        assert_eq!(
            Affine::lerp_coeffs(a, b, 0.5)
                .coeffs()
                .map(|v| (v * 1e12).round() / 1e12),
            [0.5, 0.5, -0.5, 0.5, 0.0, 0.0]
        );
        // End points are returned unchanged.
        assert_eq!(Affine::lerp(a, b, 0.0), a);
        assert_eq!(Affine::lerp(a, b, 1.0), b);
    }

    #[test]
    fn decomposed_lerp_of_translation_and_scale() {
        let a = Affine::translate(Offset::new(10.0, 20.0)) * Affine::scale(2.0, 4.0);
        let b = Affine::translate(Offset::new(30.0, -20.0)) * Affine::scale(4.0, 2.0);
        assert_eq!(
            Affine::lerp(a, b, 0.5),
            Affine::new([3.0, 0.0, 0.0, 3.0, 20.0, 0.0])
        );
        assert_eq!(
            Affine::lerp(a, b, 0.25),
            Affine::new([2.5, 0.0, 0.0, 3.5, 15.0, 10.0])
        );
        // Extrapolation continues the lines: t = 1.5.
        assert_eq!(
            Affine::lerp(a, b, 1.5),
            Affine::new([5.0, 0.0, 0.0, 1.0, 40.0, -40.0])
        );
        assert_eq!(
            Affine::lerp_coeffs(a, b, 1.5),
            Affine::new([5.0, 0.0, 0.0, 1.0, 40.0, -40.0])
        );
    }

    #[test]
    fn decomposed_lerp_keeps_a_mirror() {
        // A negative determinant puts the sign on the x scale, as
        // vector_math does: scale(-2, 1) to scale(-4, 1) halfway is
        // scale(-3, 1), not a rotation through zero.
        let mid = Affine::lerp(Affine::scale(-2.0, 1.0), Affine::scale(-4.0, 1.0), 0.5);
        assert!(close_affine(mid, Affine::scale(-3.0, 1.0)), "{mid:?}");
    }

    #[test]
    fn decomposed_lerp_of_a_half_turn() {
        // A half turn takes the second quaternion branch: (z, w) = (1, 0).
        // From the identity, (0, 1), halfway is (0.5, 0.5) normalized: a
        // quarter turn.
        let mid = Affine::lerp(Affine::IDENTITY, Affine::rotate(PI), 0.5);
        assert!(close_affine(mid, Affine::rotate(FRAC_PI_2)), "{mid:?}");
        // Nlerp is uneven away from the middle: at t = 0.25 the quaternion
        // is (0.25, 0.75), an angle of 2 * atan(1/3), not 45 degrees.
        let quarter = Affine::lerp(Affine::IDENTITY, Affine::rotate(PI), 0.25);
        assert!(close_affine(
            quarter,
            Affine::rotate(2.0 * (1.0_f64 / 3.0).atan())
        ));
    }

    #[test]
    fn translation_detection() {
        assert_eq!(
            Affine::translate(Offset::new(1.0, 2.0)).is_translation(),
            Some(Offset::new(1.0, 2.0))
        );
        assert_eq!(Affine::scale(2.0, 1.0).is_translation(), None);
        assert_eq!(Affine::rotate(0.1).is_translation(), None);
        assert!(!Affine::translate(Offset::new(1.0, 0.0)).is_identity());
    }
}
