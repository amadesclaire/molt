//! How shapes are filled or stroked.

use molt_core::Color;

use crate::Shader;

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

/// How the ends of open stroked lines are drawn.
///
/// Mirrors Flutter's `StrokeCap`. The default is [`Butt`](Self::Butt), as in
/// Flutter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StrokeCap {
    /// The line ends flat, exactly at its end point.
    #[default]
    Butt,
    /// The line ends in a half circle centered on its end point.
    Round,
    /// The line ends flat, extended past its end point by half the stroke
    /// width.
    Square,
}

/// How the corners between stroked segments are drawn.
///
/// Mirrors Flutter's `StrokeJoin`. The default is [`Miter`](Self::Miter), as
/// in Flutter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StrokeJoin {
    /// Sharp corners, cut off to a bevel when the miter would be longer than
    /// [`Paint::stroke_miter_limit`] times half the stroke width.
    #[default]
    Miter,
    /// Rounded corners.
    Round,
    /// Corners cut off flat.
    Bevel,
}

/// How a drawing is combined with what is already on the canvas.
///
/// Mirrors Flutter's `BlendMode`, with the same names and the same order.
/// "Source" is what is being drawn, "destination" is what is below it. The
/// default is [`SrcOver`](Self::SrcOver), ordinary painting.
///
/// The first group are the Porter-Duff compositing operators, then come
/// the separable blend modes, which work on each color channel on its own,
/// and the non-separable ones, which work on hue, saturation and luminosity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// Clears source and destination to transparent.
    Clear,
    /// Replaces the destination with the source.
    Src,
    /// Keeps the destination and drops the source.
    Dst,
    /// Draws the source over the destination. Ordinary painting.
    #[default]
    SrcOver,
    /// Draws the source under the destination.
    DstOver,
    /// Keeps the source only where the destination is opaque.
    SrcIn,
    /// Keeps the destination only where the source is opaque.
    DstIn,
    /// Keeps the source only where the destination is transparent.
    SrcOut,
    /// Keeps the destination only where the source is transparent.
    DstOut,
    /// Draws the source over the destination, only where the destination is
    /// opaque.
    SrcATop,
    /// Draws the destination over the source, only where the source is
    /// opaque.
    DstATop,
    /// Keeps source and destination only where they do not overlap.
    Xor,
    /// Adds source and destination, clamped to one.
    Plus,
    /// Multiplies every channel, alpha included.
    Modulate,
    /// Inverse of multiplying the inverses: always lighter.
    Screen,
    /// Multiply or screen, depending on the destination.
    Overlay,
    /// The darker of source and destination, per channel.
    Darken,
    /// The lighter of source and destination, per channel.
    Lighten,
    /// Brightens the destination to reflect the source.
    ColorDodge,
    /// Darkens the destination to reflect the source.
    ColorBurn,
    /// Multiply or screen, depending on the source.
    HardLight,
    /// A softer version of [`HardLight`](Self::HardLight).
    SoftLight,
    /// The absolute difference of source and destination.
    Difference,
    /// Like [`Difference`](Self::Difference) with lower contrast.
    Exclusion,
    /// Multiplies source and destination colors. Always darker.
    Multiply,
    /// The hue of the source with the saturation and luminosity of the
    /// destination.
    Hue,
    /// The saturation of the source with the hue and luminosity of the
    /// destination.
    Saturation,
    /// The hue and saturation of the source with the luminosity of the
    /// destination.
    Color,
    /// The luminosity of the source with the hue and saturation of the
    /// destination.
    Luminosity,
}

impl BlendMode {
    /// Every blend mode, in Flutter's order.
    pub const ALL: [Self; 29] = [
        Self::Clear,
        Self::Src,
        Self::Dst,
        Self::SrcOver,
        Self::DstOver,
        Self::SrcIn,
        Self::DstIn,
        Self::SrcOut,
        Self::DstOut,
        Self::SrcATop,
        Self::DstATop,
        Self::Xor,
        Self::Plus,
        Self::Modulate,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::ColorDodge,
        Self::ColorBurn,
        Self::HardLight,
        Self::SoftLight,
        Self::Difference,
        Self::Exclusion,
        Self::Multiply,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
    ];
}

/// How images are sampled when they are scaled.
///
/// Mirrors Flutter's `FilterQuality`. The default is [`None`](Self::None), as
/// for Flutter's `Paint`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterQuality {
    /// Nearest-neighbor sampling: crisp pixels.
    #[default]
    None,
    /// Bilinear sampling.
    Low,
    /// Bilinear sampling. Flutter adds mipmaps here, molt does not yet.
    Medium,
    /// Bicubic sampling.
    High,
}

/// A description of how to draw a shape.
///
/// Mirrors Flutter's `Paint`. The defaults match Flutter: opaque black,
/// filled, hairline stroke width, butt caps, miter joins with a limit of 4,
/// source-over blending, no shader, no blur, nearest-neighbor image
/// sampling, anti-aliased.
///
/// When a [`shader`](Self::shader) is set it replaces the color, except for
/// the color's alpha, which still scales the shader's output, as in Flutter.
#[derive(Clone, Debug, PartialEq)]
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
    /// How the ends of open strokes are drawn.
    pub stroke_cap: StrokeCap,
    /// How corners of strokes are drawn.
    pub stroke_join: StrokeJoin,
    /// The longest a miter join may be, in multiples of half the stroke
    /// width, before it is drawn as a bevel. Only used with
    /// [`StrokeJoin::Miter`].
    pub stroke_miter_limit: f64,
    /// How the drawing is combined with what is already on the canvas.
    pub blend_mode: BlendMode,
    /// Fills the shape with a gradient instead of [`color`](Self::color).
    pub shader: Option<Shader>,
    /// Standard deviation of a Gaussian blur applied to the shape, in local
    /// logical pixels. Flutter's `MaskFilter.blur(BlurStyle.normal, sigma)`.
    ///
    /// `None`, zero, negative and NaN values mean no blur.
    pub mask_blur_sigma: Option<f64>,
    /// How images are sampled when drawn scaled.
    pub filter_quality: FilterQuality,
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
            stroke_cap: StrokeCap::Butt,
            stroke_join: StrokeJoin::Miter,
            stroke_miter_limit: 4.0,
            blend_mode: BlendMode::SrcOver,
            shader: None,
            mask_blur_sigma: None,
            filter_quality: FilterQuality::None,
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

    /// Returns a copy with a different stroke cap.
    pub const fn with_stroke_cap(mut self, cap: StrokeCap) -> Self {
        self.stroke_cap = cap;
        self
    }

    /// Returns a copy with a different stroke join.
    pub const fn with_stroke_join(mut self, join: StrokeJoin) -> Self {
        self.stroke_join = join;
        self
    }

    /// Returns a copy with a different miter limit.
    pub const fn with_stroke_miter_limit(mut self, limit: f64) -> Self {
        self.stroke_miter_limit = limit;
        self
    }

    /// Returns a copy with a different blend mode.
    pub const fn with_blend_mode(mut self, mode: BlendMode) -> Self {
        self.blend_mode = mode;
        self
    }

    /// Returns a copy that fills with `shader`.
    pub fn with_shader(mut self, shader: impl Into<Shader>) -> Self {
        self.shader = Some(shader.into());
        self
    }

    /// Returns a copy with no shader.
    pub fn without_shader(mut self) -> Self {
        self.shader = None;
        self
    }

    /// Returns a copy blurred with standard deviation `sigma`.
    pub const fn with_mask_blur(mut self, sigma: f64) -> Self {
        self.mask_blur_sigma = Some(sigma);
        self
    }

    /// Returns a copy with a different image filter quality.
    pub const fn with_filter_quality(mut self, quality: FilterQuality) -> Self {
        self.filter_quality = quality;
        self
    }

    /// Returns a copy with anti-aliasing switched on or off.
    pub const fn with_anti_alias(mut self, anti_alias: bool) -> Self {
        self.anti_alias = anti_alias;
        self
    }

    /// Whether this paint strokes rather than fills.
    pub fn is_stroke(&self) -> bool {
        self.style == PaintStyle::Stroke
    }

    /// The blur sigma that applies: [`mask_blur_sigma`](Self::mask_blur_sigma)
    /// when it is finite and above zero, otherwise `None`.
    pub fn effective_blur_sigma(&self) -> Option<f64> {
        self.mask_blur_sigma.filter(|s| s.is_finite() && *s > 0.0)
    }
}

impl Default for Paint {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use molt_core::Offset;

    use super::*;
    use crate::{ColorStop, Gradient, TileMode};

    #[test]
    fn defaults_match_flutter() {
        let p = Paint::default();
        assert_eq!(p.color, Color::BLACK);
        assert_eq!(p.style, PaintStyle::Fill);
        assert_eq!(p.stroke_width, 0.0);
        assert_eq!(p.stroke_cap, StrokeCap::Butt);
        assert_eq!(p.stroke_join, StrokeJoin::Miter);
        assert_eq!(p.stroke_miter_limit, 4.0);
        assert_eq!(p.blend_mode, BlendMode::SrcOver);
        assert_eq!(p.shader, None);
        assert_eq!(p.mask_blur_sigma, None);
        assert_eq!(p.filter_quality, FilterQuality::None);
        assert!(p.anti_alias);
        assert!(!p.is_stroke());
        assert_eq!(p, Paint::new());
        assert_eq!(StrokeCap::default(), StrokeCap::Butt);
        assert_eq!(StrokeJoin::default(), StrokeJoin::Miter);
        assert_eq!(BlendMode::default(), BlendMode::SrcOver);
        assert_eq!(FilterQuality::default(), FilterQuality::None);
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

    #[test]
    fn new_field_builders() {
        let gradient = Gradient::linear(
            Offset::ZERO,
            Offset::new(10.0, 0.0),
            ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]),
            TileMode::Clamp,
        );
        let p = Paint::stroke(Color::BLACK, 4.0)
            .with_stroke_cap(StrokeCap::Round)
            .with_stroke_join(StrokeJoin::Bevel)
            .with_stroke_miter_limit(10.0)
            .with_blend_mode(BlendMode::Multiply)
            .with_shader(gradient.clone())
            .with_mask_blur(2.5)
            .with_filter_quality(FilterQuality::High);
        assert_eq!(p.stroke_cap, StrokeCap::Round);
        assert_eq!(p.stroke_join, StrokeJoin::Bevel);
        assert_eq!(p.stroke_miter_limit, 10.0);
        assert_eq!(p.blend_mode, BlendMode::Multiply);
        assert_eq!(p.shader, Some(Shader::Gradient(gradient)));
        assert_eq!(p.mask_blur_sigma, Some(2.5));
        assert_eq!(p.effective_blur_sigma(), Some(2.5));
        assert_eq!(p.filter_quality, FilterQuality::High);
        assert_eq!(p.clone().without_shader().shader, None);
    }

    #[test]
    fn effective_blur_ignores_degenerate_sigmas() {
        for sigma in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(Paint::new().with_mask_blur(sigma).effective_blur_sigma(), None);
        }
        assert_eq!(Paint::new().effective_blur_sigma(), None);
    }

    #[test]
    fn blend_mode_list_is_complete_and_unique() {
        let all = BlendMode::ALL;
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(all[3], BlendMode::SrcOver);
        assert_eq!(all[28], BlendMode::Luminosity);
    }
}
