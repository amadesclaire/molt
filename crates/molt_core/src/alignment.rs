//! Points inside a box, given as fractions of its size, and reading direction.

use std::ops::{Add, Div, Mul, Neg, Sub};

use crate::geometry::lerp;
use crate::{Offset, Rect, Size};

/// A point within a rectangle, as fractions of its half-extents.
///
/// Mirrors Flutter's `Alignment`. `(-1, -1)` is the top-left corner, `(0, 0)`
/// the center and `(1, 1)` the bottom-right corner. Values outside `-1..=1`
/// name points outside the rectangle: `(0, 2)` is centered horizontally and
/// one full height below the top edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alignment {
    /// Horizontal position. `-1` is the left edge, `1` the right edge.
    pub x: f64,
    /// Vertical position. `-1` is the top edge, `1` the bottom edge.
    pub y: f64,
}

impl Alignment {
    /// The top-left corner.
    pub const TOP_LEFT: Self = Self::new(-1.0, -1.0);
    /// The middle of the top edge.
    pub const TOP_CENTER: Self = Self::new(0.0, -1.0);
    /// The top-right corner.
    pub const TOP_RIGHT: Self = Self::new(1.0, -1.0);
    /// The middle of the left edge.
    pub const CENTER_LEFT: Self = Self::new(-1.0, 0.0);
    /// The center, horizontally and vertically.
    pub const CENTER: Self = Self::new(0.0, 0.0);
    /// The middle of the right edge.
    pub const CENTER_RIGHT: Self = Self::new(1.0, 0.0);
    /// The bottom-left corner.
    pub const BOTTOM_LEFT: Self = Self::new(-1.0, 1.0);
    /// The middle of the bottom edge.
    pub const BOTTOM_CENTER: Self = Self::new(0.0, 1.0);
    /// The bottom-right corner.
    pub const BOTTOM_RIGHT: Self = Self::new(1.0, 1.0);

    /// Creates an alignment.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// The point this alignment names in a box spanning from the origin to
    /// `other`.
    pub fn along_offset(self, other: Offset) -> Offset {
        let center_x = other.dx / 2.0;
        let center_y = other.dy / 2.0;
        Offset::new(center_x + self.x * center_x, center_y + self.y * center_y)
    }

    /// The point this alignment names in a box of `size` at the origin.
    pub fn along_size(self, size: Size) -> Offset {
        let center_x = size.width / 2.0;
        let center_y = size.height / 2.0;
        Offset::new(center_x + self.x * center_x, center_y + self.y * center_y)
    }

    /// The point this alignment names in `rect`.
    pub fn within_rect(self, rect: Rect) -> Offset {
        let half_width = rect.width() / 2.0;
        let half_height = rect.height() / 2.0;
        Offset::new(
            rect.left + half_width + self.x * half_width,
            rect.top + half_height + self.y * half_height,
        )
    }

    /// A rectangle of `size` placed in `rect` according to this alignment.
    ///
    /// [`TOP_LEFT`](Self::TOP_LEFT) puts it in the top-left corner of `rect`,
    /// [`CENTER`](Self::CENTER) centers it. `size` may be larger than `rect`,
    /// in which case the result sticks out.
    pub fn inscribe(self, size: Size, rect: Rect) -> Rect {
        let half_width_delta = (rect.width() - size.width) / 2.0;
        let half_height_delta = (rect.height() - size.height) / 2.0;
        Rect::from_ltwh(
            rect.left + half_width_delta + self.x * half_width_delta,
            rect.top + half_height_delta + self.y * half_height_delta,
            size.width,
            size.height,
        )
    }

    /// Linear interpolation between two alignments.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
    }
}

impl Add for Alignment {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Alignment {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Neg for Alignment {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl Mul<f64> for Alignment {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

impl Div<f64> for Alignment {
    type Output = Self;
    fn div(self, rhs: f64) -> Self {
        Self::new(self.x / rhs, self.y / rhs)
    }
}

/// The direction text, and anything laid out like text, flows in.
///
/// Mirrors Flutter's `TextDirection`. Directional types such as
/// [`AlignmentDirectional`] are resolved against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// Left to right, as in English.
    Ltr,
    /// Right to left, as in Arabic and Hebrew.
    Rtl,
}

/// An [`Alignment`] whose horizontal position depends on the text direction.
///
/// Mirrors Flutter's `AlignmentDirectional`. `start` is `-1` at the start
/// edge (left for [`TextDirection::Ltr`], right for [`TextDirection::Rtl`])
/// and `1` at the end edge. Call [`resolve`](Self::resolve) to get an
/// [`Alignment`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AlignmentDirectional {
    /// Horizontal position. `-1` is the start edge, `1` the end edge.
    pub start: f64,
    /// Vertical position. `-1` is the top edge, `1` the bottom edge.
    pub y: f64,
}

impl AlignmentDirectional {
    /// The top corner on the start side.
    pub const TOP_START: Self = Self::new(-1.0, -1.0);
    /// The middle of the top edge.
    pub const TOP_CENTER: Self = Self::new(0.0, -1.0);
    /// The top corner on the end side.
    pub const TOP_END: Self = Self::new(1.0, -1.0);
    /// The middle of the start edge.
    pub const CENTER_START: Self = Self::new(-1.0, 0.0);
    /// The center, horizontally and vertically.
    pub const CENTER: Self = Self::new(0.0, 0.0);
    /// The middle of the end edge.
    pub const CENTER_END: Self = Self::new(1.0, 0.0);
    /// The bottom corner on the start side.
    pub const BOTTOM_START: Self = Self::new(-1.0, 1.0);
    /// The middle of the bottom edge.
    pub const BOTTOM_CENTER: Self = Self::new(0.0, 1.0);
    /// The bottom corner on the end side.
    pub const BOTTOM_END: Self = Self::new(1.0, 1.0);

    /// Creates a directional alignment.
    pub const fn new(start: f64, y: f64) -> Self {
        Self { start, y }
    }

    /// The [`Alignment`] this names for text flowing in `direction`.
    pub fn resolve(self, direction: TextDirection) -> Alignment {
        match direction {
            TextDirection::Ltr => Alignment::new(self.start, self.y),
            TextDirection::Rtl => Alignment::new(-self.start, self.y),
        }
    }

    /// Linear interpolation between two directional alignments.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::new(lerp(a.start, b.start, t), lerp(a.y, b.y, t))
    }
}

impl Add for AlignmentDirectional {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.start + rhs.start, self.y + rhs.y)
    }
}

impl Sub for AlignmentDirectional {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.start - rhs.start, self.y - rhs.y)
    }
}

impl Neg for AlignmentDirectional {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.start, -self.y)
    }
}

impl Mul<f64> for AlignmentDirectional {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self {
        Self::new(self.start * rhs, self.y * rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_flutter() {
        assert_eq!(Alignment::TOP_LEFT, Alignment::new(-1.0, -1.0));
        assert_eq!(Alignment::CENTER, Alignment::default());
        assert_eq!(Alignment::BOTTOM_RIGHT, Alignment::new(1.0, 1.0));
        assert_eq!(Alignment::CENTER_RIGHT, -Alignment::CENTER_LEFT);
        assert_eq!(Alignment::TOP_CENTER, -Alignment::BOTTOM_CENTER);
    }

    #[test]
    fn along_size_and_offset() {
        let size = Size::new(100.0, 50.0);
        assert_eq!(Alignment::TOP_LEFT.along_size(size), Offset::ZERO);
        assert_eq!(Alignment::CENTER.along_size(size), Offset::new(50.0, 25.0));
        assert_eq!(Alignment::BOTTOM_RIGHT.along_size(size), Offset::new(100.0, 50.0));
        assert_eq!(
            Alignment::new(0.5, -0.5).along_size(size),
            Offset::new(75.0, 12.5)
        );
        assert_eq!(
            Alignment::new(0.5, -0.5).along_offset(Offset::new(100.0, 50.0)),
            Offset::new(75.0, 12.5)
        );
    }

    #[test]
    fn within_rect() {
        let rect = Rect::from_ltwh(10.0, 20.0, 100.0, 50.0);
        assert_eq!(Alignment::TOP_LEFT.within_rect(rect), Offset::new(10.0, 20.0));
        assert_eq!(Alignment::CENTER.within_rect(rect), Offset::new(60.0, 45.0));
        assert_eq!(
            Alignment::BOTTOM_RIGHT.within_rect(rect),
            Offset::new(110.0, 70.0)
        );
    }

    #[test]
    fn inscribe() {
        let rect = Rect::from_ltwh(10.0, 20.0, 100.0, 50.0);
        let size = Size::new(20.0, 10.0);
        assert_eq!(
            Alignment::TOP_LEFT.inscribe(size, rect),
            Rect::from_ltwh(10.0, 20.0, 20.0, 10.0)
        );
        assert_eq!(
            Alignment::CENTER.inscribe(size, rect),
            Rect::from_ltwh(50.0, 40.0, 20.0, 10.0)
        );
        assert_eq!(
            Alignment::BOTTOM_RIGHT.inscribe(size, rect),
            Rect::from_ltwh(90.0, 60.0, 20.0, 10.0)
        );
        assert_eq!(
            Alignment::CENTER_RIGHT.inscribe(size, rect),
            Rect::from_ltwh(90.0, 40.0, 20.0, 10.0)
        );
        // A child larger than the rect sticks out evenly when centered.
        assert_eq!(
            Alignment::CENTER.inscribe(Size::new(120.0, 50.0), rect),
            Rect::from_ltwh(0.0, 20.0, 120.0, 50.0)
        );
    }

    #[test]
    fn arithmetic_and_lerp() {
        let a = Alignment::new(0.5, -0.25);
        let b = Alignment::new(-1.0, 1.0);
        assert_eq!(a + b, Alignment::new(-0.5, 0.75));
        assert_eq!(a - b, Alignment::new(1.5, -1.25));
        assert_eq!(a * 2.0, Alignment::new(1.0, -0.5));
        assert_eq!(a / 2.0, Alignment::new(0.25, -0.125));
        assert_eq!(-a, Alignment::new(-0.5, 0.25));
        assert_eq!(
            Alignment::lerp(Alignment::TOP_LEFT, Alignment::BOTTOM_RIGHT, 0.5),
            Alignment::CENTER
        );
        assert_eq!(
            Alignment::lerp(Alignment::TOP_LEFT, Alignment::CENTER, 0.25),
            Alignment::new(-0.75, -0.75)
        );
        assert_eq!(Alignment::lerp(a, b, 0.0), a);
        assert_eq!(Alignment::lerp(a, b, 1.0), b);
        assert_eq!(Alignment::lerp(a, b, 0.5), Alignment::new(-0.25, 0.375));
        // Extrapolation: t = 2 gives 2b - a.
        assert_eq!(Alignment::lerp(a, b, 2.0), Alignment::new(-2.5, 2.25));
    }

    #[test]
    fn directional_resolves_by_text_direction() {
        let ltr = TextDirection::Ltr;
        let rtl = TextDirection::Rtl;
        assert_eq!(AlignmentDirectional::TOP_START.resolve(ltr), Alignment::TOP_LEFT);
        assert_eq!(AlignmentDirectional::TOP_START.resolve(rtl), Alignment::TOP_RIGHT);
        assert_eq!(
            AlignmentDirectional::CENTER_END.resolve(ltr),
            Alignment::CENTER_RIGHT
        );
        assert_eq!(
            AlignmentDirectional::CENTER_END.resolve(rtl),
            Alignment::CENTER_LEFT
        );
        assert_eq!(
            AlignmentDirectional::BOTTOM_END.resolve(rtl),
            Alignment::BOTTOM_LEFT
        );
        assert_eq!(
            AlignmentDirectional::BOTTOM_CENTER.resolve(rtl),
            Alignment::BOTTOM_CENTER
        );
        assert_eq!(
            AlignmentDirectional::new(0.25, 0.5).resolve(rtl),
            Alignment::new(-0.25, 0.5)
        );
        // Under RTL, a start-aligned child lands at the right edge.
        let rect = Rect::from_ltwh(0.0, 0.0, 100.0, 100.0);
        let child = AlignmentDirectional::CENTER_START
            .resolve(rtl)
            .inscribe(Size::new(10.0, 10.0), rect);
        assert_eq!(child, Rect::from_ltwh(90.0, 45.0, 10.0, 10.0));
    }

    #[test]
    fn directional_arithmetic_and_lerp() {
        let a = AlignmentDirectional::new(0.5, 0.5);
        let b = AlignmentDirectional::new(-0.5, 1.0);
        assert_eq!(a + b, AlignmentDirectional::new(0.0, 1.5));
        assert_eq!(a - b, AlignmentDirectional::new(1.0, -0.5));
        assert_eq!(-a, AlignmentDirectional::new(-0.5, -0.5));
        assert_eq!(a * 2.0, AlignmentDirectional::new(1.0, 1.0));
        assert_eq!(
            AlignmentDirectional::lerp(
                AlignmentDirectional::TOP_START,
                AlignmentDirectional::BOTTOM_END,
                0.5
            ),
            AlignmentDirectional::CENTER
        );
        assert_eq!(AlignmentDirectional::lerp(a, b, 0.0), a);
        assert_eq!(AlignmentDirectional::lerp(a, b, 1.0), b);
        assert_eq!(
            AlignmentDirectional::lerp(a, b, 0.5),
            AlignmentDirectional::new(0.0, 0.75)
        );
        assert_eq!(
            AlignmentDirectional::lerp(a, b, -1.0),
            AlignmentDirectional::new(1.5, 0.0)
        );
    }
}
