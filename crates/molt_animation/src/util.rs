//! Small numeric helpers shared by the crate.

use std::time::Duration;

/// Flutter's `clampDouble`: never panics, and maps NaN to `max`.
///
/// Unlike `f64::clamp`, this accepts `min > max` (the result is then `min`
/// for values below `min` and `max` otherwise), so bad input from a caller
/// can never panic.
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

/// Flutter's `lerpDouble` for non-null inputs: `a * (1 - t) + b * t`.
pub(crate) fn lerp_double(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// Flutter's `nearEqual`.
pub(crate) fn near_equal(a: f64, b: f64, epsilon: f64) -> bool {
    (a > b - epsilon && a < b + epsilon) || a == b
}

/// Flutter's `nearZero`.
pub(crate) fn near_zero(a: f64, epsilon: f64) -> bool {
    near_equal(a, 0.0, epsilon)
}

/// A duration in seconds at microsecond resolution, as Flutter computes
/// `duration.inMicroseconds / Duration.microsecondsPerSecond`.
pub(crate) fn duration_seconds(duration: Duration) -> f64 {
    // Microsecond counts below 2^53 (about 285 years) are exact in f64.
    #[allow(clippy::cast_precision_loss)]
    let micros = duration.as_micros() as f64;
    micros / 1_000_000.0
}

/// Dart's `Duration * double`: the microsecond count scaled and rounded.
pub(crate) fn scale_duration(duration: Duration, factor: f64) -> Duration {
    let micros = (duration_seconds(duration) * 1_000_000.0 * factor).round();
    if micros.is_nan() || micros <= 0.0 {
        return Duration::ZERO;
    }
    // The value is positive and rounded. Durations past u64 microseconds
    // saturate, which `as` does for floats.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let micros = micros as u64;
    Duration::from_micros(micros)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_double_matches_flutter() {
        assert_eq!(clamp_double(5.0, 0.0, 1.0), 1.0);
        assert_eq!(clamp_double(-5.0, 0.0, 1.0), 0.0);
        assert_eq!(clamp_double(0.5, 0.0, 1.0), 0.5);
        assert_eq!(clamp_double(f64::NAN, 0.0, 1.0), 1.0);
        // Inverted bounds do not panic.
        assert_eq!(clamp_double(0.5, 1.0, 0.0), 1.0);
    }

    #[test]
    fn near_zero_and_equal() {
        assert!(near_zero(0.0005, 0.001));
        assert!(!near_zero(0.002, 0.001));
        assert!(near_equal(f64::INFINITY, f64::INFINITY, 0.1));
    }

    #[test]
    fn durations() {
        assert_eq!(duration_seconds(Duration::from_millis(300)), 0.3);
        assert_eq!(
            scale_duration(Duration::from_millis(300), 0.5),
            Duration::from_millis(150)
        );
        assert_eq!(
            scale_duration(Duration::from_millis(300), 0.0),
            Duration::ZERO
        );
        assert_eq!(
            scale_duration(Duration::from_millis(1), f64::NAN),
            Duration::ZERO
        );
        assert_eq!(lerp_double(2.0, 4.0, 0.25), 2.5);
    }
}
