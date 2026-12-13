//! Number conversions at the parley boundary.
//!
//! molt measures in `f64` logical pixels. parley works in `f32`.

/// Narrows a length to `f32`. Precision loss is expected and harmless at
/// text scales.
#[allow(
    clippy::cast_possible_truncation,
    reason = "parley takes f32; text lengths are far inside f32 range"
)]
pub(crate) fn to_f32(value: f64) -> f32 {
    value as f32
}

/// Widens a parley length to `f64`.
pub(crate) fn to_f64(value: f32) -> f64 {
    f64::from(value)
}

/// Narrows a max width, mapping infinity (and anything too large) to
/// `f32::MAX`, which parley treats as unbounded.
pub(crate) fn width_to_f32(value: f64) -> f32 {
    if value >= f64::from(f32::MAX) {
        f32::MAX
    } else {
        to_f32(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        assert_eq!(width_to_f32(f64::INFINITY), f32::MAX);
        assert_eq!(width_to_f32(1e300), f32::MAX);
        assert_eq!(width_to_f32(12.5), 12.5);
        assert_eq!(to_f64(2.5), 2.5);
    }
}
