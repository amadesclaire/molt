//! Pointer velocity estimation, ported from Flutter's
//! `gestures/velocity_tracker.dart`.
//!
//! Flutter's tracker measures "time since the last sample" with a wall-clock
//! stopwatch. molt never reads a clock, so the query takes the current time:
//! [`VelocityTracker::velocity_estimate_at`]. Recognizers pass the time stamp
//! of the event they are handling.

use std::ops::{Add, Neg, Sub};
use std::time::Duration;

use molt_core::Offset;

use crate::events::PointerDeviceKind;
use crate::lsq_solver::LeastSquaresSolver;

/// A velocity in two dimensions. Flutter's `Velocity`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity {
    /// Logical pixels per second along each axis.
    pub pixels_per_second: Offset,
}

impl Velocity {
    /// No movement.
    pub const ZERO: Self = Self::new(Offset::ZERO);

    /// Creates a velocity.
    pub const fn new(pixels_per_second: Offset) -> Self {
        Self { pixels_per_second }
    }

    /// The velocity with its magnitude clamped to `min_value..=max_value`,
    /// keeping its direction. Flutter's `Velocity.clampMagnitude`.
    ///
    /// Flutter divides by the magnitude, so a zero velocity with a positive
    /// minimum becomes NaN there. molt returns the zero velocity unchanged.
    pub fn clamp_magnitude(self, min_value: f64, max_value: f64) -> Self {
        let value_squared = self.pixels_per_second.distance_squared();
        let distance = self.pixels_per_second.distance();
        if distance == 0.0 {
            return self;
        }
        if value_squared > max_value * max_value {
            Self::new(self.pixels_per_second / distance * max_value)
        } else if value_squared < min_value * min_value {
            Self::new(self.pixels_per_second / distance * min_value)
        } else {
            self
        }
    }
}

impl Add for Velocity {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.pixels_per_second + rhs.pixels_per_second)
    }
}

impl Sub for Velocity {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.pixels_per_second - rhs.pixels_per_second)
    }
}

impl Neg for Velocity {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.pixels_per_second)
    }
}

/// A velocity with the data it was computed from. Flutter's `VelocityEstimate`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VelocityEstimate {
    /// The estimated velocity.
    pub pixels_per_second: Offset,
    /// How well the motion fits the estimate, 0 to 1.
    pub confidence: f64,
    /// Time between the oldest and the newest sample used.
    pub duration: Duration,
    /// Displacement between the oldest and the newest sample used.
    pub offset: Offset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PointAtTime {
    point: Offset,
    time: Duration,
}

/// Samples kept. Flutter's `_historySize`.
const HISTORY_SIZE: usize = 20;
/// Samples older than this (relative to the newest) are ignored.
/// Flutter's `_horizonMilliseconds`.
const HORIZON_MILLISECONDS: f64 = 100.0;
/// A gap longer than this between samples, or since the last sample, means
/// the pointer stopped. Flutter's `_assumePointerMoveStoppedMilliseconds`.
const ASSUME_POINTER_MOVE_STOPPED_MILLISECONDS: f64 = 40.0;
/// Fewer samples than this give a zero velocity. Flutter's `_minSampleSize`.
const MIN_SAMPLE_SIZE: usize = 3;

/// Milliseconds from `earlier` to `later`, negative when `later` is earlier.
fn millis_between(later: Duration, earlier: Duration) -> f64 {
    // Microsecond counts below 2^53 (about 285 years) are exact in f64.
    #[allow(clippy::cast_precision_loss)]
    let (l, e) = (later.as_micros() as f64, earlier.as_micros() as f64);
    (l - e) / 1000.0
}

/// Computes a pointer's velocity from its recent positions. Flutter's
/// `VelocityTracker`: a quadratic least-squares fit over the samples of the
/// last 100 ms that form continuous motion.
#[derive(Clone, Debug)]
pub struct VelocityTracker {
    /// The device kind the samples come from.
    pub kind: PointerDeviceKind,
    samples: [Option<PointAtTime>; HISTORY_SIZE],
    index: usize,
}

impl VelocityTracker {
    /// An empty tracker. Flutter's `VelocityTracker.withKind`.
    pub fn new(kind: PointerDeviceKind) -> Self {
        Self {
            kind,
            samples: [None; HISTORY_SIZE],
            index: 0,
        }
    }

    /// Adds a position at the given time.
    pub fn add_position(&mut self, time: Duration, position: Offset) {
        self.index += 1;
        if self.index == HISTORY_SIZE {
            self.index = 0;
        }
        self.samples[self.index] = Some(PointAtTime {
            point: position,
            time,
        });
    }

    /// The time of the newest sample.
    pub fn last_sample_time(&self) -> Option<Duration> {
        self.samples[self.index].map(|s| s.time)
    }

    /// The estimate as Flutter would compute it at time `now`: when more
    /// than 40 ms passed since the newest sample, the pointer is assumed to
    /// have stopped and the estimate is zero.
    ///
    /// Returns `None` when there are no samples.
    pub fn velocity_estimate_at(&self, now: Duration) -> Option<VelocityEstimate> {
        let newest = self.samples[self.index]?;
        if millis_between(now, newest.time) > ASSUME_POINTER_MOVE_STOPPED_MILLISECONDS {
            return Some(VelocityEstimate {
                pixels_per_second: Offset::ZERO,
                confidence: 1.0,
                duration: Duration::ZERO,
                offset: Offset::ZERO,
            });
        }
        self.velocity_estimate()
    }

    /// The estimate from the samples alone, as if queried right after the
    /// newest sample. Flutter's `getVelocityEstimate` without the stopwatch
    /// check; see [`velocity_estimate_at`](Self::velocity_estimate_at).
    ///
    /// Returns `None` when there are no samples.
    pub fn velocity_estimate(&self) -> Option<VelocityEstimate> {
        let mut x = Vec::with_capacity(HISTORY_SIZE);
        let mut y = Vec::with_capacity(HISTORY_SIZE);
        let mut w = Vec::with_capacity(HISTORY_SIZE);
        let mut time = Vec::with_capacity(HISTORY_SIZE);
        let mut sample_count = 0;
        let mut index = self.index;

        let newest = self.samples[index]?;
        let mut previous = newest;
        let mut oldest = newest;

        // Starting with the newest sample, iterate backwards while the
        // samples represent continuous motion.
        while let Some(sample) = self.samples[index] {
            let age = millis_between(newest.time, sample.time);
            let delta = millis_between(sample.time, previous.time).abs();
            previous = sample;
            if age > HORIZON_MILLISECONDS || delta > ASSUME_POINTER_MOVE_STOPPED_MILLISECONDS {
                break;
            }
            oldest = sample;
            x.push(sample.point.dx);
            y.push(sample.point.dy);
            w.push(1.0);
            time.push(-age);
            index = if index == 0 { HISTORY_SIZE } else { index } - 1;
            sample_count += 1;
            if sample_count >= HISTORY_SIZE {
                break;
            }
        }

        let duration = newest.time.saturating_sub(oldest.time);
        let offset = newest.point - oldest.point;
        if sample_count >= MIN_SAMPLE_SIZE
            && let Some(x_fit) = LeastSquaresSolver::new(&time, &x, &w).solve(2)
            && let Some(y_fit) = LeastSquaresSolver::new(&time, &y, &w).solve(2)
        {
            // Convert from pixels per millisecond to pixels per second.
            return Some(VelocityEstimate {
                pixels_per_second: Offset::new(
                    x_fit.coefficients[1] * 1000.0,
                    y_fit.coefficients[1] * 1000.0,
                ),
                confidence: x_fit.confidence * y_fit.confidence,
                duration,
                offset,
            });
        }

        // No fit, but at least one valid position.
        Some(VelocityEstimate {
            pixels_per_second: Offset::ZERO,
            confidence: 1.0,
            duration,
            offset,
        })
    }

    /// The velocity at time `now`, zero when it cannot be estimated.
    /// Flutter's `getVelocity`.
    pub fn velocity_at(&self, now: Duration) -> Velocity {
        match self.velocity_estimate_at(now) {
            Some(estimate) if estimate.pixels_per_second != Offset::ZERO => {
                Velocity::new(estimate.pixels_per_second)
            }
            _ => Velocity::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn constant_velocity_is_exact() {
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        for i in 0..10_u32 {
            let s = f64::from(i);
            // 1000 px/s down, -500 px/s left: 10 and -5 px every 10 ms.
            t.add_position(ms(u64::from(i) * 10), Offset::new(100.0 - 5.0 * s, 10.0 * s));
        }
        let e = t.velocity_estimate_at(ms(90)).unwrap();
        assert!(close(e.pixels_per_second.dx, -500.0, 1e-6), "{e:?}");
        assert!(close(e.pixels_per_second.dy, 1000.0, 1e-6), "{e:?}");
        assert!(close(e.confidence, 1.0, 1e-9));
        // Only the samples within the 100 ms horizon count: 0..=90 all do.
        assert_eq!(e.duration, ms(90));
        assert!(close(e.offset.dy, 90.0, 1e-9));
        assert_eq!(t.velocity_at(ms(90)).pixels_per_second, e.pixels_per_second);
    }

    #[test]
    fn constant_acceleration_reports_the_newest_velocity() {
        // y = 0.5 a t^2 with a = 2 px/ms^2: velocity at t is a * t px/ms.
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        for i in 0..=8_u32 {
            let tm = f64::from(i) * 10.0;
            t.add_position(ms(u64::from(i) * 10), Offset::new(0.0, 0.5 * 0.002 * tm * tm));
        }
        // a = 0.002 px/ms^2, at t = 80 ms: 0.16 px/ms = 160 px/s.
        let e = t.velocity_estimate().unwrap();
        assert!(close(e.pixels_per_second.dy, 160.0, 1e-6), "{e:?}");
        assert!(close(e.pixels_per_second.dx, 0.0, 1e-9));
    }

    #[test]
    fn horizon_limits_samples_to_100ms() {
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        // Slow movement long ago, then fast movement for the last 100 ms.
        for i in 0..=10_u64 {
            t.add_position(ms(i * 20), Offset::new(0.0, 0.0));
        }
        for i in 1..=5_u64 {
            let tm = 200 + i * 20;
            t.add_position(
                ms(tm),
                Offset::new(0.0, 40.0 * f64::from(u32::try_from(i).unwrap())),
            );
        }
        // Samples at 200..=300 are within the horizon; 200 is still flat.
        let e = t.velocity_estimate().unwrap();
        assert_eq!(e.duration, ms(100));
        assert!(e.pixels_per_second.dy > 1500.0, "{e:?}");
    }

    #[test]
    fn gap_between_samples_breaks_the_motion() {
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        t.add_position(ms(0), Offset::new(0.0, 0.0));
        t.add_position(ms(10), Offset::new(0.0, 100.0));
        // 41 ms gap: earlier samples are ignored, leaving two samples.
        t.add_position(ms(51), Offset::new(0.0, 110.0));
        t.add_position(ms(61), Offset::new(0.0, 120.0));
        let e = t.velocity_estimate().unwrap();
        assert_eq!(e.pixels_per_second, Offset::ZERO);
        assert_eq!(e.duration, ms(10));
        assert_eq!(e.offset, Offset::new(0.0, 10.0));
        // Exactly 40 ms is still continuous.
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        t.add_position(ms(0), Offset::new(0.0, 0.0));
        t.add_position(ms(40), Offset::new(0.0, 40.0));
        t.add_position(ms(80), Offset::new(0.0, 80.0));
        let e = t.velocity_estimate().unwrap();
        assert!(close(e.pixels_per_second.dy, 1000.0, 1e-6), "{e:?}");
    }

    #[test]
    fn stopped_pointer_reports_zero() {
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        for i in 0..5_u32 {
            t.add_position(ms(u64::from(i) * 10), Offset::new(0.0, 10.0 * f64::from(i)));
        }
        assert!(t.velocity_estimate_at(ms(80)).unwrap().pixels_per_second.dy > 0.0);
        let stopped = t.velocity_estimate_at(ms(81)).unwrap();
        assert_eq!(stopped.pixels_per_second, Offset::ZERO);
        assert_eq!(stopped.duration, Duration::ZERO);
        assert_eq!(t.velocity_at(ms(81)), Velocity::ZERO);
    }

    #[test]
    fn too_few_samples() {
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        assert!(t.velocity_estimate().is_none());
        assert!(t.velocity_estimate_at(ms(0)).is_none());
        assert_eq!(t.velocity_at(ms(0)), Velocity::ZERO);
        t.add_position(ms(0), Offset::new(0.0, 0.0));
        t.add_position(ms(10), Offset::new(0.0, 10.0));
        let e = t.velocity_estimate().unwrap();
        assert_eq!(e.pixels_per_second, Offset::ZERO);
        assert_eq!(e.confidence, 1.0);
        assert_eq!(e.offset, Offset::new(0.0, 10.0));
        assert_eq!(t.last_sample_time(), Some(ms(10)));
    }

    #[test]
    fn history_wraps_around() {
        let mut t = VelocityTracker::new(PointerDeviceKind::Touch);
        // 50 samples 1 ms apart: only the newest 20 are kept.
        for i in 0..50_u32 {
            t.add_position(ms(u64::from(i)), Offset::new(f64::from(i) * 2.0, 0.0));
        }
        let e = t.velocity_estimate().unwrap();
        assert_eq!(e.duration, ms(19));
        assert!(close(e.pixels_per_second.dx, 2000.0, 1e-6), "{e:?}");
    }

    #[test]
    fn clamp_magnitude() {
        let v = Velocity::new(Offset::new(3000.0, 4000.0));
        assert_eq!(
            v.clamp_magnitude(0.0, 1000.0).pixels_per_second,
            Offset::new(600.0, 800.0)
        );
        let slow = Velocity::new(Offset::new(3.0, 4.0));
        assert_eq!(
            slow.clamp_magnitude(50.0, 100.0).pixels_per_second,
            Offset::new(30.0, 40.0)
        );
        assert_eq!(v.clamp_magnitude(0.0, 10_000.0), v);
        assert_eq!(Velocity::ZERO.clamp_magnitude(50.0, 100.0), Velocity::ZERO);
        assert_eq!((v - v), Velocity::ZERO);
        assert_eq!((v + -v), Velocity::ZERO);
    }
}
