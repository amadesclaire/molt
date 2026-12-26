//! HCT (hue, chroma, tone) color space and tonal palettes, ported from
//! Google's `material_color_utilities`, which Flutter's
//! `ColorScheme.fromSeed` uses.
//!
//! Hue and chroma come from the CAM16 color appearance model under the
//! default viewing conditions; tone is CIE L*. Converting HCT back to sRGB
//! uses the original search solver of `material_color_utilities` (binary
//! search over chroma and CAM16 lightness, the algorithm `Hct.getInt` used
//! before the closed-form `HctSolver` replaced it). It lands on the same
//! colors as the newer solver to within a step of 8-bit rounding in most
//! cases, but is not bit-identical.

use molt_core::Color;

/// D65 white point in XYZ, scaled so Y is 100.
const WHITE_POINT_D65: [f64; 3] = [95.047, 100.0, 108.883];

fn linearized(channel: f64) -> f64 {
    let normalized = channel;
    if normalized <= 0.040_449_936 {
        normalized / 12.92 * 100.0
    } else {
        ((normalized + 0.055) / 1.055).powf(2.4) * 100.0
    }
}

fn delinearized(rgb_component: f64) -> f64 {
    let normalized = rgb_component / 100.0;
    let v = if normalized <= 0.003_130_8 {
        normalized * 12.92
    } else {
        1.055 * normalized.powf(1.0 / 2.4) - 0.055
    };
    v.clamp(0.0, 1.0)
}

fn lab_f(t: f64) -> f64 {
    let e = 216.0 / 24389.0;
    let kappa = 24389.0 / 27.0;
    if t > e {
        t.cbrt()
    } else {
        (kappa * t + 16.0) / 116.0
    }
}

fn lab_invf(ft: f64) -> f64 {
    let e = 216.0 / 24389.0;
    let kappa = 24389.0 / 27.0;
    let ft3 = ft * ft * ft;
    if ft3 > e { ft3 } else { (116.0 * ft - 16.0) / kappa }
}

/// Y (0 to 100) for an L* (0 to 100).
pub fn y_from_lstar(lstar: f64) -> f64 {
    100.0 * lab_invf((lstar + 16.0) / 116.0)
}

/// L* (0 to 100) for a Y (0 to 100).
pub fn lstar_from_y(y: f64) -> f64 {
    116.0 * lab_f(y / 100.0) - 16.0
}

/// sRGB channels of `color` in 0..=1, rounded to 8 bits like an ARGB int.
fn rgb8(color: Color) -> [f64; 3] {
    let [r, g, b, _] = color.to_rgba8();
    [f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0]
}

fn xyz_from_color(color: Color) -> [f64; 3] {
    let [r, g, b] = rgb8(color);
    let (r, g, b) = (linearized(r), linearized(g), linearized(b));
    [
        0.412_338_95 * r + 0.357_620_64 * g + 0.180_510_42 * b,
        0.2126 * r + 0.7152 * g + 0.0722 * b,
        0.019_321_41 * r + 0.119_163_82 * g + 0.950_344_78 * b,
    ]
}

/// The sRGB color for XYZ (Y scaled to 100), each channel clamped and
/// rounded to 8 bits.
fn color_from_xyz(xyz: [f64; 3]) -> Color {
    let [x, y, z] = xyz;
    let r = 3.241_377_479_238_868_5 * x - 1.537_665_240_285_185_1 * y - 0.498_853_668_462_680_53 * z;
    let g = -0.969_145_251_300_532_1 * x + 1.875_885_345_106_787_2 * y + 0.041_565_856_169_120_61 * z;
    let b = 0.055_620_936_896_913_05 * x - 0.203_955_245_647_421_23 * y + 1.057_179_911_122_033_5 * z;
    color_from_unit_rgb(delinearized(r), delinearized(g), delinearized(b))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_u8(unit: f64) -> u8 {
    (unit * 255.0).round().clamp(0.0, 255.0) as u8
}

fn color_from_unit_rgb(r: f64, g: f64, b: f64) -> Color {
    Color::from_rgba8(to_u8(r), to_u8(g), to_u8(b), 255)
}

/// The gray with tone `lstar`.
fn color_from_lstar(lstar: f64) -> Color {
    let y = y_from_lstar(lstar);
    let c = delinearized(y);
    color_from_unit_rgb(c, c, c)
}

/// The tone (L*) of `color`.
pub fn lstar_from_color(color: Color) -> f64 {
    lstar_from_y(xyz_from_color(color)[1])
}

/// The CAM16 viewing conditions `material_color_utilities` calls default:
/// D65, an adapting luminance of `200 / pi * Y(50) / 100`, a mid gray
/// background and average surround.
#[derive(Clone, Copy, Debug)]
struct ViewingConditions {
    n: f64,
    aw: f64,
    nbb: f64,
    ncb: f64,
    c: f64,
    nc: f64,
    rgb_d: [f64; 3],
    fl: f64,
    fl_root: f64,
    z: f64,
}

impl ViewingConditions {
    fn standard() -> Self {
        let white = WHITE_POINT_D65;
        let adapting_luminance = 200.0 / std::f64::consts::PI * y_from_lstar(50.0) / 100.0;
        let background_lstar = 50.0;
        let surround = 2.0;
        let r_w = white[0] * 0.401_288 + white[1] * 0.650_173 + white[2] * -0.051_461;
        let g_w = white[0] * -0.250_268 + white[1] * 1.204_414 + white[2] * 0.045_854;
        let b_w = white[0] * -0.002_079 + white[1] * 0.048_952 + white[2] * 0.953_127;
        let f = 0.8 + surround / 10.0;
        let c = if f >= 0.9 {
            0.59 + (0.69 - 0.59) * ((f - 0.9) * 10.0)
        } else {
            0.525 + (0.59 - 0.525) * ((f - 0.8) * 10.0)
        };
        let d = (f * (1.0 - (1.0 / 3.6) * ((-adapting_luminance - 42.0) / 92.0).exp())).clamp(0.0, 1.0);
        let nc = f;
        let rgb_d = [
            d * (100.0 / r_w) + 1.0 - d,
            d * (100.0 / g_w) + 1.0 - d,
            d * (100.0 / b_w) + 1.0 - d,
        ];
        let k = 1.0 / (5.0 * adapting_luminance + 1.0);
        let k4 = k * k * k * k;
        let k4f = 1.0 - k4;
        let fl = k4 * adapting_luminance + 0.1 * k4f * k4f * (5.0 * adapting_luminance).cbrt();
        let n = y_from_lstar(background_lstar) / white[1];
        let z = 1.48 + n.sqrt();
        let nbb = 0.725 / n.powf(0.2);
        let ncb = nbb;
        let factors = [
            (fl * rgb_d[0] * r_w / 100.0).powf(0.42),
            (fl * rgb_d[1] * g_w / 100.0).powf(0.42),
            (fl * rgb_d[2] * b_w / 100.0).powf(0.42),
        ];
        let rgb_a = factors.map(|f| 400.0 * f / (f + 27.13));
        let aw = (2.0 * rgb_a[0] + rgb_a[1] + 0.05 * rgb_a[2]) * nbb;
        Self {
            n,
            aw,
            nbb,
            ncb,
            c,
            nc,
            rgb_d,
            fl,
            fl_root: fl.powf(0.25),
            z,
        }
    }
}

/// A color in CAM16: lightness `j`, chroma and hue in degrees.
#[derive(Clone, Copy, Debug)]
struct Cam16 {
    hue: f64,
    chroma: f64,
    j: f64,
    jstar: f64,
    astar: f64,
    bstar: f64,
}

fn sanitize_degrees(degrees: f64) -> f64 {
    let d = degrees % 360.0;
    if d < 0.0 { d + 360.0 } else { d }
}

impl Cam16 {
    fn from_color(color: Color, vc: &ViewingConditions) -> Self {
        let [x, y, z] = xyz_from_color(color);
        let r_c = 0.401_288 * x + 0.650_173 * y - 0.051_461 * z;
        let g_c = -0.250_268 * x + 1.204_414 * y + 0.045_854 * z;
        let b_c = -0.002_079 * x + 0.048_952 * y + 0.953_127 * z;
        let adapt = |d: f64| {
            let af = (vc.fl * d.abs() / 100.0).powf(0.42);
            d.signum() * 400.0 * af / (af + 27.13)
        };
        let r_a = adapt(vc.rgb_d[0] * r_c);
        let g_a = adapt(vc.rgb_d[1] * g_c);
        let b_a = adapt(vc.rgb_d[2] * b_c);
        let a = (11.0 * r_a + -12.0 * g_a + b_a) / 11.0;
        let b = (r_a + g_a - 2.0 * b_a) / 9.0;
        let u = (20.0 * r_a + 20.0 * g_a + 21.0 * b_a) / 20.0;
        let p2 = (40.0 * r_a + 20.0 * g_a + b_a) / 20.0;
        let hue = sanitize_degrees(b.atan2(a).to_degrees());
        let ac = p2 * vc.nbb;
        let j = 100.0 * (ac / vc.aw).powf(vc.c * vc.z);
        let hue_prime = if hue < 20.14 { hue + 360.0 } else { hue };
        let e_hue = 0.25 * ((hue_prime.to_radians() + 2.0).cos() + 3.8);
        let p1 = 50000.0 / 13.0 * e_hue * vc.nc * vc.ncb;
        let t = p1 * a.hypot(b) / (u + 0.305);
        let alpha = t.powf(0.9) * (1.64 - 0.29_f64.powf(vc.n)).powf(0.73);
        let chroma = alpha * (j / 100.0).sqrt();
        Self::with_ucs(hue, chroma, j, vc)
    }

    fn with_ucs(hue: f64, chroma: f64, j: f64, vc: &ViewingConditions) -> Self {
        let m = chroma * vc.fl_root;
        let jstar = (1.0 + 100.0 * 0.007) * j / (1.0 + 0.007 * j);
        let mstar = 1.0 / 0.0228 * (1.0 + 0.0228 * m).ln();
        let h = hue.to_radians();
        Self {
            hue,
            chroma,
            j,
            jstar,
            astar: mstar * h.cos(),
            bstar: mstar * h.sin(),
        }
    }

    fn from_jch(j: f64, chroma: f64, hue: f64, vc: &ViewingConditions) -> Self {
        Self::with_ucs(hue, chroma, j, vc)
    }

    fn distance(&self, other: &Self) -> f64 {
        let dj = self.jstar - other.jstar;
        let da = self.astar - other.astar;
        let db = self.bstar - other.bstar;
        let de_prime = (dj * dj + da * da + db * db).sqrt();
        1.41 * de_prime.powf(0.63)
    }

    /// The sRGB color, clamped to the gamut.
    fn to_color(self, vc: &ViewingConditions) -> Color {
        let alpha = if self.chroma == 0.0 || self.j == 0.0 {
            0.0
        } else {
            self.chroma / (self.j / 100.0).sqrt()
        };
        let t = (alpha / (1.64 - 0.29_f64.powf(vc.n)).powf(0.73)).powf(1.0 / 0.9);
        let h_rad = self.hue.to_radians();
        let e_hue = 0.25 * ((h_rad + 2.0).cos() + 3.8);
        let ac = vc.aw * (self.j / 100.0).powf(1.0 / vc.c / vc.z);
        let p1 = e_hue * (50000.0 / 13.0) * vc.nc * vc.ncb;
        let p2 = ac / vc.nbb;
        let (h_sin, h_cos) = h_rad.sin_cos();
        let gamma = 23.0 * (p2 + 0.305) * t / (23.0 * p1 + 11.0 * t * h_cos + 108.0 * t * h_sin);
        let a = gamma * h_cos;
        let b = gamma * h_sin;
        let r_a = (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0;
        let g_a = (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0;
        let b_a = (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0;
        let unadapt = |v: f64| {
            let base = (27.13 * v.abs() / (400.0 - v.abs())).max(0.0);
            v.signum() * (100.0 / vc.fl) * base.powf(1.0 / 0.42)
        };
        let r_f = unadapt(r_a) / vc.rgb_d[0];
        let g_f = unadapt(g_a) / vc.rgb_d[1];
        let b_f = unadapt(b_a) / vc.rgb_d[2];
        let x = 1.862_067_86 * r_f - 1.011_254_63 * g_f + 0.149_186_77 * b_f;
        let y = 0.387_526_54 * r_f + 0.621_447_44 * g_f - 0.008_973_98 * b_f;
        let z = -0.015_841_5 * r_f - 0.034_122_94 * g_f + 1.049_964_44 * b_f;
        color_from_xyz([x, y, z])
    }
}

/// A color as hue (degrees), chroma and tone (L*), Material's HCT.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hct {
    /// Hue in degrees, 0 to 360.
    pub hue: f64,
    /// Chroma, 0 to about 120 depending on hue and tone.
    pub chroma: f64,
    /// Tone (L*), 0 (black) to 100 (white).
    pub tone: f64,
}

impl Hct {
    /// The HCT of an sRGB color.
    pub fn from_color(color: Color) -> Self {
        let vc = ViewingConditions::standard();
        let cam = Cam16::from_color(color, &vc);
        Self {
            hue: cam.hue,
            chroma: cam.chroma,
            tone: lstar_from_color(color),
        }
    }

    /// The sRGB color closest to `hue`, `chroma` and `tone`: exactly the
    /// tone, the hue as close as the gamut allows, and the highest chroma up
    /// to `chroma` that fits in sRGB.
    pub fn to_color(hue: f64, chroma: f64, tone: f64) -> Color {
        let tone = tone.clamp(0.0, 100.0);
        if chroma < 1.0 || tone.round() <= 0.0 || tone.round() >= 100.0 {
            return color_from_lstar(tone);
        }
        let vc = ViewingConditions::standard();
        let hue = sanitize_degrees(hue);
        let mut high = chroma;
        let mut mid = chroma;
        let mut low: f64 = 0.0;
        let mut first = true;
        let mut answer: Option<Color> = None;
        while (low - high).abs() >= 0.4 {
            let possible = find_by_j(hue, mid, tone, &vc);
            if first {
                if let Some(found) = possible {
                    return found;
                }
                first = false;
                mid = low + (high - low) / 2.0;
                continue;
            }
            match possible {
                None => high = mid,
                Some(found) => {
                    answer = Some(found);
                    low = mid;
                }
            }
            mid = low + (high - low) / 2.0;
        }
        answer.unwrap_or_else(|| color_from_lstar(tone))
    }
}

/// Searches CAM16 lightness for a color of `hue` and `chroma` whose clipped
/// sRGB value has tone `lstar`. `None` when chroma had to be clipped too
/// much.
fn find_by_j(hue: f64, chroma: f64, lstar: f64, vc: &ViewingConditions) -> Option<Color> {
    let mut low: f64 = 0.0;
    let mut high: f64 = 100.0;
    let mut best_delta_l = 1000.0;
    let mut best_delta_e = 1000.0;
    let mut best: Option<Color> = None;
    while (low - high).abs() > 0.01 {
        let mid = low + (high - low) / 2.0;
        let clipped = Cam16::from_jch(mid, chroma, hue, vc).to_color(vc);
        let clipped_lstar = lstar_from_color(clipped);
        let dl = (lstar - clipped_lstar).abs();
        if dl < 0.2 {
            let cam_clipped = Cam16::from_color(clipped, vc);
            let de = cam_clipped.distance(&Cam16::from_jch(cam_clipped.j, cam_clipped.chroma, hue, vc));
            if de <= 1.0 && de <= best_delta_e {
                best_delta_l = dl;
                best_delta_e = de;
                best = Some(clipped);
            }
        }
        if best_delta_l == 0.0 && best_delta_e == 0.0 {
            break;
        }
        if clipped_lstar < lstar {
            low = mid;
        } else {
            high = mid;
        }
    }
    best
}

/// One hue and chroma at every tone. Material's `TonalPalette`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TonalPalette {
    /// Hue in degrees.
    pub hue: f64,
    /// Requested chroma.
    pub chroma: f64,
}

impl TonalPalette {
    /// A palette of `hue` and `chroma`.
    pub const fn new(hue: f64, chroma: f64) -> Self {
        Self { hue, chroma }
    }

    /// The color at `tone` (0 to 100).
    pub fn tone(&self, tone: f64) -> Color {
        Hct::to_color(self.hue, self.chroma, tone)
    }
}

/// The relative luminance of `color` (WCAG), 0 to 1.
pub fn relative_luminance(color: Color) -> f64 {
    xyz_from_color(color)[1] / 100.0
}

/// The WCAG contrast ratio of two colors, 1 to 21.
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_purple_round_trips() {
        let seed = Color::from_argb32(0xFF67_50A4);
        let hct = Hct::from_color(seed);
        assert!((hct.chroma - 48.0).abs() < 1.0, "{hct:?}");
        assert!((hct.tone - 40.0).abs() < 0.2, "{hct:?}");
        let back = Hct::to_color(hct.hue, hct.chroma, hct.tone);
        let [r, g, b, _] = back.to_rgba8();
        let [sr, sg, sb, _] = seed.to_rgba8();
        assert!(
            r.abs_diff(sr) <= 2 && g.abs_diff(sg) <= 2 && b.abs_diff(sb) <= 2,
            "{back:?}"
        );
    }

    #[test]
    fn tones_are_exact() {
        let palette = TonalPalette::new(282.8, 36.0);
        for tone in [10.0, 30.0, 40.0, 80.0, 90.0] {
            let c = palette.tone(tone);
            assert!((lstar_from_color(c) - tone).abs() < 0.6, "{tone} {c:?}");
        }
        assert_eq!(palette.tone(100.0), Color::WHITE);
        assert_eq!(palette.tone(0.0), Color::BLACK);
    }

    #[test]
    fn blue_matches_material_color_utilities() {
        // material_color_utilities: 0xFF0000FF is hue 282.788, chroma
        // 87.230, tone 32.302.
        let hct = Hct::from_color(Color::from_argb32(0xFF00_00FF));
        assert!((hct.hue - 282.788).abs() < 0.01, "{hct:?}");
        assert!((hct.chroma - 87.230).abs() < 0.01, "{hct:?}");
        assert!((hct.tone - 32.302).abs() < 0.01, "{hct:?}");
    }

    #[test]
    fn baseline_primary_tone_40() {
        // The M3 baseline primary 0xFF6750A4 is (to within rounding) tone
        // 40 of its own hue at chroma 48.
        let hue = Hct::from_color(Color::from_argb32(0xFF67_50A4)).hue;
        let c = TonalPalette::new(hue, 48.0).tone(40.0);
        let [r, g, b, _] = c.to_rgba8();
        assert!(
            r.abs_diff(0x67) <= 3 && g.abs_diff(0x50) <= 3 && b.abs_diff(0xA4) <= 3,
            "{c:?}"
        );
    }

    #[test]
    fn contrast_of_black_and_white() {
        assert!((contrast_ratio(Color::BLACK, Color::WHITE) - 21.0).abs() < 1e-9);
    }
}
