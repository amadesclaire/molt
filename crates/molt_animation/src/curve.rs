//! Easing curves, ported from Flutter's `curves.dart`.
//!
//! A [`Curve`] maps a unit interval onto itself (or slightly beyond it, for
//! curves that overshoot). The preset curves Flutter keeps on its `Curves`
//! class live in the [`curves`](crate::curves) module.

use std::f64::consts::PI;
use std::fmt;

use molt_core::Offset;

use crate::util::clamp_double;

/// A mapping of the unit interval, used to give an animation an easing.
///
/// Implementors write [`transform_internal`](Curve::transform_internal). The
/// provided [`transform`](Curve::transform) clamps its input to `0.0..=1.0`
/// and returns exactly `0.0` at `0.0` and `1.0` at `1.0` before calling it,
/// as Flutter's `Curve.transform` does.
///
/// The trait is object safe, so curves can be stored as `Box<dyn Curve>`.
pub trait Curve: fmt::Debug {
    /// The value of the curve at `t`, for `t` strictly between `0.0` and `1.0`.
    ///
    /// Callers should use [`transform`](Curve::transform) instead.
    fn transform_internal(&self, t: f64) -> f64;

    /// The value of the curve at `t`.
    ///
    /// `t` is clamped to `0.0..=1.0` (NaN is treated as `0.0`). The endpoints
    /// map to themselves exactly.
    fn transform(&self, t: f64) -> f64 {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        if t == 0.0 || t == 1.0 {
            return t;
        }
        self.transform_internal(t)
    }

    /// This curve played backwards: `1 - f(1 - t)`.
    fn flipped(self) -> FlippedCurve<Self>
    where
        Self: Sized,
    {
        FlippedCurve::new(self)
    }
}

impl<C: Curve + ?Sized> Curve for Box<C> {
    fn transform_internal(&self, t: f64) -> f64 {
        (**self).transform_internal(t)
    }

    fn transform(&self, t: f64) -> f64 {
        (**self).transform(t)
    }
}

impl<C: Curve + ?Sized> Curve for &C {
    fn transform_internal(&self, t: f64) -> f64 {
        (**self).transform_internal(t)
    }

    fn transform(&self, t: f64) -> f64 {
        (**self).transform(t)
    }
}

/// The identity curve. Flutter's `Curves.linear`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Linear;

impl Curve for Linear {
    fn transform_internal(&self, t: f64) -> f64 {
        t
    }
}

/// A sawtooth that rises from 0 to 1 `count` times over the unit interval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SawTooth {
    /// Number of repetitions.
    pub count: u32,
}

impl SawTooth {
    /// Creates a sawtooth with `count` teeth.
    pub const fn new(count: u32) -> Self {
        Self { count }
    }
}

impl Curve for SawTooth {
    fn transform_internal(&self, t: f64) -> f64 {
        let t = t * f64::from(self.count);
        t - t.trunc()
    }
}

/// A curve that is 0 before `begin`, 1 after `end`, and `curve` stretched over
/// the range in between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval<C = Linear> {
    /// Where the curve starts to rise, in `0.0..=1.0`.
    pub begin: f64,
    /// Where the curve reaches 1, in `begin..=1.0`.
    pub end: f64,
    /// The curve applied inside the interval.
    pub curve: C,
}

impl Interval<Linear> {
    /// A linear interval from `begin` to `end`.
    pub const fn new(begin: f64, end: f64) -> Self {
        Self {
            begin,
            end,
            curve: Linear,
        }
    }
}

impl<C: Curve> Interval<C> {
    /// An interval from `begin` to `end` that applies `curve` inside it.
    pub const fn with_curve(begin: f64, end: f64, curve: C) -> Self {
        Self { begin, end, curve }
    }
}

impl<C: Curve> Curve for Interval<C> {
    fn transform_internal(&self, t: f64) -> f64 {
        let t = clamp_double((t - self.begin) / (self.end - self.begin), 0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        self.curve.transform(t)
    }
}

/// A step: 0 before `threshold`, 1 from `threshold` on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threshold {
    /// Where the step happens, in `0.0..=1.0`.
    pub threshold: f64,
}

impl Threshold {
    /// Creates a step at `threshold`.
    pub const fn new(threshold: f64) -> Self {
        Self { threshold }
    }
}

impl Curve for Threshold {
    fn transform_internal(&self, t: f64) -> f64 {
        if t < self.threshold { 0.0 } else { 1.0 }
    }
}

/// A cubic Bezier from `(0, 0)` to `(1, 1)` with control points `(a, b)` and
/// `(c, d)`, as in CSS `cubic-bezier`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    /// x of the first control point.
    pub a: f64,
    /// y of the first control point.
    pub b: f64,
    /// x of the second control point.
    pub c: f64,
    /// y of the second control point.
    pub d: f64,
}

impl Cubic {
    /// How close the solver gets to the requested x before it stops. Flutter's `_cubicErrorBound`.
    pub const ERROR_BOUND: f64 = 0.001;

    /// Creates a cubic from its two control points.
    pub const fn new(a: f64, b: f64, c: f64, d: f64) -> Self {
        Self { a, b, c, d }
    }

    fn evaluate_cubic(a: f64, b: f64, m: f64) -> f64 {
        3.0 * a * (1.0 - m) * (1.0 - m) * m + 3.0 * b * (1.0 - m) * m * m + m * m * m
    }
}

impl Curve for Cubic {
    fn transform_internal(&self, t: f64) -> f64 {
        // Bisection on the x polynomial, exactly as Flutter does it. Flutter loops
        // forever; 200 halvings is far past f64 resolution, so the cap only guards
        // against pathological control points and never changes a normal result.
        let mut start = 0.0;
        let mut end = 1.0;
        let mut midpoint = 0.5;
        for _ in 0..200 {
            midpoint = (start + end) / 2.0;
            let estimate = Self::evaluate_cubic(self.a, self.c, midpoint);
            if (t - estimate).abs() < Self::ERROR_BOUND {
                break;
            }
            if estimate < t {
                start = midpoint;
            } else {
                end = midpoint;
            }
        }
        Self::evaluate_cubic(self.b, self.d, midpoint)
    }
}

/// Two cubic Beziers joined at `midpoint`: one from `(0, 0)` to `midpoint` with
/// control points `a1`, `b1`, and one from `midpoint` to `(1, 1)` with control
/// points `a2`, `b2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreePointCubic {
    /// First control point of the first curve.
    pub a1: Offset,
    /// Second control point of the first curve.
    pub b1: Offset,
    /// Where the two curves meet.
    pub midpoint: Offset,
    /// First control point of the second curve.
    pub a2: Offset,
    /// Second control point of the second curve.
    pub b2: Offset,
}

impl ThreePointCubic {
    /// Creates the curve from its five points.
    pub const fn new(a1: Offset, b1: Offset, midpoint: Offset, a2: Offset, b2: Offset) -> Self {
        Self {
            a1,
            b1,
            midpoint,
            a2,
            b2,
        }
    }
}

impl Curve for ThreePointCubic {
    fn transform_internal(&self, t: f64) -> f64 {
        let first_curve = t < self.midpoint.dx;
        let scale_x = if first_curve {
            self.midpoint.dx
        } else {
            1.0 - self.midpoint.dx
        };
        let scale_y = if first_curve {
            self.midpoint.dy
        } else {
            1.0 - self.midpoint.dy
        };
        let scaled_t = (t - if first_curve { 0.0 } else { self.midpoint.dx }) / scale_x;
        if first_curve {
            Cubic::new(
                self.a1.dx / scale_x,
                self.a1.dy / scale_y,
                self.b1.dx / scale_x,
                self.b1.dy / scale_y,
            )
            .transform(scaled_t)
                * scale_y
        } else {
            Cubic::new(
                (self.a2.dx - self.midpoint.dx) / scale_x,
                (self.a2.dy - self.midpoint.dy) / scale_y,
                (self.b2.dx - self.midpoint.dx) / scale_x,
                (self.b2.dy - self.midpoint.dy) / scale_y,
            )
            .transform(scaled_t)
                * scale_y
                + self.midpoint.dy
        }
    }
}

/// Another curve played backwards: `1 - curve(1 - t)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlippedCurve<C> {
    /// The curve being flipped.
    pub curve: C,
}

impl<C: Curve> FlippedCurve<C> {
    /// Flips `curve`.
    pub const fn new(curve: C) -> Self {
        Self { curve }
    }
}

impl<C: Curve> Curve for FlippedCurve<C> {
    fn transform_internal(&self, t: f64) -> f64 {
        1.0 - self.curve.transform(1.0 - t)
    }
}

/// Starts fast and slows to a stop: `1 - (1 - t)^2`. Flutter's `Curves.decelerate`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DecelerateCurve;

impl Curve for DecelerateCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        let t = 1.0 - t;
        1.0 - t * t
    }
}

fn bounce(t: f64) -> f64 {
    if t < 1.0 / 2.75 {
        7.5625 * t * t
    } else if t < 2.0 / 2.75 {
        let t = t - 1.5 / 2.75;
        7.5625 * t * t + 0.75
    } else if t < 2.5 / 2.75 {
        let t = t - 2.25 / 2.75;
        7.5625 * t * t + 0.9375
    } else {
        let t = t - 2.625 / 2.75;
        7.5625 * t * t + 0.984_375
    }
}

/// Bounces in, growing in magnitude. Flutter's `Curves.bounceIn`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BounceInCurve;

impl Curve for BounceInCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        1.0 - bounce(1.0 - t)
    }
}

/// Bounces out, shrinking in magnitude. Flutter's `Curves.bounceOut`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BounceOutCurve;

impl Curve for BounceOutCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        bounce(t)
    }
}

/// Bounces in for the first half and out for the second. Flutter's `Curves.bounceInOut`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BounceInOutCurve;

impl Curve for BounceInOutCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        if t < 0.5 {
            (1.0 - bounce(1.0 - t * 2.0)) * 0.5
        } else {
            bounce(t * 2.0 - 1.0) * 0.5 + 0.5
        }
    }
}

/// An oscillation that grows in magnitude while overshooting its bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticInCurve {
    /// Length of one oscillation, as a fraction of the unit interval.
    pub period: f64,
}

impl ElasticInCurve {
    /// Creates the curve with the given period. Flutter's default is `0.4`.
    pub const fn new(period: f64) -> Self {
        Self { period }
    }
}

impl Default for ElasticInCurve {
    fn default() -> Self {
        Self::new(0.4)
    }
}

impl Curve for ElasticInCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        let s = self.period / 4.0;
        let t = t - 1.0;
        -(2.0_f64.powf(10.0 * t)) * ((t - s) * (PI * 2.0) / self.period).sin()
    }
}

/// An oscillation that shrinks in magnitude while overshooting its bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticOutCurve {
    /// Length of one oscillation, as a fraction of the unit interval.
    pub period: f64,
}

impl ElasticOutCurve {
    /// Creates the curve with the given period. Flutter's default is `0.4`.
    pub const fn new(period: f64) -> Self {
        Self { period }
    }
}

impl Default for ElasticOutCurve {
    fn default() -> Self {
        Self::new(0.4)
    }
}

impl Curve for ElasticOutCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        let s = self.period / 4.0;
        2.0_f64.powf(-10.0 * t) * ((t - s) * (PI * 2.0) / self.period).sin() + 1.0
    }
}

/// An oscillation that grows and then shrinks in magnitude while overshooting its bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticInOutCurve {
    /// Length of one oscillation, as a fraction of the unit interval.
    pub period: f64,
}

impl ElasticInOutCurve {
    /// Creates the curve with the given period. Flutter's default is `0.4`.
    pub const fn new(period: f64) -> Self {
        Self { period }
    }
}

impl Default for ElasticInOutCurve {
    fn default() -> Self {
        Self::new(0.4)
    }
}

impl Curve for ElasticInOutCurve {
    fn transform_internal(&self, t: f64) -> f64 {
        let s = self.period / 4.0;
        let t = 2.0 * t - 1.0;
        let wave = ((t - s) * (PI * 2.0) / self.period).sin();
        if t < 0.0 {
            -0.5 * 2.0_f64.powf(10.0 * t) * wave
        } else {
            2.0_f64.powf(-10.0 * t) * wave * 0.5 + 1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    fn sample(curve: &dyn Curve, n: u32) -> Vec<f64> {
        (0..=n)
            .map(|i| curve.transform(f64::from(i) / f64::from(n)))
            .collect()
    }

    fn is_monotonic(values: &[f64]) -> bool {
        is_monotonic_within(values, 0.0)
    }

    /// Monotonic up to `eps`. Cubic curves need slack because the solver stops
    /// anywhere within 0.001 of the requested x.
    fn is_monotonic_within(values: &[f64], eps: f64) -> bool {
        values.windows(2).all(|w| w[1] >= w[0] - eps)
    }

    /// Exact cubic Bezier value at x, by solving x(m) = x with fine bisection.
    fn exact_cubic(c: Cubic, x: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..100 {
            let mid = (lo + hi) / 2.0;
            if Cubic::evaluate_cubic(c.a, c.c, mid) < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Cubic::evaluate_cubic(c.b, c.d, (lo + hi) / 2.0)
    }

    #[test]
    fn linear_is_identity_and_clamps() {
        assert_eq!(Linear.transform(0.25), 0.25);
        assert_eq!(Linear.transform(-1.0), 0.0);
        assert_eq!(Linear.transform(2.0), 1.0);
        assert_eq!(Linear.transform(f64::NAN), 0.0);
    }

    #[test]
    fn sawtooth_repeats() {
        let s = SawTooth::new(3);
        assert!(close(s.transform(1.0 / 6.0), 0.5, 1e-12));
        assert!(close(s.transform(0.5), 0.5, 1e-12));
        assert!(close(s.transform(0.9), 0.7, 1e-9));
        assert_eq!(s.transform(0.0), 0.0);
        assert_eq!(s.transform(1.0), 1.0);
    }

    #[test]
    fn interval_before_inside_after() {
        let i = Interval::new(0.25, 0.75);
        assert_eq!(i.transform(0.1), 0.0);
        assert_eq!(i.transform(0.25), 0.0);
        assert!(close(i.transform(0.5), 0.5, 1e-12));
        assert_eq!(i.transform(0.75), 1.0);
        assert_eq!(i.transform(0.9), 1.0);
        assert_eq!(i.transform(1.0), 1.0);
    }

    #[test]
    fn interval_applies_inner_curve() {
        let i = Interval::with_curve(0.5, 1.0, Cubic::new(0.42, 0.0, 0.58, 1.0));
        assert_eq!(i.transform(0.4), 0.0);
        assert!(close(i.transform(0.75), 0.5, 1e-3));
    }

    #[test]
    fn interval_with_equal_ends_is_a_step() {
        let i = Interval::new(0.5, 0.5);
        assert_eq!(i.transform(0.4), 0.0);
        assert_eq!(i.transform(0.6), 1.0);
    }

    #[test]
    fn threshold_steps() {
        let t = Threshold::new(0.5);
        assert_eq!(t.transform(0.0), 0.0);
        assert_eq!(t.transform(0.49), 0.0);
        assert_eq!(t.transform(0.5), 1.0);
        assert_eq!(t.transform(1.0), 1.0);
        // The endpoint rule wins over the threshold, as in Flutter.
        assert_eq!(Threshold::new(0.0).transform(0.0), 0.0);
    }

    #[test]
    fn cubic_solver_accuracy_sweep() {
        let curves = [
            Cubic::new(0.25, 0.1, 0.25, 1.0),
            Cubic::new(0.42, 0.0, 0.58, 1.0),
            Cubic::new(0.68, -0.55, 0.265, 1.55),
            Cubic::new(0.18, 1.0, 0.04, 1.0),
            Cubic::new(1.0, 0.0, 0.0, 1.0),
        ];
        for c in curves {
            for i in 1..200 {
                let x = f64::from(i) / 200.0;
                let got = c.transform(x);
                let want = exact_cubic(c, x);
                // An x error below 0.001 can move y by the local slope times that,
                // and the steepest preset here has a slope near 6 in places.
                assert!(close(got, want, 1e-2), "{c:?} at {x}: {got} vs {want}");
            }
        }
    }

    #[test]
    fn cubic_ease_mid_value() {
        let ease = Cubic::new(0.25, 0.1, 0.25, 1.0);
        assert!(close(ease.transform(0.5), 0.8024, 1e-3));
    }

    #[test]
    fn three_point_cubic_passes_midpoint_and_ends() {
        let c = ThreePointCubic::new(
            Offset::new(0.05, 0.0),
            Offset::new(0.133_333, 0.06),
            Offset::new(0.166_666, 0.4),
            Offset::new(0.208_333, 0.82),
            Offset::new(0.25, 1.0),
        );
        assert_eq!(c.transform(0.0), 0.0);
        assert_eq!(c.transform(1.0), 1.0);
        // At the midpoint x, the second half starts at its own t = 0.
        assert!(close(c.transform(0.166_666), 0.4, 1e-9));
        assert!(is_monotonic_within(&sample(&c, 500), 1e-2));
    }

    #[test]
    fn flipped_symmetry() {
        let ease_in = Cubic::new(0.42, 0.0, 1.0, 1.0);
        let flipped = ease_in.flipped();
        for i in 0..=20 {
            let t = f64::from(i) / 20.0;
            assert!(close(
                flipped.transform(t),
                1.0 - ease_in.transform(1.0 - t),
                1e-12
            ));
        }
        assert_eq!(flipped.transform(0.0), 0.0);
        assert_eq!(flipped.transform(1.0), 1.0);
        let twice = ease_in.flipped().flipped();
        assert!(close(twice.transform(0.3), ease_in.transform(0.3), 1e-12));
    }

    #[test]
    fn decelerate_values() {
        assert!(close(DecelerateCurve.transform(0.5), 0.75, 1e-12));
        assert!(is_monotonic(&sample(&DecelerateCurve, 100)));
    }

    #[test]
    fn bounce_out_breakpoints() {
        let b = BounceOutCurve;
        assert!(close(b.transform(1.0 / 2.75), 1.0, 1e-12));
        assert!(close(b.transform(2.0 / 2.75), 1.0, 1e-12));
        assert!(close(b.transform(1.5 / 2.75), 0.75, 1e-12));
        assert!(close(b.transform(2.25 / 2.75), 0.9375, 1e-12));
        assert!(close(b.transform(2.5 / 2.75), 1.0, 1e-12));
        assert!(close(b.transform(2.625 / 2.75), 0.984_375, 1e-12));
        assert!(close(b.transform(0.2), 7.5625 * 0.04, 1e-12));
    }

    #[test]
    fn bounce_in_and_in_out() {
        assert!(close(
            BounceInCurve.transform(0.3),
            1.0 - BounceOutCurve.transform(0.7),
            1e-12
        ));
        assert!(close(BounceInOutCurve.transform(0.5), 0.5, 1e-12));
        assert!(close(
            BounceInOutCurve.transform(0.25),
            (1.0 - bounce(0.5)) * 0.5,
            1e-12
        ));
        assert!(close(
            BounceInOutCurve.transform(0.75),
            bounce(0.5) * 0.5 + 0.5,
            1e-12
        ));
        for c in [
            &BounceInCurve as &dyn Curve,
            &BounceOutCurve,
            &BounceInOutCurve,
        ] {
            assert_eq!(c.transform(0.0), 0.0);
            assert_eq!(c.transform(1.0), 1.0);
            assert!(sample(c, 400).iter().all(|v| (0.0..=1.0).contains(v)));
        }
    }

    #[test]
    fn elastic_values() {
        let out = ElasticOutCurve::default();
        let inn = ElasticInCurve::default();
        let io = ElasticInOutCurve::default();
        for c in [&out as &dyn Curve, &inn, &io] {
            assert_eq!(c.transform(0.0), 0.0);
            assert_eq!(c.transform(1.0), 1.0);
        }
        // Hand-computed from Flutter's formula: 2^-5 * sin((0.5 - 0.1) * 2pi / 0.4) + 1
        let want = 2.0_f64.powf(-5.0) * ((0.4) * 2.0 * PI / 0.4).sin() + 1.0;
        assert!(close(out.transform(0.5), want, 1e-12));
        assert!(close(out.transform(0.5), 1.0, 1e-12));
        // At t = 0.1, the out curve peaks above 1: sin(0) = 0, so it is exactly 1 there,
        // and it overshoots at 0.2: 2^-2 * sin(0.1 * 2pi / 0.4) + 1 = 1.25.
        assert!(close(out.transform(0.2), 1.25, 1e-12));
        // The in curve mirrors the out curve.
        assert!(close(inn.transform(0.8), 1.0 - out.transform(0.2), 1e-12));
        // sin(-pi/2) * 0.5 + 1 at the midpoint.
        assert!(close(io.transform(0.5), 0.5, 1e-12));
        assert!(close(
            io.transform(0.25),
            0.5 * inn.transform(0.5),
            1e-12
        ));
    }

    #[test]
    fn boxed_and_borrowed_curves() {
        let boxed: Box<dyn Curve> = Box::new(Interval::new(0.5, 1.0));
        assert_eq!(boxed.transform(0.25), 0.0);
        assert!(close(boxed.transform(0.75), 0.5, 1e-12));
        let r = &DecelerateCurve;
        assert!(close(r.transform(0.5), 0.75, 1e-12));
    }
}
