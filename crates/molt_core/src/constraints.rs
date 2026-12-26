//! Box layout constraints.

use crate::geometry::lerp;
use crate::{Axis, EdgeInsets, Size};

/// The range of sizes a box is allowed to take.
///
/// A parent hands constraints down to a child. The child picks a size inside
/// them and hands it back up. This is the whole of Flutter's box layout protocol.
///
/// Constraints are *normalized* when each minimum is non-negative and no
/// greater than its maximum. Maximums may be infinite, which means "unbounded".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxConstraints {
    /// Smallest allowed width.
    pub min_width: f64,
    /// Largest allowed width. May be infinite.
    pub max_width: f64,
    /// Smallest allowed height.
    pub min_height: f64,
    /// Largest allowed height. May be infinite.
    pub max_height: f64,
}

impl BoxConstraints {
    /// Constraints that allow any size.
    pub const UNBOUNDED: Self = Self::new(0.0, f64::INFINITY, 0.0, f64::INFINITY);

    /// Constraints that force the box to be as large as possible, which here is infinite.
    pub const EXPAND: Self = Self::new(f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::INFINITY);

    /// Creates constraints from the four bounds.
    pub const fn new(min_width: f64, max_width: f64, min_height: f64, max_height: f64) -> Self {
        Self {
            min_width,
            max_width,
            min_height,
            max_height,
        }
    }

    /// Linear interpolation between two sets of constraints, Flutter's
    /// `BoxConstraints.lerp`.
    ///
    /// Each bound is interpolated on its own, except that a bound that is
    /// infinite in `a` stays infinite. Flutter asserts that a bound is
    /// either finite in both or infinite in both. Here a bound finite in
    /// `a` and infinite in `b` interpolates to infinity for any `t` above
    /// zero, which is what the arithmetic gives.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        let bound = |x: f64, y: f64| {
            if x.is_finite() {
                lerp(x, y, t)
            } else {
                f64::INFINITY
            }
        };
        Self::new(
            bound(a.min_width, b.min_width),
            bound(a.max_width, b.max_width),
            bound(a.min_height, b.min_height),
            bound(a.max_height, b.max_height),
        )
    }

    /// Constraints that allow exactly one size.
    pub const fn tight(size: Size) -> Self {
        Self::new(size.width, size.width, size.height, size.height)
    }

    /// Constraints that fix the given dimensions and leave the others unbounded.
    pub fn tight_for(width: Option<f64>, height: Option<f64>) -> Self {
        Self::new(
            width.unwrap_or(0.0),
            width.unwrap_or(f64::INFINITY),
            height.unwrap_or(0.0),
            height.unwrap_or(f64::INFINITY),
        )
    }

    /// Constraints that allow any size up to `size`.
    pub const fn loose(size: Size) -> Self {
        Self::new(0.0, size.width, 0.0, size.height)
    }

    /// Constraints that fill the given dimensions and are infinite in the others.
    pub fn expand(width: Option<f64>, height: Option<f64>) -> Self {
        Self::new(
            width.unwrap_or(f64::INFINITY),
            width.unwrap_or(f64::INFINITY),
            height.unwrap_or(f64::INFINITY),
            height.unwrap_or(f64::INFINITY),
        )
    }

    /// The same maximums with the minimums dropped to zero.
    pub const fn loosen(self) -> Self {
        Self::new(0.0, self.max_width, 0.0, self.max_height)
    }

    /// Fixes the given dimensions to values clamped into the current range.
    pub fn tighten(self, width: Option<f64>, height: Option<f64>) -> Self {
        let w = width.map(|w| clamp(w, self.min_width, self.max_width));
        let h = height.map(|h| clamp(h, self.min_height, self.max_height));
        Self::new(
            w.unwrap_or(self.min_width),
            w.unwrap_or(self.max_width),
            h.unwrap_or(self.min_height),
            h.unwrap_or(self.max_height),
        )
    }

    /// Clamps these constraints so they also satisfy `limits`.
    pub fn enforce(self, limits: Self) -> Self {
        Self::new(
            clamp(self.min_width, limits.min_width, limits.max_width),
            clamp(self.max_width, limits.min_width, limits.max_width),
            clamp(self.min_height, limits.min_height, limits.max_height),
            clamp(self.max_height, limits.min_height, limits.max_height),
        )
    }

    /// Shrinks the constraints by `insets`, stopping at zero.
    pub fn deflate(self, insets: EdgeInsets) -> Self {
        let horizontal = insets.horizontal();
        let vertical = insets.vertical();
        let min_width = (self.min_width - horizontal).max(0.0);
        let min_height = (self.min_height - vertical).max(0.0);
        Self::new(
            min_width,
            (self.max_width - horizontal).max(min_width),
            min_height,
            (self.max_height - vertical).max(min_height),
        )
    }

    /// The width inside the constraints closest to `width`.
    pub fn constrain_width(self, width: f64) -> f64 {
        clamp(width, self.min_width, self.max_width)
    }

    /// The height inside the constraints closest to `height`.
    pub fn constrain_height(self, height: f64) -> f64 {
        clamp(height, self.min_height, self.max_height)
    }

    /// The size inside the constraints closest to `size`.
    pub fn constrain(self, size: Size) -> Size {
        Size::new(
            self.constrain_width(size.width),
            self.constrain_height(size.height),
        )
    }

    /// The largest size that satisfies the constraints.
    pub const fn biggest(self) -> Size {
        Size::new(self.max_width, self.max_height)
    }

    /// The smallest size that satisfies the constraints.
    pub const fn smallest(self) -> Size {
        Size::new(self.min_width, self.min_height)
    }

    /// Whether exactly one width is allowed.
    pub fn has_tight_width(self) -> bool {
        self.min_width >= self.max_width
    }

    /// Whether exactly one height is allowed.
    pub fn has_tight_height(self) -> bool {
        self.min_height >= self.max_height
    }

    /// Whether exactly one size is allowed.
    pub fn is_tight(self) -> bool {
        self.has_tight_width() && self.has_tight_height()
    }

    /// Whether the maximum width is finite.
    pub fn has_bounded_width(self) -> bool {
        self.max_width < f64::INFINITY
    }

    /// Whether the maximum height is finite.
    pub fn has_bounded_height(self) -> bool {
        self.max_height < f64::INFINITY
    }

    /// Whether `size` satisfies the constraints.
    pub fn is_satisfied_by(self, size: Size) -> bool {
        (self.min_width..=self.max_width).contains(&size.width)
            && (self.min_height..=self.max_height).contains(&size.height)
    }

    /// Whether minimums are non-negative and no greater than their maximums.
    pub fn is_normalized(self) -> bool {
        self.min_width >= 0.0
            && self.min_width <= self.max_width
            && self.min_height >= 0.0
            && self.min_height <= self.max_height
    }

    /// Normalized constraints nearest to these. Minimums win over maximums.
    pub fn normalize(self) -> Self {
        let min_width = self.min_width.max(0.0);
        let min_height = self.min_height.max(0.0);
        Self::new(
            min_width,
            self.max_width.max(min_width),
            min_height,
            self.max_height.max(min_height),
        )
    }

    /// The size closest to `size` that the constraints allow, keeping the
    /// aspect ratio of `size` where they permit, like Flutter's
    /// `constrainSizeAndAttemptToPreserveAspectRatio`.
    ///
    /// Tight constraints return their one size. An empty `size` (zero width
    /// or height) is constrained as it is, since it has no aspect ratio.
    /// Otherwise the size is scaled down to the maximums, then up to the
    /// minimums, keeping its ratio at each step, and finally clamped, so the
    /// ratio is lost only when no size with that ratio fits.
    pub fn constrain_size_and_attempt_to_preserve_aspect_ratio(self, size: Size) -> Size {
        if self.is_tight() {
            return self.smallest();
        }
        if size.is_empty() {
            return self.constrain(size);
        }
        let mut width = size.width;
        let mut height = size.height;
        let aspect_ratio = width / height;
        if width > self.max_width {
            width = self.max_width;
            height = width / aspect_ratio;
        }
        if height > self.max_height {
            height = self.max_height;
            width = height * aspect_ratio;
        }
        if width < self.min_width {
            width = self.min_width;
            height = width / aspect_ratio;
        }
        if height < self.min_height {
            height = self.min_height;
            width = height * aspect_ratio;
        }
        Size::new(self.constrain_width(width), self.constrain_height(height))
    }

    /// The minimum extent along `axis`.
    pub fn min_along(self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.min_width,
            Axis::Vertical => self.min_height,
        }
    }

    /// The maximum extent along `axis`.
    pub fn max_along(self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.max_width,
            Axis::Vertical => self.max_height,
        }
    }
}

/// Clamps without panicking. `f64::clamp` panics when `min > max` or a bound
/// is NaN, and constraints built from bad input must not bring layout down.
/// When the bounds are reversed the minimum wins.
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.min(max).max(min)
}

impl Default for BoxConstraints {
    fn default() -> Self {
        Self::UNBOUNDED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_matches_flutter() {
        let a = BoxConstraints::new(0.0, 100.0, 10.0, f64::INFINITY);
        let b = BoxConstraints::new(20.0, 200.0, 30.0, f64::INFINITY);
        assert_eq!(BoxConstraints::lerp(a, b, 0.0), a);
        assert_eq!(
            BoxConstraints::lerp(a, b, 0.5),
            BoxConstraints::new(10.0, 150.0, 20.0, f64::INFINITY)
        );
        assert_eq!(BoxConstraints::lerp(a, b, 1.0), b);
        assert_eq!(
            BoxConstraints::lerp(a, b, 1.5),
            BoxConstraints::new(30.0, 250.0, 40.0, f64::INFINITY)
        );
        // A bound infinite in `a` stays infinite.
        let tight = BoxConstraints::tight(Size::new(50.0, 50.0));
        assert_eq!(
            BoxConstraints::lerp(BoxConstraints::EXPAND, tight, 0.5),
            BoxConstraints::EXPAND
        );
    }

    #[test]
    fn tight_allows_one_size() {
        let c = BoxConstraints::tight(Size::new(100.0, 50.0));
        assert!(c.is_tight());
        assert_eq!(c.constrain(Size::ZERO), Size::new(100.0, 50.0));
        assert_eq!(c.constrain(Size::INFINITE), Size::new(100.0, 50.0));
        assert_eq!(c.biggest(), c.smallest());
    }

    #[test]
    fn loose_allows_up_to_size() {
        let c = BoxConstraints::loose(Size::new(100.0, 50.0));
        assert!(!c.is_tight());
        assert_eq!(c.constrain(Size::new(30.0, 20.0)), Size::new(30.0, 20.0));
        assert_eq!(c.constrain(Size::new(300.0, 200.0)), Size::new(100.0, 50.0));
        assert_eq!(c.smallest(), Size::ZERO);
    }

    #[test]
    fn loosen_drops_minimums() {
        let c = BoxConstraints::tight(Size::new(100.0, 50.0)).loosen();
        assert_eq!(c, BoxConstraints::loose(Size::new(100.0, 50.0)));
    }

    #[test]
    fn tight_for_one_dimension() {
        let c = BoxConstraints::tight_for(Some(40.0), None);
        assert!(c.has_tight_width());
        assert!(!c.has_tight_height());
        assert!(!c.has_bounded_height());
    }

    #[test]
    fn enforce_clamps_into_limits() {
        let wanted = BoxConstraints::tight(Size::new(500.0, 10.0));
        let limits = BoxConstraints::new(0.0, 200.0, 20.0, 100.0);
        assert_eq!(
            wanted.enforce(limits),
            BoxConstraints::tight(Size::new(200.0, 20.0))
        );
    }

    #[test]
    fn deflate_stops_at_zero() {
        let c = BoxConstraints::new(10.0, 100.0, 10.0, 100.0);
        let d = c.deflate(EdgeInsets::all(20.0));
        assert_eq!(d, BoxConstraints::new(0.0, 60.0, 0.0, 60.0));
        let e = c.deflate(EdgeInsets::all(80.0));
        assert_eq!(e, BoxConstraints::new(0.0, 0.0, 0.0, 0.0));
        assert!(e.is_normalized());
    }

    #[test]
    fn tighten_clamps_to_range() {
        let c = BoxConstraints::new(10.0, 100.0, 10.0, 100.0);
        assert_eq!(
            c.tighten(Some(500.0), Some(5.0)),
            BoxConstraints::tight(Size::new(100.0, 10.0))
        );
        assert_eq!(c.tighten(None, None), c);
    }

    #[test]
    fn normalization() {
        let bad = BoxConstraints::new(50.0, 10.0, -5.0, 10.0);
        assert!(!bad.is_normalized());
        assert_eq!(bad.normalize(), BoxConstraints::new(50.0, 50.0, 0.0, 10.0));
    }

    #[test]
    fn constrain_never_panics_on_bad_bounds() {
        let reversed = BoxConstraints::new(50.0, 10.0, 0.0, f64::NAN);
        let size = reversed.constrain(Size::new(20.0, 20.0));
        assert_eq!(size.width, 50.0);
        assert_eq!(size.height, 20.0);
    }

    #[test]
    fn constrain_size_and_attempt_to_preserve_aspect_ratio_matches_flutter() {
        let c = BoxConstraints::loose(Size::new(100.0, 100.0));
        let f = BoxConstraints::constrain_size_and_attempt_to_preserve_aspect_ratio;
        assert_eq!(f(c, Size::new(40.0, 20.0)), Size::new(40.0, 20.0));
        assert_eq!(f(c, Size::new(200.0, 100.0)), Size::new(100.0, 50.0));
        assert_eq!(f(c, Size::new(100.0, 400.0)), Size::new(25.0, 100.0));
        let tight = BoxConstraints::tight(Size::new(100.0, 100.0));
        assert_eq!(f(tight, Size::new(1.0, 2.0)), Size::new(100.0, 100.0));
        let min = BoxConstraints::new(50.0, 100.0, 80.0, 100.0);
        // Grown to the minimum width, then to the minimum height, then clamped.
        assert_eq!(f(min, Size::new(40.0, 20.0)), Size::new(100.0, 80.0));
        assert_eq!(
            f(min, Size::new(0.0, 20.0)),
            Size::new(50.0, 80.0),
            "empty sizes are just constrained"
        );
        assert_eq!(
            f(BoxConstraints::UNBOUNDED, Size::new(3.0, 4.0)),
            Size::new(3.0, 4.0)
        );
    }

    #[test]
    fn satisfied_by() {
        let c = BoxConstraints::new(10.0, 20.0, 10.0, 20.0);
        assert!(c.is_satisfied_by(Size::new(15.0, 20.0)));
        assert!(!c.is_satisfied_by(Size::new(5.0, 15.0)));
    }
}
