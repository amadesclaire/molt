//! Corner radii for the four corners of a box.

use std::ops::{Add, Mul, Sub};

use crate::geometry::lerp;
use crate::{RRect, Radius, Rect};

/// The radius of each corner of a rectangle.
///
/// Mirrors Flutter's `BorderRadius`. Turn it into a rounded rectangle with
/// [`to_rrect`](Self::to_rrect).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BorderRadius {
    /// Top-left corner radius.
    pub top_left: Radius,
    /// Top-right corner radius.
    pub top_right: Radius,
    /// Bottom-right corner radius.
    pub bottom_right: Radius,
    /// Bottom-left corner radius.
    pub bottom_left: Radius,
}

impl BorderRadius {
    /// Square corners everywhere.
    pub const ZERO: Self = Self::all(Radius::ZERO);

    /// The same radius on every corner.
    pub const fn all(radius: Radius) -> Self {
        Self::only(radius, radius, radius, radius)
    }

    /// The same circular radius on every corner.
    pub const fn circular(radius: f64) -> Self {
        Self::all(Radius::circular(radius))
    }

    /// `top` on both top corners, `bottom` on both bottom corners.
    pub const fn vertical(top: Radius, bottom: Radius) -> Self {
        Self::only(top, top, bottom, bottom)
    }

    /// `left` on both left corners, `right` on both right corners.
    pub const fn horizontal(left: Radius, right: Radius) -> Self {
        Self::only(left, right, right, left)
    }

    /// A radius per corner, clockwise from the top left.
    ///
    /// Flutter's `BorderRadius.only` takes named arguments that default to
    /// zero. The closest Rust form is [`ZERO`](Self::ZERO) followed by the
    /// `with_*` builders, for example
    /// `BorderRadius::ZERO.with_top_left(Radius::circular(4.0))`.
    pub const fn only(
        top_left: Radius,
        top_right: Radius,
        bottom_right: Radius,
        bottom_left: Radius,
    ) -> Self {
        Self {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    /// Returns a copy with a different top-left radius.
    pub const fn with_top_left(mut self, radius: Radius) -> Self {
        self.top_left = radius;
        self
    }

    /// Returns a copy with a different top-right radius.
    pub const fn with_top_right(mut self, radius: Radius) -> Self {
        self.top_right = radius;
        self
    }

    /// Returns a copy with a different bottom-right radius.
    pub const fn with_bottom_right(mut self, radius: Radius) -> Self {
        self.bottom_right = radius;
        self
    }

    /// Returns a copy with a different bottom-left radius.
    pub const fn with_bottom_left(mut self, radius: Radius) -> Self {
        self.bottom_left = radius;
        self
    }

    /// Whether every corner is square.
    pub fn is_zero(self) -> bool {
        self == Self::ZERO
    }

    /// A rounded rectangle with these corners and `rect` as its bounds.
    pub const fn to_rrect(self, rect: Rect) -> RRect {
        RRect::from_rect_and_corners(
            rect,
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        )
    }

    /// Linear interpolation between two sets of radii, corner by corner,
    /// Flutter's `BorderRadius.lerp`. Values of `t` outside `0.0..=1.0`
    /// extrapolate and, as in Flutter, are not clamped.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        let mix = |x: Radius, y: Radius| Radius::elliptical(lerp(x.x, y.x, t), lerp(x.y, y.y, t));
        Self::only(
            mix(a.top_left, b.top_left),
            mix(a.top_right, b.top_right),
            mix(a.bottom_right, b.bottom_right),
            mix(a.bottom_left, b.bottom_left),
        )
    }

    /// Applies `f` to each corner.
    fn map(self, f: impl Fn(Radius) -> Radius) -> Self {
        Self::only(
            f(self.top_left),
            f(self.top_right),
            f(self.bottom_right),
            f(self.bottom_left),
        )
    }

    /// Combines matching corners of two radii with `f`.
    fn zip(self, other: Self, f: impl Fn(f64, f64) -> f64) -> Self {
        let pair = |a: Radius, b: Radius| Radius::elliptical(f(a.x, b.x), f(a.y, b.y));
        Self::only(
            pair(self.top_left, other.top_left),
            pair(self.top_right, other.top_right),
            pair(self.bottom_right, other.bottom_right),
            pair(self.bottom_left, other.bottom_left),
        )
    }
}

impl Add for BorderRadius {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        self.zip(rhs, |a, b| a + b)
    }
}

impl Sub for BorderRadius {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        self.zip(rhs, |a, b| a - b)
    }
}

impl Mul<f64> for BorderRadius {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        self.map(|r| Radius::elliptical(r.x * rhs, r.y * rhs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructors() {
        let a = Radius::circular(1.0);
        let b = Radius::elliptical(2.0, 3.0);
        assert_eq!(
            BorderRadius::circular(4.0),
            BorderRadius::all(Radius::circular(4.0))
        );
        assert_eq!(BorderRadius::vertical(a, b), BorderRadius::only(a, a, b, b));
        assert_eq!(BorderRadius::horizontal(a, b), BorderRadius::only(a, b, b, a));
        assert_eq!(
            BorderRadius::ZERO.with_top_left(a).with_bottom_right(b),
            BorderRadius::only(a, Radius::ZERO, b, Radius::ZERO)
        );
        assert_eq!(
            BorderRadius::ZERO.with_top_right(a).with_bottom_left(b),
            BorderRadius::only(Radius::ZERO, a, Radius::ZERO, b)
        );
        assert!(BorderRadius::ZERO.is_zero());
        assert!(BorderRadius::default().is_zero());
        assert!(!BorderRadius::circular(1.0).is_zero());
    }

    #[test]
    fn to_rrect() {
        let rect = Rect::from_ltwh(1.0, 2.0, 30.0, 40.0);
        let br = BorderRadius::only(
            Radius::circular(1.0),
            Radius::circular(2.0),
            Radius::circular(3.0),
            Radius::elliptical(4.0, 5.0),
        );
        assert_eq!(
            br.to_rrect(rect),
            RRect::from_rect_and_corners(
                rect,
                Radius::circular(1.0),
                Radius::circular(2.0),
                Radius::circular(3.0),
                Radius::elliptical(4.0, 5.0),
            )
        );
        assert_eq!(
            BorderRadius::circular(6.0).to_rrect(rect),
            RRect::from_rect_and_radius(rect, Radius::circular(6.0))
        );
        assert!(BorderRadius::ZERO.to_rrect(rect).is_rect());
    }

    #[test]
    fn arithmetic_and_lerp() {
        let a = BorderRadius::circular(2.0);
        let b = BorderRadius::vertical(Radius::circular(4.0), Radius::elliptical(6.0, 8.0));
        assert_eq!(
            a + b,
            BorderRadius::vertical(Radius::circular(6.0), Radius::elliptical(8.0, 10.0))
        );
        assert_eq!(
            b - a,
            BorderRadius::vertical(Radius::circular(2.0), Radius::elliptical(4.0, 6.0))
        );
        assert_eq!(a * 3.0, BorderRadius::circular(6.0));
        assert_eq!(
            BorderRadius::lerp(a, b, 0.5),
            BorderRadius::vertical(Radius::circular(3.0), Radius::elliptical(4.0, 5.0))
        );
        assert_eq!(BorderRadius::lerp(a, b, 0.0), a);
        assert_eq!(BorderRadius::lerp(a, b, 1.0), b);
        // Flutter's BorderRadius.lerp does not clamp: t = -1 gives 2a - b.
        assert_eq!(
            BorderRadius::lerp(a, b, -1.0),
            BorderRadius::vertical(Radius::circular(0.0), Radius::elliptical(-2.0, -4.0))
        );
    }
}
