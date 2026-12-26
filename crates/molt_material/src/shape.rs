//! Outline shapes of Material surfaces. The subset of Flutter's
//! `ShapeBorder` classes Material 3 components use.

use molt_core::{BorderRadius, Offset, RRect, Rect, Size};
use molt_paint::Path;

/// The outline of a Material surface. Flutter's `RoundedRectangleBorder`,
/// `StadiumBorder` and `CircleBorder` (the border side lives next to the
/// shape, in [`Material::side`](crate::Material::side)).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MaterialShape {
    /// A plain rectangle.
    #[default]
    Rectangle,
    /// A rectangle with rounded corners.
    RoundedRectangle(BorderRadius),
    /// Fully rounded short ends: a pill.
    Stadium,
    /// The largest circle centered in the box.
    Circle,
}

impl MaterialShape {
    /// A rounded rectangle with circular corners of `radius`.
    pub const fn rounded(radius: f64) -> Self {
        Self::RoundedRectangle(BorderRadius::circular(radius))
    }

    /// The shape at `rect` as a rounded rectangle, or `None` for a circle.
    pub fn rrect(&self, rect: Rect) -> Option<RRect> {
        match *self {
            Self::Rectangle => Some(BorderRadius::ZERO.to_rrect(rect)),
            Self::RoundedRectangle(radius) => Some(radius.to_rrect(rect)),
            Self::Stadium => Some(BorderRadius::circular(rect.size().shortest_side() / 2.0).to_rrect(rect)),
            Self::Circle => None,
        }
    }

    /// The circle of a [`Circle`](Self::Circle) shape at `rect`.
    pub fn circle(rect: Rect) -> Rect {
        let side = rect.size().shortest_side();
        Rect::from_center(rect.center(), side, side)
    }

    /// The shape at `rect` as a path.
    pub fn path(&self, rect: Rect) -> Path {
        let mut path = Path::new();
        match self.rrect(rect) {
            Some(rounded) => path.add_rrect(rounded),
            None => path.add_oval(Self::circle(rect)),
        };
        path
    }

    /// Whether `position` (relative to the box's origin) is inside the shape
    /// for a box of `size`.
    pub fn contains(&self, size: Size, position: Offset) -> bool {
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        match self.rrect(rect) {
            Some(rounded) => rounded.contains(position),
            None => (position - rect.center()).distance() <= size.shortest_side() / 2.0,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn stadium_radius_is_half_height() {
        let rrect = MaterialShape::Stadium
            .rrect(Rect::from_ltwh(0.0, 0.0, 100.0, 40.0))
            .unwrap();
        assert_eq!(rrect.top_left.x, 20.0);
    }

    #[test]
    fn circle_contains() {
        let s = Size::new(40.0, 40.0);
        assert!(MaterialShape::Circle.contains(s, Offset::new(20.0, 20.0)));
        assert!(!MaterialShape::Circle.contains(s, Offset::new(1.0, 1.0)));
        assert!(MaterialShape::Rectangle.contains(s, Offset::new(1.0, 1.0)));
    }
}
