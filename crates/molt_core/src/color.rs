//! Colors.

/// A color with straight (non-premultiplied) alpha in the sRGB color space.
///
/// Components are stored as `f32` in the range `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Alpha. `0.0` is fully transparent, `1.0` fully opaque.
    pub a: f32,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::from_rgba8(0, 0, 0, 0);
    /// Opaque black.
    pub const BLACK: Self = Self::from_rgba8(0, 0, 0, 255);
    /// Opaque white.
    pub const WHITE: Self = Self::from_rgba8(255, 255, 255, 255);
    /// Opaque pure red.
    pub const RED: Self = Self::from_rgba8(255, 0, 0, 255);
    /// Opaque pure green.
    pub const GREEN: Self = Self::from_rgba8(0, 255, 0, 255);
    /// Opaque pure blue.
    pub const BLUE: Self = Self::from_rgba8(0, 0, 255, 255);

    /// Creates a color from float components.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Creates a color from 8-bit components.
    pub const fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    /// Creates a color from a `0xAARRGGBB` value, the form Flutter's `Color(0xFF...)` takes.
    pub const fn from_argb32(value: u32) -> Self {
        let [a, r, g, b] = value.to_be_bytes();
        Self::from_rgba8(r, g, b, a)
    }

    /// The color as 8-bit `[r, g, b, a]`.
    pub fn to_rgba8(self) -> [u8; 4] {
        [
            channel_to_u8(self.r),
            channel_to_u8(self.g),
            channel_to_u8(self.b),
            channel_to_u8(self.a),
        ]
    }

    /// The same color with a different alpha.
    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// The same color with its alpha multiplied by `opacity`.
    pub fn scale_alpha(self, opacity: f32) -> Self {
        self.with_alpha(self.a * opacity)
    }

    /// Whether the color is fully opaque.
    pub fn is_opaque(self) -> bool {
        self.a >= 1.0
    }

    /// Linear interpolation between two colors, Flutter's `Color.lerp`.
    ///
    /// Each straight-alpha component is interpolated as
    /// `x * (1 - t) + y * t`, so `t = 0` gives exactly `a` and `t = 1`
    /// exactly `b`. As in Flutter, the alpha is clamped to `0.0..=1.0` and
    /// the color components are not, so extrapolating can leave them out
    /// of range until they are drawn.
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let mix = |x: f32, y: f32| x * (1.0 - t) + y * t;
        Self::new(
            mix(a.r, b.r),
            mix(a.g, b.g),
            mix(a.b, b.b),
            clamp_unit(mix(a.a, b.a)),
        )
    }

    /// Flutter's `Color.lerp(null, color, factor)`: `color` with its alpha
    /// multiplied by `factor` and clamped to `0.0..=1.0`.
    pub fn scale_alpha_clamped(self, factor: f32) -> Self {
        self.with_alpha(clamp_unit(self.a * factor))
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
    }
}

/// Clamps to `0.0..=1.0`, mapping NaN to `1.0` as Flutter's `clampDouble`
/// does.
fn clamp_unit(value: f32) -> f32 {
    if value < 0.0 {
        0.0
    } else if value > 1.0 || value.is_nan() {
        1.0
    } else {
        value
    }
}

fn channel_to_u8(value: f32) -> u8 {
    // The clamp keeps the value in 0.0..=255.0, so the cast cannot truncate or lose the sign.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    byte
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_round_trip() {
        let c = Color::from_argb32(0x80FF_4000);
        assert_eq!(c.to_rgba8(), [0xFF, 0x40, 0x00, 0x80]);
    }

    #[test]
    fn lerp_midpoint() {
        let c = Color::lerp(Color::BLACK, Color::WHITE, 0.5);
        assert_eq!(c.to_rgba8(), [128, 128, 128, 255]);
    }

    #[test]
    fn lerp_matches_flutter() {
        let a = Color::new(0.2, 0.4, 0.6, 0.8);
        let b = Color::new(0.6, 0.0, 1.0, 0.4);
        assert_eq!(Color::lerp(a, b, 0.0), a);
        assert_eq!(Color::lerp(a, b, 1.0), b);
        let mid = Color::lerp(a, b, 0.5);
        for (got, want) in [(mid.r, 0.4), (mid.g, 0.2), (mid.b, 0.8), (mid.a, 0.6)] {
            assert!((got - want).abs() < 1e-6, "{mid:?}");
        }
        // Extrapolating: alpha 0.8 -> 0.4 at t = 3 is -0.4, clamped to 0.
        // Color components are not clamped: red 0.2 -> 0.6 gives 1.4.
        let far = Color::lerp(a, b, 3.0);
        assert!((far.r - 1.4).abs() < 1e-6, "{far:?}");
        assert!((far.g - -0.8).abs() < 1e-6, "{far:?}");
        assert_eq!(far.a, 0.0);
        let back = Color::lerp(a, b, -1.0);
        assert!((back.a - 1.0).abs() < 1e-6, "{back:?}");
        assert_eq!(Color::lerp(a, b, -2.0).a, 1.0);
    }

    #[test]
    fn scale_alpha_clamped() {
        let c = Color::new(1.0, 0.5, 0.0, 0.5);
        assert_eq!(c.scale_alpha_clamped(0.5), Color::new(1.0, 0.5, 0.0, 0.25));
        assert_eq!(c.scale_alpha_clamped(4.0).a, 1.0);
        assert_eq!(c.scale_alpha_clamped(-1.0).a, 0.0);
    }

    #[test]
    fn out_of_range_components_clamp() {
        assert_eq!(Color::new(2.0, -1.0, 0.5, 1.0).to_rgba8(), [255, 0, 128, 255]);
    }
}
