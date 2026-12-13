//! Points, sizes and rectangles in logical pixels.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// One of the two layout axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Left to right.
    Horizontal,
    /// Top to bottom.
    Vertical,
}

impl Axis {
    /// The other axis.
    pub const fn flip(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

/// A 2D displacement, or a point measured from an origin.
///
/// Field names follow Flutter's `Offset`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offset {
    /// Horizontal component.
    pub dx: f64,
    /// Vertical component.
    pub dy: f64,
}

impl Offset {
    /// The origin.
    pub const ZERO: Self = Self::new(0.0, 0.0);

    /// Creates an offset.
    pub const fn new(dx: f64, dy: f64) -> Self {
        Self { dx, dy }
    }

    /// Length of the offset.
    pub fn distance(self) -> f64 {
        self.dx.hypot(self.dy)
    }

    /// Squared length. Cheaper than [`distance`](Self::distance) for comparisons.
    pub fn distance_squared(self) -> f64 {
        self.dx * self.dx + self.dy * self.dy
    }

    /// Whether both components are finite.
    pub fn is_finite(self) -> bool {
        self.dx.is_finite() && self.dy.is_finite()
    }

    /// Linear interpolation between two offsets.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::new(lerp(a.dx, b.dx, t), lerp(a.dy, b.dy, t))
    }
}

impl Add for Offset {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.dx + rhs.dx, self.dy + rhs.dy)
    }
}

impl AddAssign for Offset {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Offset {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.dx - rhs.dx, self.dy - rhs.dy)
    }
}

impl SubAssign for Offset {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for Offset {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.dx, -self.dy)
    }
}

impl Mul<f64> for Offset {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        Self::new(self.dx * rhs, self.dy * rhs)
    }
}

impl Div<f64> for Offset {
    type Output = Self;
    fn div(self, rhs: f64) -> Self {
        Self::new(self.dx / rhs, self.dy / rhs)
    }
}

/// A 2D extent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    /// Horizontal extent.
    pub width: f64,
    /// Vertical extent.
    pub height: f64,
}

impl Size {
    /// The empty size.
    pub const ZERO: Self = Self::new(0.0, 0.0);
    /// Infinite in both dimensions.
    pub const INFINITE: Self = Self::new(f64::INFINITY, f64::INFINITY);

    /// Creates a size.
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }

    /// A square size.
    pub const fn square(dimension: f64) -> Self {
        Self::new(dimension, dimension)
    }

    /// Whether either dimension is zero or negative.
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// Whether both dimensions are finite.
    pub fn is_finite(self) -> bool {
        self.width.is_finite() && self.height.is_finite()
    }

    /// The smaller of the two dimensions.
    pub fn shortest_side(self) -> f64 {
        self.width.min(self.height)
    }

    /// The larger of the two dimensions.
    pub fn longest_side(self) -> f64 {
        self.width.max(self.height)
    }

    /// Width divided by height, or zero when the height is zero.
    pub fn aspect_ratio(self) -> f64 {
        if self.height == 0.0 {
            0.0
        } else {
            self.width / self.height
        }
    }

    /// Whether `point` lies inside a box of this size anchored at the origin.
    ///
    /// The left and top edges are inclusive, the right and bottom edges exclusive.
    pub fn contains(self, point: Offset) -> bool {
        point.dx >= 0.0 && point.dx < self.width && point.dy >= 0.0 && point.dy < self.height
    }

    /// The extent along `axis`.
    pub fn along(self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.width,
            Axis::Vertical => self.height,
        }
    }

    /// Builds a size from a main-axis and a cross-axis extent.
    pub fn from_axes(axis: Axis, main: f64, cross: f64) -> Self {
        match axis {
            Axis::Horizontal => Self::new(main, cross),
            Axis::Vertical => Self::new(cross, main),
        }
    }

    /// The point at the center of a box of this size anchored at the origin.
    pub fn center(self) -> Offset {
        Offset::new(self.width / 2.0, self.height / 2.0)
    }

    /// Linear interpolation between two sizes.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::new(lerp(a.width, b.width, t), lerp(a.height, b.height, t))
    }
}

impl Mul<f64> for Size {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        Self::new(self.width * rhs, self.height * rhs)
    }
}

impl Div<f64> for Size {
    type Output = Self;
    fn div(self, rhs: f64) -> Self {
        Self::new(self.width / rhs, self.height / rhs)
    }
}

/// An axis-aligned rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub left: f64,
    /// Top edge.
    pub top: f64,
    /// Right edge.
    pub right: f64,
    /// Bottom edge.
    pub bottom: f64,
}

impl Rect {
    /// The empty rectangle at the origin.
    pub const ZERO: Self = Self::from_ltrb(0.0, 0.0, 0.0, 0.0);

    /// Creates a rectangle from its four edges.
    pub const fn from_ltrb(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Creates a rectangle from its top-left corner, width and height.
    pub const fn from_ltwh(left: f64, top: f64, width: f64, height: f64) -> Self {
        Self::from_ltrb(left, top, left + width, top + height)
    }

    /// Creates a rectangle from its top-left corner and size.
    pub const fn from_origin_size(origin: Offset, size: Size) -> Self {
        Self::from_ltwh(origin.dx, origin.dy, size.width, size.height)
    }

    /// Creates a rectangle centered on `center`.
    pub fn from_center(center: Offset, width: f64, height: f64) -> Self {
        Self::from_ltwh(center.dx - width / 2.0, center.dy - height / 2.0, width, height)
    }

    /// The smallest rectangle that contains both points.
    pub fn from_points(a: Offset, b: Offset) -> Self {
        Self::from_ltrb(a.dx.min(b.dx), a.dy.min(b.dy), a.dx.max(b.dx), a.dy.max(b.dy))
    }

    /// Horizontal extent.
    pub fn width(self) -> f64 {
        self.right - self.left
    }

    /// Vertical extent.
    pub fn height(self) -> f64 {
        self.bottom - self.top
    }

    /// Width and height.
    pub fn size(self) -> Size {
        Size::new(self.width(), self.height())
    }

    /// Top-left corner.
    pub fn top_left(self) -> Offset {
        Offset::new(self.left, self.top)
    }

    /// Bottom-right corner.
    pub fn bottom_right(self) -> Offset {
        Offset::new(self.right, self.bottom)
    }

    /// Center point.
    pub fn center(self) -> Offset {
        Offset::new(
            f64::midpoint(self.left, self.right),
            f64::midpoint(self.top, self.bottom),
        )
    }

    /// Whether the rectangle encloses no area.
    pub fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    /// Whether all four edges are finite.
    pub fn is_finite(self) -> bool {
        self.left.is_finite() && self.top.is_finite() && self.right.is_finite() && self.bottom.is_finite()
    }

    /// Translates the rectangle.
    pub fn shift(self, offset: Offset) -> Self {
        Self::from_ltrb(
            self.left + offset.dx,
            self.top + offset.dy,
            self.right + offset.dx,
            self.bottom + offset.dy,
        )
    }

    /// Moves every edge outward by `delta`.
    pub fn inflate(self, delta: f64) -> Self {
        Self::from_ltrb(
            self.left - delta,
            self.top - delta,
            self.right + delta,
            self.bottom + delta,
        )
    }

    /// Moves every edge inward by `delta`.
    pub fn deflate(self, delta: f64) -> Self {
        self.inflate(-delta)
    }

    /// The overlap of two rectangles. The result is empty when they do not overlap.
    pub fn intersect(self, other: Self) -> Self {
        Self::from_ltrb(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    /// The smallest rectangle that contains both rectangles.
    pub fn expand_to_include(self, other: Self) -> Self {
        Self::from_ltrb(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }

    /// Whether the two rectangles share any area.
    pub fn overlaps(self, other: Self) -> bool {
        self.right > other.left
            && other.right > self.left
            && self.bottom > other.top
            && other.bottom > self.top
    }

    /// Whether `point` lies inside the rectangle.
    ///
    /// The left and top edges are inclusive, the right and bottom edges exclusive.
    pub fn contains(self, point: Offset) -> bool {
        point.dx >= self.left && point.dx < self.right && point.dy >= self.top && point.dy < self.bottom
    }

    /// Linear interpolation between two rectangles.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::from_ltrb(
            lerp(a.left, b.left, t),
            lerp(a.top, b.top, t),
            lerp(a.right, b.right, t),
            lerp(a.bottom, b.bottom, t),
        )
    }
}

/// The radii of one rounded corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radius {
    /// Horizontal radius.
    pub x: f64,
    /// Vertical radius.
    pub y: f64,
}

impl Radius {
    /// A square corner.
    pub const ZERO: Self = Self::circular(0.0);

    /// A quarter-circle corner.
    pub const fn circular(radius: f64) -> Self {
        Self { x: radius, y: radius }
    }

    /// A quarter-ellipse corner.
    pub const fn elliptical(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Linear interpolation between two radii, Flutter's `Radius.lerp`.
    ///
    /// Each component is interpolated on its own. Values of `t` outside
    /// `0.0..=1.0` extrapolate and may give negative radii, as in Flutter.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::elliptical(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
    }
}

/// A rectangle with rounded corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RRect {
    /// The bounding rectangle.
    pub rect: Rect,
    /// Top-left corner radius.
    pub top_left: Radius,
    /// Top-right corner radius.
    pub top_right: Radius,
    /// Bottom-right corner radius.
    pub bottom_right: Radius,
    /// Bottom-left corner radius.
    pub bottom_left: Radius,
}

impl RRect {
    /// A rounded rectangle with the same radius on every corner.
    pub const fn from_rect_and_radius(rect: Rect, radius: Radius) -> Self {
        Self {
            rect,
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    /// A rounded rectangle with a radius per corner.
    pub const fn from_rect_and_corners(
        rect: Rect,
        top_left: Radius,
        top_right: Radius,
        bottom_right: Radius,
        bottom_left: Radius,
    ) -> Self {
        Self {
            rect,
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    /// Whether every corner is square.
    pub fn is_rect(self) -> bool {
        [self.top_left, self.top_right, self.bottom_right, self.bottom_left]
            .iter()
            .all(|r| r.x <= 0.0 || r.y <= 0.0)
    }

    /// Translates the rounded rectangle.
    pub fn shift(self, offset: Offset) -> Self {
        Self {
            rect: self.rect.shift(offset),
            ..self
        }
    }

    /// Moves every edge inward by `delta` and shrinks the radii to match.
    pub fn deflate(self, delta: f64) -> Self {
        let shrink = |r: Radius| Radius::elliptical((r.x - delta).max(0.0), (r.y - delta).max(0.0));
        Self {
            rect: self.rect.deflate(delta),
            top_left: shrink(self.top_left),
            top_right: shrink(self.top_right),
            bottom_right: shrink(self.bottom_right),
            bottom_left: shrink(self.bottom_left),
        }
    }

    /// Linear interpolation between two rounded rectangles, Flutter's
    /// `RRect.lerp`.
    ///
    /// The edges and every corner radius are interpolated on their own.
    /// As in Flutter, an interpolated radius below zero is clamped to zero,
    /// so extrapolating never gives negative radii. The edges are not
    /// clamped.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        let radius =
            |x: Radius, y: Radius| Radius::elliptical(lerp(x.x, y.x, t).max(0.0), lerp(x.y, y.y, t).max(0.0));
        Self {
            rect: Rect::lerp(a.rect, b.rect, t),
            top_left: radius(a.top_left, b.top_left),
            top_right: radius(a.top_right, b.top_right),
            bottom_right: radius(a.bottom_right, b.bottom_right),
            bottom_left: radius(a.bottom_left, b.bottom_left),
        }
    }

    /// Whether `point` lies inside the rounded rectangle.
    pub fn contains(self, point: Offset) -> bool {
        if !self.rect.contains(point) {
            return false;
        }
        let r = self.rect;
        // For each corner, test the point against that corner's ellipse when it
        // falls inside the corner's bounding square.
        let corners = [
            (
                self.top_left,
                r.left + self.top_left.x,
                r.top + self.top_left.y,
                -1.0,
                -1.0,
            ),
            (
                self.top_right,
                r.right - self.top_right.x,
                r.top + self.top_right.y,
                1.0,
                -1.0,
            ),
            (
                self.bottom_right,
                r.right - self.bottom_right.x,
                r.bottom - self.bottom_right.y,
                1.0,
                1.0,
            ),
            (
                self.bottom_left,
                r.left + self.bottom_left.x,
                r.bottom - self.bottom_left.y,
                -1.0,
                1.0,
            ),
        ];
        for (radius, cx, cy, sx, sy) in corners {
            if radius.x <= 0.0 || radius.y <= 0.0 {
                continue;
            }
            let dx = (point.dx - cx) * sx;
            let dy = (point.dy - cy) * sy;
            if dx > 0.0 && dy > 0.0 {
                let nx = dx / radius.x;
                let ny = dy / radius.y;
                if nx * nx + ny * ny > 1.0 {
                    return false;
                }
            }
        }
        true
    }
}

impl From<Rect> for RRect {
    fn from(rect: Rect) -> Self {
        Self::from_rect_and_radius(rect, Radius::ZERO)
    }
}

/// Insets from each of the four edges of a box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeInsets {
    /// Inset from the left edge.
    pub left: f64,
    /// Inset from the top edge.
    pub top: f64,
    /// Inset from the right edge.
    pub right: f64,
    /// Inset from the bottom edge.
    pub bottom: f64,
}

impl EdgeInsets {
    /// No insets.
    pub const ZERO: Self = Self::all(0.0);

    /// Insets from explicit left, top, right and bottom values.
    pub const fn ltrb(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The same inset on every edge.
    pub const fn all(value: f64) -> Self {
        Self::ltrb(value, value, value, value)
    }

    /// `horizontal` on the left and right, `vertical` on the top and bottom.
    pub const fn symmetric(horizontal: f64, vertical: f64) -> Self {
        Self::ltrb(horizontal, vertical, horizontal, vertical)
    }

    /// Total horizontal inset.
    pub fn horizontal(self) -> f64 {
        self.left + self.right
    }

    /// Total vertical inset.
    pub fn vertical(self) -> f64 {
        self.top + self.bottom
    }

    /// Total inset along `axis`.
    pub fn along(self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.horizontal(),
            Axis::Vertical => self.vertical(),
        }
    }

    /// The space the insets take up when there is no content.
    pub fn collapsed_size(self) -> Size {
        Size::new(self.horizontal(), self.vertical())
    }

    /// The offset of the content's top-left corner.
    pub fn top_left(self) -> Offset {
        Offset::new(self.left, self.top)
    }

    /// Whether no inset is negative.
    pub fn is_non_negative(self) -> bool {
        self.left >= 0.0 && self.top >= 0.0 && self.right >= 0.0 && self.bottom >= 0.0
    }

    /// Grows `rect` by the insets.
    pub fn inflate_rect(self, rect: Rect) -> Rect {
        Rect::from_ltrb(
            rect.left - self.left,
            rect.top - self.top,
            rect.right + self.right,
            rect.bottom + self.bottom,
        )
    }

    /// Shrinks `rect` by the insets.
    pub fn deflate_rect(self, rect: Rect) -> Rect {
        Rect::from_ltrb(
            rect.left + self.left,
            rect.top + self.top,
            rect.right - self.right,
            rect.bottom - self.bottom,
        )
    }

    /// Grows `size` by the insets.
    pub fn inflate_size(self, size: Size) -> Size {
        Size::new(size.width + self.horizontal(), size.height + self.vertical())
    }

    /// Linear interpolation between two sets of insets, Flutter's
    /// `EdgeInsets.lerp`. Each edge is interpolated on its own, and values
    /// of `t` outside `0.0..=1.0` extrapolate.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::ltrb(
            lerp(a.left, b.left, t),
            lerp(a.top, b.top, t),
            lerp(a.right, b.right, t),
            lerp(a.bottom, b.bottom, t),
        )
    }

    /// Shrinks `size` by the insets, stopping at zero.
    pub fn deflate_size(self, size: Size) -> Size {
        Size::new(
            (size.width - self.horizontal()).max(0.0),
            (size.height - self.vertical()).max(0.0),
        )
    }
}

impl Add for EdgeInsets {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::ltrb(
            self.left + rhs.left,
            self.top + rhs.top,
            self.right + rhs.right,
            self.bottom + rhs.bottom,
        )
    }
}

/// Flutter's `lerpDouble` for non-null inputs: `a * (1 - t) + b * t`.
///
/// This form gives exactly `a` at `t = 0` and exactly `b` at `t = 1`.
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_arithmetic() {
        let a = Offset::new(1.0, 2.0);
        let b = Offset::new(3.0, 5.0);
        assert_eq!(a + b, Offset::new(4.0, 7.0));
        assert_eq!(b - a, Offset::new(2.0, 3.0));
        assert_eq!(-a, Offset::new(-1.0, -2.0));
        assert_eq!(a * 2.0, Offset::new(2.0, 4.0));
        assert_eq!(Offset::new(3.0, 4.0).distance(), 5.0);
    }

    #[test]
    fn size_contains_is_half_open() {
        let s = Size::new(10.0, 10.0);
        assert!(s.contains(Offset::ZERO));
        assert!(s.contains(Offset::new(9.999, 9.999)));
        assert!(!s.contains(Offset::new(10.0, 5.0)));
        assert!(!s.contains(Offset::new(-0.1, 5.0)));
    }

    #[test]
    fn rect_basics() {
        let r = Rect::from_ltwh(10.0, 20.0, 30.0, 40.0);
        assert_eq!(r.right, 40.0);
        assert_eq!(r.bottom, 60.0);
        assert_eq!(r.size(), Size::new(30.0, 40.0));
        assert_eq!(r.center(), Offset::new(25.0, 40.0));
        assert_eq!(r.shift(Offset::new(1.0, 1.0)).top_left(), Offset::new(11.0, 21.0));
        assert_eq!(r.inflate(5.0), Rect::from_ltrb(5.0, 15.0, 45.0, 65.0));
    }

    #[test]
    fn rect_intersection_and_union() {
        let a = Rect::from_ltrb(0.0, 0.0, 10.0, 10.0);
        let b = Rect::from_ltrb(5.0, 5.0, 15.0, 15.0);
        let c = Rect::from_ltrb(20.0, 20.0, 30.0, 30.0);
        assert_eq!(a.intersect(b), Rect::from_ltrb(5.0, 5.0, 10.0, 10.0));
        assert!(a.overlaps(b));
        assert!(!a.overlaps(c));
        assert!(a.intersect(c).is_empty());
        assert_eq!(a.expand_to_include(c), Rect::from_ltrb(0.0, 0.0, 30.0, 30.0));
    }

    #[test]
    fn rrect_contains_excludes_corner() {
        let rr = RRect::from_rect_and_radius(Rect::from_ltwh(0.0, 0.0, 100.0, 100.0), Radius::circular(20.0));
        assert!(rr.contains(Offset::new(50.0, 50.0)));
        assert!(rr.contains(Offset::new(50.0, 1.0)));
        assert!(!rr.contains(Offset::new(1.0, 1.0)));
        assert!(!rr.contains(Offset::new(99.0, 99.0)));
        assert!(rr.contains(Offset::new(8.0, 8.0)));
        assert!(!rr.is_rect());
        assert!(RRect::from(Rect::ZERO).is_rect());
    }

    #[test]
    fn offset_size_rect_lerp() {
        let (a, b) = (Offset::new(0.0, 10.0), Offset::new(10.0, 30.0));
        assert_eq!(Offset::lerp(a, b, 0.0), a);
        assert_eq!(Offset::lerp(a, b, 0.5), Offset::new(5.0, 20.0));
        assert_eq!(Offset::lerp(a, b, 1.0), b);
        assert_eq!(Offset::lerp(a, b, 1.5), Offset::new(15.0, 40.0));
        assert_eq!(Offset::lerp(a, b, -0.5), Offset::new(-5.0, 0.0));

        let (a, b) = (Size::new(10.0, 20.0), Size::new(30.0, 60.0));
        assert_eq!(Size::lerp(a, b, 0.0), a);
        assert_eq!(Size::lerp(a, b, 0.5), Size::new(20.0, 40.0));
        assert_eq!(Size::lerp(a, b, 1.0), b);
        assert_eq!(Size::lerp(a, b, 2.0), Size::new(50.0, 100.0));

        let (a, b) = (
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            Rect::from_ltrb(10.0, 20.0, 30.0, 50.0),
        );
        assert_eq!(Rect::lerp(a, b, 0.0), a);
        assert_eq!(Rect::lerp(a, b, 0.5), Rect::from_ltrb(5.0, 10.0, 20.0, 30.0));
        assert_eq!(Rect::lerp(a, b, 1.0), b);
        assert_eq!(
            Rect::lerp(a, b, -1.0),
            Rect::from_ltrb(-10.0, -20.0, -10.0, -30.0)
        );
        // Flutter's form is exact at the end even where `a + (b - a) * t`
        // is not: 0.1 + (0.7 - 0.1) * 1 is 0.7000000000000001.
        assert_eq!(
            Offset::lerp(Offset::new(0.1, 0.0), Offset::new(0.7, 0.0), 1.0).dx,
            0.7
        );
    }

    #[test]
    fn radius_and_rrect_lerp() {
        let (a, b) = (Radius::circular(4.0), Radius::elliptical(8.0, 12.0));
        assert_eq!(Radius::lerp(a, b, 0.0), a);
        assert_eq!(Radius::lerp(a, b, 0.5), Radius::elliptical(6.0, 8.0));
        assert_eq!(Radius::lerp(a, b, 1.0), b);
        // Radius.lerp does not clamp.
        assert_eq!(Radius::lerp(a, b, -2.0), Radius::elliptical(-4.0, -12.0));

        let a = RRect::from_rect_and_radius(Rect::from_ltrb(0.0, 0.0, 100.0, 50.0), Radius::circular(10.0));
        let b = RRect::from_rect_and_corners(
            Rect::from_ltrb(20.0, 10.0, 60.0, 90.0),
            Radius::circular(2.0),
            Radius::elliptical(20.0, 30.0),
            Radius::ZERO,
            Radius::circular(10.0),
        );
        assert_eq!(RRect::lerp(a, b, 0.0), a);
        assert_eq!(RRect::lerp(a, b, 1.0), b);
        assert_eq!(
            RRect::lerp(a, b, 0.5),
            RRect::from_rect_and_corners(
                Rect::from_ltrb(10.0, 5.0, 80.0, 70.0),
                Radius::circular(6.0),
                Radius::elliptical(15.0, 20.0),
                Radius::circular(5.0),
                Radius::circular(10.0),
            )
        );
        // Extrapolating to t = 2: edges run on, radii stop at zero.
        // top-left 10 -> 2 gives -6, clamped; top-right x 10 -> 20 gives 30,
        // y 10 -> 30 gives 50; bottom-right 10 -> 0 gives -10, clamped.
        assert_eq!(
            RRect::lerp(a, b, 2.0),
            RRect::from_rect_and_corners(
                Rect::from_ltrb(40.0, 20.0, 20.0, 130.0),
                Radius::ZERO,
                Radius::elliptical(30.0, 50.0),
                Radius::ZERO,
                Radius::circular(10.0),
            )
        );
    }

    #[test]
    fn edge_insets_lerp() {
        let (a, b) = (
            EdgeInsets::ltrb(0.0, 2.0, 4.0, 8.0),
            EdgeInsets::ltrb(10.0, 4.0, 0.0, 16.0),
        );
        assert_eq!(EdgeInsets::lerp(a, b, 0.0), a);
        assert_eq!(EdgeInsets::lerp(a, b, 0.5), EdgeInsets::ltrb(5.0, 3.0, 2.0, 12.0));
        assert_eq!(EdgeInsets::lerp(a, b, 1.0), b);
        assert_eq!(
            EdgeInsets::lerp(a, b, 1.5),
            EdgeInsets::ltrb(15.0, 5.0, -2.0, 20.0)
        );
    }

    #[test]
    fn edge_insets() {
        let e = EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0);
        assert_eq!(e.horizontal(), 4.0);
        assert_eq!(e.vertical(), 6.0);
        assert_eq!(e.top_left(), Offset::new(1.0, 2.0));
        assert_eq!(e.deflate_size(Size::new(10.0, 10.0)), Size::new(6.0, 4.0));
        assert_eq!(e.deflate_size(Size::new(1.0, 1.0)), Size::ZERO);
        assert_eq!(
            e.deflate_rect(Rect::from_ltrb(0.0, 0.0, 10.0, 10.0)),
            Rect::from_ltrb(1.0, 2.0, 7.0, 6.0)
        );
    }
}
