//! Material 3 color roles. Flutter's `ColorScheme`.

use molt_core::Color;

use crate::hct::{Hct, TonalPalette};

/// Light or dark. Flutter's `Brightness`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Brightness {
    /// Dark content on a light background.
    #[default]
    Light,
    /// Light content on a dark background.
    Dark,
}

/// Every Material 3 color role. Flutter's `ColorScheme`.
///
/// `surface_variant` is kept for code that still uses it; Material 3
/// components here read `surface_container_highest` instead, as Flutter
/// does since 3.22.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)] // The role names are the documentation.
pub struct ColorScheme {
    pub brightness: Brightness,
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub primary_fixed: Color,
    pub primary_fixed_dim: Color,
    pub on_primary_fixed: Color,
    pub on_primary_fixed_variant: Color,
    pub secondary: Color,
    pub on_secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub secondary_fixed: Color,
    pub secondary_fixed_dim: Color,
    pub on_secondary_fixed: Color,
    pub on_secondary_fixed_variant: Color,
    pub tertiary: Color,
    pub on_tertiary: Color,
    pub tertiary_container: Color,
    pub on_tertiary_container: Color,
    pub tertiary_fixed: Color,
    pub tertiary_fixed_dim: Color,
    pub on_tertiary_fixed: Color,
    pub on_tertiary_fixed_variant: Color,
    pub error: Color,
    pub on_error: Color,
    pub error_container: Color,
    pub on_error_container: Color,
    pub surface: Color,
    pub on_surface: Color,
    pub surface_variant: Color,
    pub on_surface_variant: Color,
    pub surface_dim: Color,
    pub surface_bright: Color,
    pub surface_container_lowest: Color,
    pub surface_container_low: Color,
    pub surface_container: Color,
    pub surface_container_high: Color,
    pub surface_container_highest: Color,
    pub outline: Color,
    pub outline_variant: Color,
    pub shadow: Color,
    pub scrim: Color,
    pub inverse_surface: Color,
    pub on_inverse_surface: Color,
    pub inverse_primary: Color,
    pub surface_tint: Color,
}

const fn c(argb: u32) -> Color {
    Color::from_argb32(argb)
}

impl ColorScheme {
    /// The Material 3 baseline light scheme (seed `0xFF6750A4`), the
    /// values Flutter's Material 3 `ThemeData()` uses.
    ///
    /// Flutter's `ColorScheme.light()` constructor still returns the old
    /// Material 2 purple (`0xFF6200EE`); here `light()` is the Material 3
    /// baseline, since this library only implements Material 3.
    pub const fn light() -> Self {
        Self {
            brightness: Brightness::Light,
            primary: c(0xFF67_50A4),
            on_primary: c(0xFFFF_FFFF),
            primary_container: c(0xFFEA_DDFF),
            on_primary_container: c(0xFF21_005D),
            primary_fixed: c(0xFFEA_DDFF),
            primary_fixed_dim: c(0xFFD0_BCFF),
            on_primary_fixed: c(0xFF21_005D),
            on_primary_fixed_variant: c(0xFF4F_378B),
            secondary: c(0xFF62_5B71),
            on_secondary: c(0xFFFF_FFFF),
            secondary_container: c(0xFFE8_DEF8),
            on_secondary_container: c(0xFF1D_192B),
            secondary_fixed: c(0xFFE8_DEF8),
            secondary_fixed_dim: c(0xFFCC_C2DC),
            on_secondary_fixed: c(0xFF1D_192B),
            on_secondary_fixed_variant: c(0xFF4A_4458),
            tertiary: c(0xFF7D_5260),
            on_tertiary: c(0xFFFF_FFFF),
            tertiary_container: c(0xFFFF_D8E4),
            on_tertiary_container: c(0xFF31_111D),
            tertiary_fixed: c(0xFFFF_D8E4),
            tertiary_fixed_dim: c(0xFFEF_B8C8),
            on_tertiary_fixed: c(0xFF31_111D),
            on_tertiary_fixed_variant: c(0xFF63_3B48),
            error: c(0xFFB3_261E),
            on_error: c(0xFFFF_FFFF),
            error_container: c(0xFFF9_DEDC),
            on_error_container: c(0xFF41_0E0B),
            surface: c(0xFFFE_F7FF),
            on_surface: c(0xFF1D_1B20),
            surface_variant: c(0xFFE7_E0EC),
            on_surface_variant: c(0xFF49_454F),
            surface_dim: c(0xFFDE_D8E1),
            surface_bright: c(0xFFFE_F7FF),
            surface_container_lowest: c(0xFFFF_FFFF),
            surface_container_low: c(0xFFF7_F2FA),
            surface_container: c(0xFFF3_EDF7),
            surface_container_high: c(0xFFEC_E6F0),
            surface_container_highest: c(0xFFE6_E0E9),
            outline: c(0xFF79_747E),
            outline_variant: c(0xFFCA_C4D0),
            shadow: c(0xFF00_0000),
            scrim: c(0xFF00_0000),
            inverse_surface: c(0xFF32_2F35),
            on_inverse_surface: c(0xFFF5_EFF7),
            inverse_primary: c(0xFFD0_BCFF),
            surface_tint: c(0xFF67_50A4),
        }
    }

    /// The Material 3 baseline dark scheme (seed `0xFF6750A4`).
    pub const fn dark() -> Self {
        Self {
            brightness: Brightness::Dark,
            primary: c(0xFFD0_BCFF),
            on_primary: c(0xFF38_1E72),
            primary_container: c(0xFF4F_378B),
            on_primary_container: c(0xFFEA_DDFF),
            primary_fixed: c(0xFFEA_DDFF),
            primary_fixed_dim: c(0xFFD0_BCFF),
            on_primary_fixed: c(0xFF21_005D),
            on_primary_fixed_variant: c(0xFF4F_378B),
            secondary: c(0xFFCC_C2DC),
            on_secondary: c(0xFF33_2D41),
            secondary_container: c(0xFF4A_4458),
            on_secondary_container: c(0xFFE8_DEF8),
            secondary_fixed: c(0xFFE8_DEF8),
            secondary_fixed_dim: c(0xFFCC_C2DC),
            on_secondary_fixed: c(0xFF1D_192B),
            on_secondary_fixed_variant: c(0xFF4A_4458),
            tertiary: c(0xFFEF_B8C8),
            on_tertiary: c(0xFF49_2532),
            tertiary_container: c(0xFF63_3B48),
            on_tertiary_container: c(0xFFFF_D8E4),
            tertiary_fixed: c(0xFFFF_D8E4),
            tertiary_fixed_dim: c(0xFFEF_B8C8),
            on_tertiary_fixed: c(0xFF31_111D),
            on_tertiary_fixed_variant: c(0xFF63_3B48),
            error: c(0xFFF2_B8B5),
            on_error: c(0xFF60_1410),
            error_container: c(0xFF8C_1D18),
            on_error_container: c(0xFFF9_DEDC),
            surface: c(0xFF14_1218),
            on_surface: c(0xFFE6_E0E9),
            surface_variant: c(0xFF49_454F),
            on_surface_variant: c(0xFFCA_C4D0),
            surface_dim: c(0xFF14_1218),
            surface_bright: c(0xFF3B_383E),
            surface_container_lowest: c(0xFF0F_0D13),
            surface_container_low: c(0xFF1D_1B20),
            surface_container: c(0xFF21_1F26),
            surface_container_high: c(0xFF2B_2930),
            surface_container_highest: c(0xFF36_343B),
            outline: c(0xFF93_8F99),
            outline_variant: c(0xFF49_454F),
            shadow: c(0xFF00_0000),
            scrim: c(0xFF00_0000),
            inverse_surface: c(0xFFE6_E0E9),
            on_inverse_surface: c(0xFF32_2F35),
            inverse_primary: c(0xFF67_50A4),
            surface_tint: c(0xFFD0_BCFF),
        }
    }

    /// The baseline scheme for `brightness`.
    pub const fn baseline(brightness: Brightness) -> Self {
        match brightness {
            Brightness::Light => Self::light(),
            Brightness::Dark => Self::dark(),
        }
    }

    /// A scheme generated from one seed color, like Flutter's
    /// `ColorScheme.fromSeed` with its default `tonalSpot` variant.
    ///
    /// The seed's HCT hue drives five tonal palettes (primary chroma 36,
    /// secondary 16, tertiary at hue + 60 with chroma 24, neutral 6,
    /// neutral variant 8, and an error palette at hue 25, chroma 84), and
    /// each role takes the classic Material 3 tone of its palette (for
    /// example primary is tone 40 in light and 80 in dark). The newer
    /// `DynamicScheme` contrast adjustments Flutter applies on top of the
    /// tones are not ported, so a few roles can differ by a tone step.
    #[allow(clippy::too_many_lines, reason = "one table of defaults or one widget tree")]
    pub fn from_seed(seed: Color, brightness: Brightness) -> Self {
        let hct = Hct::from_color(seed);
        let primary = TonalPalette::new(hct.hue, 36.0);
        let secondary = TonalPalette::new(hct.hue, 16.0);
        let tertiary = TonalPalette::new(hct.hue + 60.0, 24.0);
        let neutral = TonalPalette::new(hct.hue, 6.0);
        let neutral_variant = TonalPalette::new(hct.hue, 8.0);
        let error = TonalPalette::new(25.0, 84.0);
        let p = |t| primary.tone(t);
        let s = |t| secondary.tone(t);
        let t3 = |t| tertiary.tone(t);
        let n = |t| neutral.tone(t);
        let nv = |t| neutral_variant.tone(t);
        let e = |t| error.tone(t);
        let fixed = |pal: &dyn Fn(f64) -> Color| (pal(90.0), pal(80.0), pal(10.0), pal(30.0));
        let (primary_fixed, primary_fixed_dim, on_primary_fixed, on_primary_fixed_variant) = fixed(&p);
        let (secondary_fixed, secondary_fixed_dim, on_secondary_fixed, on_secondary_fixed_variant) =
            fixed(&s);
        let (tertiary_fixed, tertiary_fixed_dim, on_tertiary_fixed, on_tertiary_fixed_variant) = fixed(&t3);
        match brightness {
            Brightness::Light => Self {
                brightness,
                primary: p(40.0),
                on_primary: p(100.0),
                primary_container: p(90.0),
                on_primary_container: p(10.0),
                primary_fixed,
                primary_fixed_dim,
                on_primary_fixed,
                on_primary_fixed_variant,
                secondary: s(40.0),
                on_secondary: s(100.0),
                secondary_container: s(90.0),
                on_secondary_container: s(10.0),
                secondary_fixed,
                secondary_fixed_dim,
                on_secondary_fixed,
                on_secondary_fixed_variant,
                tertiary: t3(40.0),
                on_tertiary: t3(100.0),
                tertiary_container: t3(90.0),
                on_tertiary_container: t3(10.0),
                tertiary_fixed,
                tertiary_fixed_dim,
                on_tertiary_fixed,
                on_tertiary_fixed_variant,
                error: e(40.0),
                on_error: e(100.0),
                error_container: e(90.0),
                on_error_container: e(10.0),
                surface: n(98.0),
                on_surface: n(10.0),
                surface_variant: nv(90.0),
                on_surface_variant: nv(30.0),
                surface_dim: n(87.0),
                surface_bright: n(98.0),
                surface_container_lowest: n(100.0),
                surface_container_low: n(96.0),
                surface_container: n(94.0),
                surface_container_high: n(92.0),
                surface_container_highest: n(90.0),
                outline: nv(50.0),
                outline_variant: nv(80.0),
                shadow: n(0.0),
                scrim: n(0.0),
                inverse_surface: n(20.0),
                on_inverse_surface: n(95.0),
                inverse_primary: p(80.0),
                surface_tint: p(40.0),
            },
            Brightness::Dark => Self {
                brightness,
                primary: p(80.0),
                on_primary: p(20.0),
                primary_container: p(30.0),
                on_primary_container: p(90.0),
                primary_fixed,
                primary_fixed_dim,
                on_primary_fixed,
                on_primary_fixed_variant,
                secondary: s(80.0),
                on_secondary: s(20.0),
                secondary_container: s(30.0),
                on_secondary_container: s(90.0),
                secondary_fixed,
                secondary_fixed_dim,
                on_secondary_fixed,
                on_secondary_fixed_variant,
                tertiary: t3(80.0),
                on_tertiary: t3(20.0),
                tertiary_container: t3(30.0),
                on_tertiary_container: t3(90.0),
                tertiary_fixed,
                tertiary_fixed_dim,
                on_tertiary_fixed,
                on_tertiary_fixed_variant,
                error: e(80.0),
                on_error: e(20.0),
                error_container: e(30.0),
                on_error_container: e(90.0),
                surface: n(6.0),
                on_surface: n(90.0),
                surface_variant: nv(30.0),
                on_surface_variant: nv(80.0),
                surface_dim: n(6.0),
                surface_bright: n(24.0),
                surface_container_lowest: n(4.0),
                surface_container_low: n(10.0),
                surface_container: n(12.0),
                surface_container_high: n(17.0),
                surface_container_highest: n(22.0),
                outline: nv(60.0),
                outline_variant: nv(30.0),
                shadow: n(0.0),
                scrim: n(0.0),
                inverse_surface: n(90.0),
                on_inverse_surface: n(20.0),
                inverse_primary: p(40.0),
                surface_tint: p(80.0),
            },
        }
    }

    /// Interpolates every role between `a` and `b`. The brightness switches
    /// at the midpoint. Flutter's `ColorScheme.lerp`.
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        #[allow(clippy::cast_possible_truncation)]
        let t32 = t as f32;
        let l = |x: Color, y: Color| Color::lerp(x, y, t32);
        macro_rules! lerp_all {
            ($($f:ident),* $(,)?) => {
                Self {
                    brightness: if t < 0.5 { a.brightness } else { b.brightness },
                    $($f: l(a.$f, b.$f),)*
                }
            };
        }
        lerp_all!(
            primary,
            on_primary,
            primary_container,
            on_primary_container,
            primary_fixed,
            primary_fixed_dim,
            on_primary_fixed,
            on_primary_fixed_variant,
            secondary,
            on_secondary,
            secondary_container,
            on_secondary_container,
            secondary_fixed,
            secondary_fixed_dim,
            on_secondary_fixed,
            on_secondary_fixed_variant,
            tertiary,
            on_tertiary,
            tertiary_container,
            on_tertiary_container,
            tertiary_fixed,
            tertiary_fixed_dim,
            on_tertiary_fixed,
            on_tertiary_fixed_variant,
            error,
            on_error,
            error_container,
            on_error_container,
            surface,
            on_surface,
            surface_variant,
            on_surface_variant,
            surface_dim,
            surface_bright,
            surface_container_lowest,
            surface_container_low,
            surface_container,
            surface_container_high,
            surface_container_highest,
            outline,
            outline_variant,
            shadow,
            scrim,
            inverse_surface,
            on_inverse_surface,
            inverse_primary,
            surface_tint,
        )
    }
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self::light()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hct::{contrast_ratio, lstar_from_color};

    #[test]
    fn from_seed_contrast() {
        for seed in [
            Color::from_argb32(0xFF67_50A4),
            Color::from_argb32(0xFF00_6E1C),
            Color::from_argb32(0xFFFF_9800),
            Color::from_argb32(0xFF21_96F3),
        ] {
            for brightness in [Brightness::Light, Brightness::Dark] {
                let s = ColorScheme::from_seed(seed, brightness);
                assert!(
                    contrast_ratio(s.on_primary, s.primary) >= 4.5,
                    "{seed:?} {brightness:?}"
                );
                assert!(contrast_ratio(s.on_surface, s.surface) >= 4.5);
                assert!(contrast_ratio(s.on_primary_container, s.primary_container) >= 4.5);
                assert!(contrast_ratio(s.on_secondary_container, s.secondary_container) >= 4.5);
                assert!(contrast_ratio(s.on_error, s.error) >= 4.5);
            }
        }
    }

    #[test]
    fn from_baseline_seed_is_close_to_baseline() {
        let s = ColorScheme::from_seed(Color::from_argb32(0xFF67_50A4), Brightness::Light);
        assert!((lstar_from_color(s.primary) - 40.0).abs() < 0.6);
        assert!((lstar_from_color(s.surface) - 98.0).abs() < 0.6);
        // Hue stays purple: blue channel dominates.
        let [r, g, b, _] = s.primary.to_rgba8();
        assert!(b > r && r > g, "{:?}", s.primary);
    }

    #[test]
    fn lerp_endpoints() {
        let (a, b) = (ColorScheme::light(), ColorScheme::dark());
        assert_eq!(ColorScheme::lerp(&a, &b, 0.0), a);
        assert_eq!(ColorScheme::lerp(&a, &b, 1.0), b);
    }
}
