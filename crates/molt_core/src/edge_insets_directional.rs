//! Edge insets whose horizontal sides depend on the text direction.

use std::ops::Add;

use crate::geometry::lerp;
use crate::{EdgeInsets, TextDirection};

/// Insets from the start, top, end and bottom edges of a box.
///
/// Mirrors Flutter's `EdgeInsetsDirectional`. The start edge is the left
/// edge for [`TextDirection::Ltr`] and the right edge for
/// [`TextDirection::Rtl`]. Call [`resolve`](Self::resolve) to get
/// [`EdgeInsets`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeInsetsDirectional {
    /// Inset from the start edge.
    pub start: f64,
    /// Inset from the top edge.
    pub top: f64,
    /// Inset from the end edge.
    pub end: f64,
    /// Inset from the bottom edge.
    pub bottom: f64,
}

impl EdgeInsetsDirectional {
    /// No insets.
    pub const ZERO: Self = Self::all(0.0);

    /// Insets from explicit start, top, end and bottom values.
    ///
    /// Mirrors Flutter's `EdgeInsetsDirectional.fromSTEB`.
    pub const fn from_steb(start: f64, top: f64, end: f64, bottom: f64) -> Self {
        Self {
            start,
            top,
            end,
            bottom,
        }
    }

    /// The same inset on every edge.
    pub const fn all(value: f64) -> Self {
        Self::from_steb(value, value, value, value)
    }

    /// `horizontal` on the start and end, `vertical` on the top and bottom.
    pub const fn symmetric(horizontal: f64, vertical: f64) -> Self {
        Self::from_steb(horizontal, vertical, horizontal, vertical)
    }

    /// Total horizontal inset.
    pub fn horizontal(self) -> f64 {
        self.start + self.end
    }

    /// Total vertical inset.
    pub fn vertical(self) -> f64 {
        self.top + self.bottom
    }

    /// Linear interpolation between two sets of directional insets,
    /// Flutter's `EdgeInsetsDirectional.lerp`. Each edge is interpolated on
    /// its own, and values of `t` outside `0.0..=1.0` extrapolate.
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self::from_steb(
            lerp(a.start, b.start, t),
            lerp(a.top, b.top, t),
            lerp(a.end, b.end, t),
            lerp(a.bottom, b.bottom, t),
        )
    }

    /// The [`EdgeInsets`] these name for text flowing in `direction`.
    pub fn resolve(self, direction: TextDirection) -> EdgeInsets {
        match direction {
            TextDirection::Ltr => EdgeInsets::ltrb(self.start, self.top, self.end, self.bottom),
            TextDirection::Rtl => EdgeInsets::ltrb(self.end, self.top, self.start, self.bottom),
        }
    }
}

impl Add for EdgeInsetsDirectional {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::from_steb(
            self.start + rhs.start,
            self.top + rhs.top,
            self.end + rhs.end,
            self.bottom + rhs.bottom,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_swaps_sides_under_rtl() {
        let e = EdgeInsetsDirectional::from_steb(1.0, 2.0, 3.0, 4.0);
        assert_eq!(
            e.resolve(TextDirection::Ltr),
            EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)
        );
        assert_eq!(
            e.resolve(TextDirection::Rtl),
            EdgeInsets::ltrb(3.0, 2.0, 1.0, 4.0)
        );
    }

    #[test]
    fn lerp() {
        let a = EdgeInsetsDirectional::from_steb(0.0, 2.0, 4.0, 8.0);
        let b = EdgeInsetsDirectional::from_steb(10.0, 4.0, 0.0, 16.0);
        assert_eq!(EdgeInsetsDirectional::lerp(a, b, 0.0), a);
        assert_eq!(
            EdgeInsetsDirectional::lerp(a, b, 0.5),
            EdgeInsetsDirectional::from_steb(5.0, 3.0, 2.0, 12.0)
        );
        assert_eq!(EdgeInsetsDirectional::lerp(a, b, 1.0), b);
        assert_eq!(
            EdgeInsetsDirectional::lerp(a, b, -0.5),
            EdgeInsetsDirectional::from_steb(-5.0, 1.0, 6.0, 4.0)
        );
    }

    #[test]
    fn constructors_and_totals() {
        assert_eq!(EdgeInsetsDirectional::ZERO, EdgeInsetsDirectional::default());
        assert_eq!(
            EdgeInsetsDirectional::symmetric(5.0, 7.0),
            EdgeInsetsDirectional::from_steb(5.0, 7.0, 5.0, 7.0)
        );
        let e = EdgeInsetsDirectional::from_steb(1.0, 2.0, 3.0, 4.0);
        assert_eq!(e.horizontal(), 4.0);
        assert_eq!(e.vertical(), 6.0);
        assert_eq!(
            e + EdgeInsetsDirectional::all(1.0),
            EdgeInsetsDirectional::from_steb(2.0, 3.0, 4.0, 5.0)
        );
        assert_eq!(
            EdgeInsetsDirectional::all(2.0).resolve(TextDirection::Rtl),
            EdgeInsets::all(2.0)
        );
    }
}
