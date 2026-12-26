//! Small numeric helpers shared by the crate.

use std::time::Duration;

/// Flutter's `precisionErrorTolerance`: differences below this are rounding.
pub const PRECISION_ERROR_TOLERANCE: f64 = 1e-10;

/// Flutter's `clampDouble`: never panics, and maps NaN to `max`.
///
/// Unlike `f64::clamp`, this accepts `min > max`.
pub(crate) fn clamp_double(x: f64, min: f64, max: f64) -> f64 {
    if x < min {
        return min;
    }
    if x > max {
        return max;
    }
    if x.is_nan() {
        return max;
    }
    x
}

/// Flutter's `nearEqual`.
pub(crate) fn near_equal(a: f64, b: f64, epsilon: f64) -> bool {
    (a > b - epsilon && a < b + epsilon) || a == b
}

/// Dart's `double.sign`: -1, 1, or the value itself for zeros and NaN.
pub(crate) fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// A duration in seconds at microsecond resolution, as Flutter computes
/// `duration.inMicroseconds / Duration.microsecondsPerSecond`.
pub(crate) fn seconds(duration: Duration) -> f64 {
    // Microsecond counts below 2^53 (about 285 years) are exact in f64.
    #[allow(clippy::cast_precision_loss)]
    let micros = duration.as_micros() as f64;
    micros / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(clamp_double(f64::NAN, 0.0, 1.0), 1.0);
        assert_eq!(clamp_double(0.5, 1.0, 0.0), 1.0);
        assert_eq!(clamp_double(-1.0, 0.0, 1.0), 0.0);
        assert!(near_equal(1.0, 1.0005, 0.001));
        assert!(!near_equal(1.0, 1.002, 0.001));
        assert!(near_equal(f64::INFINITY, f64::INFINITY, 0.1));
        assert_eq!(sign(-3.0), -1.0);
        assert_eq!(sign(2.0), 1.0);
        assert_eq!(sign(0.0), 0.0);
        assert!(sign(f64::NAN).is_nan());
        assert_eq!(seconds(Duration::from_millis(1960)), 1.96);
    }
}
