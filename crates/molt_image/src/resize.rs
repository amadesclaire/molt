//! High-quality downscaling: an exact area average in linear light.

use std::sync::OnceLock;

use molt_paint::Image;

use crate::ImageError;

/// Scales `image` to `width` x `height`.
///
/// Each output pixel is the exact area-weighted average of the source pixels
/// it covers (a box filter whose support is the output pixel's footprint,
/// including partial pixels at its edges). Averaging happens in linear
/// light on premultiplied alpha: sRGB values are linearized, multiplied by
/// alpha, averaged, divided by the averaged alpha and encoded back to sRGB.
/// So a 1-pixel black and white checkerboard halves to a uniform sRGB 188
/// (linear 0.5), not 128, and transparent pixels do not bleed their color
/// into opaque neighbors.
///
/// This is meant for shrinking. Enlarging works (each output pixel takes the
/// source pixel under it, blended at boundaries) but is no better than
/// bilinear sampling at draw time.
///
/// # Errors
///
/// [`ImageError::InvalidTarget`] when `width` or `height` is zero, or
/// [`ImageError::Empty`] for an empty `image`.
pub fn resize(image: &Image, width: u32, height: u32) -> Result<Image, ImageError> {
    if width == 0 || height == 0 {
        return Err(ImageError::InvalidTarget);
    }
    if image.width() == 0 || image.height() == 0 {
        return Err(ImageError::Empty);
    }
    let pixels = resize_rgba(image.data(), image.width(), image.height(), width, height);
    Image::new(width, height, pixels).map_err(|_| ImageError::LimitsExceeded)
}

/// The size to decode to for optional targets, as Flutter's engine computes
/// it: a missing side follows the aspect ratio, rounded, at least 1.
pub(crate) fn target_size(width: u32, height: u32, tw: Option<u32>, th: Option<u32>) -> (u32, u32) {
    let scaled = |num: u32, from: u32, other: u32| -> u32 {
        if from == 0 {
            return other;
        }
        let v = (u64::from(num) * u64::from(other) * 2 + u64::from(from)) / (u64::from(from) * 2);
        u32::try_from(v.max(1)).unwrap_or(u32::MAX)
    };
    match (tw, th) {
        (None, None) => (width, height),
        (Some(w), None) => (w, scaled(w, width, height)),
        (None, Some(h)) => (scaled(h, height, width), h),
        (Some(w), Some(h)) => (w, h),
    }
}

/// One output sample's source taps: `(first source index, weights)`.
struct Taps {
    first: usize,
    weights: Vec<f32>,
}

/// The area weights mapping `src` samples onto `dst` samples along one axis.
fn taps(src: u32, dst: u32) -> Vec<Taps> {
    let scale = f64::from(src) / f64::from(dst);
    (0..dst)
        .map(|i| {
            let start = f64::from(i) * scale;
            let end = start + scale;
            let first = start.floor();
            let last = end.ceil().min(f64::from(src));
            let mut weights = Vec::new();
            let mut x = first;
            while x < last {
                let overlap = (end.min(x + 1.0) - start.max(x)).max(0.0);
                weights.push(overlap);
                x += 1.0;
            }
            let total: f64 = weights.iter().sum();
            Taps {
                first: to_index(first),
                weights: weights.iter().map(|w| narrow(w / total)).collect(),
            }
        })
        .collect()
}

/// Resizes straight-alpha sRGB RGBA8 pixels. `src` must hold `sw * sh * 4`
/// bytes; both sizes must be non-zero.
pub(crate) fn resize_rgba(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let lut = srgb_to_linear_table();
    let (src_w, src_h, dst_w, dst_h) = (to_usize(sw), to_usize(sh), to_usize(dw), to_usize(dh));

    // Linear, premultiplied.
    let linear: Vec<[f32; 4]> = src
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = f32::from(p[3]) / 255.0;
            [
                lut[usize::from(p[0])] * a,
                lut[usize::from(p[1])] * a,
                lut[usize::from(p[2])] * a,
                a,
            ]
        })
        .collect();

    // Horizontal pass: sw x sh -> dw x sh.
    let x_taps = taps(sw, dw);
    let mut horizontal = vec![[0.0_f32; 4]; dst_w * src_h];
    for y in 0..src_h {
        let row = &linear[y * src_w..(y + 1) * src_w];
        for (x, tap) in x_taps.iter().enumerate() {
            horizontal[y * dst_w + x] = weighted(tap, |i| row[i]);
        }
    }

    // Vertical pass: dw x sh -> dw x dh.
    let y_taps = taps(sh, dh);
    let mut out = Vec::with_capacity(dst_w * dst_h * 4);
    for tap in &y_taps {
        for x in 0..dst_w {
            let [r, g, b, a] = weighted(tap, |i| horizontal[i * dst_w + x]);
            if a <= 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.extend_from_slice(&[
                    linear_to_srgb8(r / a),
                    linear_to_srgb8(g / a),
                    linear_to_srgb8(b / a),
                    unit_to_u8(a),
                ]);
            }
        }
    }
    out
}

/// The weighted sum of the samples `tap` covers.
fn weighted(tap: &Taps, sample: impl Fn(usize) -> [f32; 4]) -> [f32; 4] {
    let mut acc = [0.0_f32; 4];
    for (k, w) in tap.weights.iter().enumerate() {
        let s = sample(tap.first + k);
        for c in 0..4 {
            acc[c] += s[c] * w;
        }
    }
    acc
}

/// sRGB-encoded 8-bit value to linear light, for every byte.
fn srgb_to_linear_table() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0.0_f32; 256];
        for (i, v) in table.iter_mut().enumerate() {
            let c = f64::from(u8::try_from(i).unwrap_or(u8::MAX)) / 255.0;
            let linear = if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
            *v = narrow(linear);
        }
        table
    })
}

/// Linear light to an sRGB-encoded 8-bit value, rounded to nearest.
fn linear_to_srgb8(linear: f32) -> u8 {
    let l = f64::from(linear.clamp(0.0, 1.0));
    let c = if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    unit_to_u8(narrow(c))
}

/// `0.0..=1.0` to `0..=255`, rounded to nearest.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn unit_to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[allow(clippy::cast_possible_truncation)]
fn narrow(v: f64) -> f32 {
    v as f32
}

/// A non-negative whole `f64` below `u32::MAX` as an index.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_index(v: f64) -> usize {
    v.max(0.0) as usize
}

fn to_usize(v: u32) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_size_follows_flutter() {
        assert_eq!(target_size(200, 100, None, None), (200, 100));
        assert_eq!(target_size(200, 100, Some(50), None), (50, 25));
        assert_eq!(target_size(200, 100, None, Some(10)), (20, 10));
        assert_eq!(target_size(200, 100, Some(7), Some(9)), (7, 9));
        // Rounds to nearest and never reaches zero.
        assert_eq!(target_size(3, 2, Some(2), None), (2, 1));
        assert_eq!(target_size(1000, 1, Some(10), None), (10, 1));
    }

    #[test]
    fn taps_cover_partial_pixels() {
        let t = taps(3, 2);
        assert_eq!(t[0].first, 0);
        assert_eq!(t[0].weights, vec![2.0 / 3.0, 1.0 / 3.0]);
        assert_eq!(t[1].first, 1);
        assert_eq!(t[1].weights, vec![1.0 / 3.0, 2.0 / 3.0]);
        let exact = taps(4, 2);
        assert_eq!(exact[1].first, 2);
        assert_eq!(exact[1].weights, vec![0.5, 0.5]);
    }

    #[test]
    fn srgb_round_trips_every_byte() {
        let lut = srgb_to_linear_table();
        for i in 0..=255u8 {
            assert_eq!(linear_to_srgb8(lut[usize::from(i)]), i);
        }
    }

    #[test]
    fn transparent_pixels_do_not_bleed() {
        // An opaque red pixel next to a transparent green one.
        let src = [255, 0, 0, 255, 0, 255, 0, 0];
        let out = resize_rgba(&src, 2, 1, 1, 1);
        assert_eq!(out, vec![255, 0, 0, 128]);
    }
}
