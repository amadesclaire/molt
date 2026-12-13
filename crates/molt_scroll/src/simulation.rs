//! Scroll simulations, ported from Flutter's `scroll_simulation.dart`.

use molt_animation::{FrictionSimulation, ScrollSpringSimulation, Simulation, SpringDescription, Tolerance};

use crate::util::clamp_double;

/// Android's `DECELERATION_RATE`, `ln(0.78) / ln(0.9)`. It is really an
/// exponent: the clamping fling moves as `1 - (1 - t)^rate`.
pub fn clamping_deceleration_rate() -> f64 {
    0.78_f64.ln() / 0.9_f64.ln()
}

/// Android's `INFLEXION`.
pub const CLAMPING_INFLEXION: f64 = 0.35;

/// Android's `mPhysicalCoeff`: 0.84 times Earth gravity, in logical pixels per
/// second squared (160 logical pixels per inch).
pub const CLAMPING_PHYSICAL_COEFF: f64 = 9.80665 * 39.37 * 160.0 * 0.84;

/// Android's default `mFlingFriction` (`ViewConfiguration.getScrollFriction`).
pub const CLAMPING_DEFAULT_FRICTION: f64 = 0.015;

/// The Android fling: decelerates to a stop with no overshoot. Flutter's
/// `ClampingScrollSimulation`, the current version based on Android's
/// `SplineOverScroller.fling`.
///
/// Over the fling duration `T` the position is
/// `position + D * (1 - (1 - t/T)^r)` with `r` the
/// [deceleration rate](clamping_deceleration_rate), `D = v * T / r`, and
/// `T = r * 0.35 * (|v| / v_ref)^(1 / (r - 1))` where
/// `v_ref = friction * coeff / 0.35`. The total distance equals Android's
/// `getSplineFlingDistance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClampingScrollSimulation {
    position: f64,
    velocity: f64,
    friction: f64,
    duration: f64,
    distance: f64,
    tolerance: Tolerance,
}

impl ClampingScrollSimulation {
    /// A fling from `position` at `velocity` with Android's default friction.
    pub fn new(position: f64, velocity: f64) -> Self {
        Self::with_friction(position, velocity, CLAMPING_DEFAULT_FRICTION)
    }

    /// A fling with a custom friction (Android's `mFlingFriction`).
    pub fn with_friction(position: f64, velocity: f64, friction: f64) -> Self {
        let rate = clamping_deceleration_rate();
        let reference_velocity = friction * CLAMPING_PHYSICAL_COEFF / CLAMPING_INFLEXION;
        let android_duration = (velocity.abs() / reference_velocity).powf(1.0 / (rate - 1.0));
        let duration = rate * CLAMPING_INFLEXION * android_duration;
        let distance = velocity * duration / rate;
        Self {
            position,
            velocity,
            friction,
            duration,
            distance,
            tolerance: Tolerance::DEFAULT,
        }
    }

    /// Replaces the tolerance. It does not change the motion.
    pub const fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// Seconds until the fling stops.
    pub const fn duration(&self) -> f64 {
        self.duration
    }

    /// Signed distance the fling travels.
    pub const fn distance(&self) -> f64 {
        self.distance
    }

    /// Where the fling stops.
    pub fn final_position(&self) -> f64 {
        self.position + self.distance
    }

    /// The friction the fling was made with.
    pub const fn friction(&self) -> f64 {
        self.friction
    }
}

impl Simulation for ClampingScrollSimulation {
    fn x(&self, time: f64) -> f64 {
        let t = clamp_double(time / self.duration, 0.0, 1.0);
        self.position + self.distance * (1.0 - (1.0 - t).powf(clamping_deceleration_rate()))
    }

    fn dx(&self, time: f64) -> f64 {
        let t = clamp_double(time / self.duration, 0.0, 1.0);
        self.velocity * (1.0 - t).powf(clamping_deceleration_rate() - 1.0)
    }

    fn is_done(&self, time: f64) -> bool {
        time >= self.duration
    }

    fn tolerance(&self) -> Tolerance {
        self.tolerance
    }
}

/// The iOS fling: friction inside the range, a spring outside it. Flutter's
/// `BouncingScrollSimulation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BouncingScrollSimulation {
    leading_extent: f64,
    trailing_extent: f64,
    spring: SpringDescription,
    tolerance: Tolerance,
    friction: Option<FrictionSimulation>,
    friction_start: f64,
    friction_velocity: f64,
    spring_simulation: Option<ScrollSpringSimulation>,
    spring_time: f64,
}

impl BouncingScrollSimulation {
    /// Fastest velocity handed from the friction phase to the spring.
    pub const MAX_SPRING_TRANSFER_VELOCITY: f64 = 5000.0;

    /// Drag of the friction phase: `UIScrollView.decelerationRate.normal`
    /// (0.998 per millisecond, so about 0.135 per second).
    pub const FRICTION_DRAG: f64 = 0.135;

    /// A fling from `position` at `velocity` within
    /// `leading_extent..=trailing_extent`.
    ///
    /// `constant_deceleration` is 0 for `ScrollDecelerationRate::Normal` and
    /// 1400 for `Fast`. A reversed range is treated as the empty range at
    /// `leading_extent`.
    pub fn new(
        position: f64,
        velocity: f64,
        leading_extent: f64,
        trailing_extent: f64,
        spring: SpringDescription,
        constant_deceleration: f64,
        tolerance: Tolerance,
    ) -> Self {
        let trailing_extent = if trailing_extent < leading_extent {
            leading_extent
        } else {
            trailing_extent
        };
        let mut sim = Self {
            leading_extent,
            trailing_extent,
            spring,
            tolerance,
            friction: None,
            friction_start: position,
            friction_velocity: velocity,
            spring_simulation: None,
            spring_time: f64::INFINITY,
        };
        if position < leading_extent {
            sim.spring_simulation = Some(sim.spring_to(position, leading_extent, velocity));
            sim.spring_time = f64::NEG_INFINITY;
        } else if position > trailing_extent {
            sim.spring_simulation = Some(sim.spring_to(position, trailing_extent, velocity));
            sim.spring_time = f64::NEG_INFINITY;
        } else {
            let friction = FrictionSimulation::new(Self::FRICTION_DRAG, position, velocity)
                .with_constant_deceleration(constant_deceleration)
                .with_tolerance(tolerance);
            sim.friction = Some(friction);
            let final_x = friction.final_x();
            let edge = if velocity > 0.0 && final_x > trailing_extent {
                Some(trailing_extent)
            } else if velocity < 0.0 && final_x < leading_extent {
                Some(leading_extent)
            } else {
                None
            };
            if let Some(edge) = edge {
                let time = sim.friction_time_at_x(&friction, edge);
                if time.is_finite() {
                    sim.spring_time = time;
                    let transfer = friction.dx(time).min(Self::MAX_SPRING_TRANSFER_VELOCITY);
                    sim.spring_simulation = Some(sim.spring_to(edge, edge, transfer));
                }
            }
        }
        sim
    }

    fn spring_to(&self, x: f64, end: f64, dx: f64) -> ScrollSpringSimulation {
        ScrollSpringSimulation::new(self.spring, x, end, dx).with_tolerance(self.tolerance)
    }

    /// Flutter's `FrictionSimulation.timeAtX`: ten steps of Newton's method
    /// from time 0, after ruling out positions the particle never reaches.
    fn friction_time_at_x(&self, friction: &FrictionSimulation, x: f64) -> f64 {
        let start = self.friction_start;
        let v = self.friction_velocity;
        if x == start {
            return 0.0;
        }
        let final_x = friction.final_x();
        let unreachable = if v > 0.0 {
            x < start || x > final_x
        } else {
            x > start || x < final_x
        };
        if v == 0.0 || unreachable {
            return f64::INFINITY;
        }
        let mut guess = 0.0;
        for _ in 0..10 {
            guess -= (friction.x(guess) - x) / friction.dx(guess);
        }
        guess
    }

    /// When the spring phase starts: negative infinity when the fling starts
    /// out of range, infinity when it never leaves the range.
    pub const fn spring_time(&self) -> f64 {
        self.spring_time
    }

    /// The range edges.
    pub const fn extents(&self) -> (f64, f64) {
        (self.leading_extent, self.trailing_extent)
    }

    fn phase(&self, time: f64) -> (&dyn Simulation, f64) {
        match (&self.friction, &self.spring_simulation) {
            (Some(friction), Some(spring)) => {
                if time > self.spring_time {
                    (spring, self.spring_time)
                } else {
                    (friction, 0.0)
                }
            }
            (Some(friction), None) => (friction, 0.0),
            (None, Some(spring)) => (spring, 0.0),
            // Unreachable by construction: every branch of `new` sets one.
            (None, None) => (&STILL, 0.0),
        }
    }
}

/// A simulation that never moves, used only as a total fallback.
#[derive(Debug)]
struct Still;

static STILL: Still = Still;

impl Simulation for Still {
    fn x(&self, _time: f64) -> f64 {
        0.0
    }

    fn dx(&self, _time: f64) -> f64 {
        0.0
    }

    fn is_done(&self, _time: f64) -> bool {
        true
    }
}

impl Simulation for BouncingScrollSimulation {
    fn x(&self, time: f64) -> f64 {
        let (sim, offset) = self.phase(time);
        sim.x(time - offset)
    }

    fn dx(&self, time: f64) -> f64 {
        let (sim, offset) = self.phase(time);
        sim.dx(time - offset)
    }

    fn is_done(&self, time: f64) -> bool {
        let (sim, offset) = self.phase(time);
        sim.is_done(time - offset)
    }

    fn tolerance(&self) -> Tolerance {
        self.tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scroll_tolerance() -> Tolerance {
        Tolerance::new(1.0, 1e-3, 20.0)
    }

    fn default_spring() -> SpringDescription {
        SpringDescription::with_damping_ratio(0.5, 100.0, 1.1)
    }

    #[test]
    fn clamping_constants() {
        assert!((clamping_deceleration_rate() - 2.358_201_815_425_945).abs() < 1e-12);
        assert!((CLAMPING_PHYSICAL_COEFF - 51_890.201_731_2).abs() < 1e-6);
    }

    #[test]
    fn clamping_fling_matches_formula() {
        // Hand computation for v = 1000 px/s:
        // v_ref = 0.015 * 51890.2042432 / 0.35 = 2223.865788...
        // T = r * 0.35 * (1000 / v_ref)^(1 / (r - 1)) = 0.458230734...
        // D = 1000 * T / r = 194.313621...
        let r = clamping_deceleration_rate();
        let v_ref = 0.015 * CLAMPING_PHYSICAL_COEFF / 0.35;
        let duration = r * 0.35 * (1000.0 / v_ref).powf(1.0 / (r - 1.0));
        let sim = ClampingScrollSimulation::new(100.0, 1000.0);
        assert_eq!(sim.duration(), duration);
        assert!((sim.duration() - 0.458_230_734_5).abs() < 1e-8, "{}", sim.duration());
        assert!((sim.distance() - 194.313_621_3).abs() < 1e-6, "{}", sim.distance());
        // The distance equals Android's getSplineFlingDistance:
        // friction * coeff * exp(ln(v / v_ref) * r / (r - 1)).
        let android = 0.015 * CLAMPING_PHYSICAL_COEFF * ((1000.0 / v_ref).ln() * r / (r - 1.0)).exp();
        assert!((sim.distance() - android).abs() < 1e-9);
        assert_eq!(sim.x(0.0), 100.0);
        assert_eq!(sim.dx(0.0), 1000.0);
        assert_eq!(sim.x(sim.duration()), sim.final_position());
        assert_eq!(sim.x(100.0), sim.final_position());
        assert_eq!(sim.dx(sim.duration()), 0.0);
        assert!(!sim.is_done(sim.duration() - 1e-9));
        assert!(sim.is_done(sim.duration()));
        assert_eq!(sim.friction(), 0.015);
        // Negative velocity mirrors.
        let back = ClampingScrollSimulation::new(100.0, -1000.0);
        assert_eq!(back.duration(), sim.duration());
        assert_eq!(back.distance(), -sim.distance());
    }

    #[test]
    fn clamping_velocity_is_derivative() {
        let sim = ClampingScrollSimulation::new(0.0, 2500.0).with_tolerance(scroll_tolerance());
        assert_eq!(sim.tolerance(), scroll_tolerance());
        for i in 1..40 {
            let t = f64::from(i) * 0.01;
            let h = 1e-6;
            let numeric = (sim.x(t + h) - sim.x(t - h)) / (2.0 * h);
            assert!((numeric - sim.dx(t)).abs() < 1e-3, "at {t}");
        }
    }

    #[test]
    fn clamping_zero_velocity_stays_put() {
        let sim = ClampingScrollSimulation::new(42.0, 0.0);
        assert_eq!(sim.duration(), 0.0);
        assert_eq!(sim.x(0.5), 42.0);
        assert!(sim.is_done(0.0));
    }

    #[test]
    fn bouncing_in_range_is_friction() {
        let sim = BouncingScrollSimulation::new(
            100.0,
            200.0,
            0.0,
            1000.0,
            default_spring(),
            0.0,
            scroll_tolerance(),
        );
        assert_eq!(sim.spring_time(), f64::INFINITY);
        // Friction 0.135: x(t) = x0 + v (0.135^t - 1) / ln 0.135.
        let expected = 100.0 + 200.0 * (0.135_f64.powf(1.0) - 1.0) / 0.135_f64.ln();
        assert!((sim.x(1.0) - expected).abs() < 1e-9);
        assert!((sim.dx(1.0) - 27.0).abs() < 1e-9);
        assert!(!sim.is_done(1.0));
        // Done when the speed drops under 20: 200 * 0.135^t < 20 at t > 1.1497.
        assert!(sim.is_done(1.16));
        assert!(!sim.is_done(1.14));
        assert_eq!(sim.extents(), (0.0, 1000.0));
    }

    #[test]
    fn bouncing_crosses_edge_into_spring() {
        let sim = BouncingScrollSimulation::new(
            900.0,
            2000.0,
            0.0,
            1000.0,
            default_spring(),
            0.0,
            scroll_tolerance(),
        );
        let t_edge = sim.spring_time();
        // Closed form time at x: ln(lnD * dx / v + 1) / lnD.
        let ln_d = 0.135_f64.ln();
        let exact = (ln_d * 100.0 / 2000.0 + 1.0).ln() / ln_d;
        assert!((t_edge - exact).abs() < 1e-9, "{t_edge} vs {exact}");
        assert!((sim.x(t_edge) - 1000.0).abs() < 1e-6);
        // Past the edge it overshoots and comes back to exactly 1000.
        let max = (0..300)
            .map(|i| sim.x(f64::from(i) * 0.01))
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(max > 1000.0);
        let done = (0..10_000)
            .map(|i| f64::from(i) * 0.01)
            .find(|&t| t > t_edge && sim.is_done(t))
            .unwrap();
        assert_eq!(sim.x(done), 1000.0);
    }

    #[test]
    fn bouncing_starting_out_of_range_springs_back() {
        let sim = BouncingScrollSimulation::new(
            -80.0,
            0.0,
            0.0,
            1000.0,
            default_spring(),
            0.0,
            scroll_tolerance(),
        );
        assert_eq!(sim.spring_time(), f64::NEG_INFINITY);
        assert_eq!(sim.x(0.0), -80.0);
        let done = (0..10_000)
            .map(|i| f64::from(i) * 0.01)
            .find(|&t| sim.is_done(t))
            .unwrap();
        assert_eq!(sim.x(done), 0.0);
        let over = BouncingScrollSimulation::new(
            1100.0,
            0.0,
            0.0,
            1000.0,
            default_spring(),
            0.0,
            scroll_tolerance(),
        );
        assert!(over.x(0.1) < 1100.0);
        assert!(over.x(0.1) > 1000.0);
    }

    #[test]
    fn bouncing_fast_rate_uses_constant_deceleration() {
        let normal = BouncingScrollSimulation::new(
            0.0,
            1000.0,
            0.0,
            1e9,
            default_spring(),
            0.0,
            scroll_tolerance(),
        );
        let fast = BouncingScrollSimulation::new(
            0.0,
            1000.0,
            0.0,
            1e9,
            default_spring(),
            1400.0,
            scroll_tolerance(),
        );
        assert!(fast.x(100.0) < normal.x(100.0));
        // Crossing the edge with deceleration finds the edge time by Newton.
        let edge = BouncingScrollSimulation::new(
            0.0,
            1000.0,
            0.0,
            100.0,
            default_spring(),
            1400.0,
            scroll_tolerance(),
        );
        assert!((edge.x(edge.spring_time()) - 100.0).abs() < 1e-6);
    }

    #[test]
    fn bouncing_reversed_range_does_not_panic() {
        let sim = BouncingScrollSimulation::new(
            50.0,
            10.0,
            100.0,
            0.0,
            default_spring(),
            0.0,
            scroll_tolerance(),
        );
        assert_eq!(sim.extents(), (100.0, 100.0));
        assert!(sim.x(0.0).is_finite());
        assert_eq!(Still.x(1.0), 0.0);
        assert_eq!(Still.dx(1.0), 0.0);
        assert!(Still.is_done(1.0));
    }
}
