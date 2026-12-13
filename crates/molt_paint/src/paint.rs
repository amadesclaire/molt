//! How shapes are filled or stroked.

use molt_core::Color;

/// Whether a shape is filled or outlined.
///
/// Mirrors Flutter's `PaintingStyle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PaintStyle {
    /// Paint the inside of the shape.
    #[default]
    Fill,
    /// Paint a line along the edge of the shape, [`Paint::stroke_width`] wide.
    Stroke,
}

/// A description of how to draw a shape.
///
/// Mirrors the subset of Flutter's `Paint` that molt supports so far. The
/// defaults match Flutter: opaque black, filled, hairline stroke width,
/// anti-aliased.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// The color to paint with.
    pub color: Color,
    /// Fill or stroke.
    pub style: PaintStyle,
    /// Width of strokes in logical pixels, centered on the shape's edge.
    ///
    /// Zero means a hairline, which backends draw about one pixel wide.
    /// Ignored for [`PaintStyle::Fill`], except by lines, which are always
    /// stroked.
    pub stroke_width: f64,
    /// Whether edges are anti-aliased.
    pub anti_alias: bool,
}

impl Paint {
    /// The default paint: opaque black fill.
    pub const fn new() -> Self {
        Self {
            color: Color::BLACK,
            style: PaintStyle::Fill,
            stroke_width: 0.0,
            anti_alias: true,
        }
    }

    /// A fill with `color`.
    pub const fn fill(color: Color) -> Self {
        Self::new().with_color(color)
    }

    /// A stroke with `color`, `width` logical pixels wide.
    pub const fn stroke(color: Color, width: f64) -> Self {
        Self::new()
            .with_color(color)
            .with_style(PaintStyle::Stroke)
            .with_stroke_width(width)
    }

    /// Returns a copy with a different color.
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Returns a copy with a different style.
    pub const fn with_style(mut self, style: PaintStyle) -> Self {
        self.style = style;
        self
    }

    /// Returns a copy with a different stroke width.
    pub const fn with_stroke_width(mut self, width: f64) -> Self {
        self.stroke_width = width;
        self
    }

    /// Returns a copy with anti-aliasing switched on or off.
    pub const fn with_anti_alias(mut self, anti_alias: bool) -> Self {
        self.anti_alias = anti_alias;
        self
    }

    /// Whether this paint strokes rather than fills.
    pub fn is_stroke(self) -> bool {
        self.style == PaintStyle::Stroke
    }
}

impl Default for Paint {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_flutter() {
        let p = Paint::default();
        assert_eq!(p.color, Color::BLACK);
        assert_eq!(p.style, PaintStyle::Fill);
        assert_eq!(p.stroke_width, 0.0);
        assert!(p.anti_alias);
        assert!(!p.is_stroke());
        assert_eq!(p, Paint::new());
    }

    #[test]
    fn builders() {
        let f = Paint::fill(Color::RED);
        assert_eq!(f.color, Color::RED);
        assert_eq!(f.style, PaintStyle::Fill);

        let s = Paint::stroke(Color::BLUE, 3.0);
        assert_eq!(s.color, Color::BLUE);
        assert!(s.is_stroke());
        assert_eq!(s.stroke_width, 3.0);

        let p = Paint::new()
            .with_color(Color::GREEN)
            .with_style(PaintStyle::Stroke)
            .with_stroke_width(2.0)
            .with_anti_alias(false);
        assert_eq!(p, Paint::stroke(Color::GREEN, 2.0).with_anti_alias(false));
    }
}
