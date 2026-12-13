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

    /// Linear interpolation between two colors, component by component.
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let mix = |x: f32, y: f32| x + (y - x) * t;
        Self::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::BLACK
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
    fn out_of_range_components_clamp() {
        assert_eq!(Color::new(2.0, -1.0, 0.5, 1.0).to_rgba8(), [255, 0, 128, 255]);
    }
}
