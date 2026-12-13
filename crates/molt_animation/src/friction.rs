//! Friction, ported from Flutter's `friction_simulation.dart`.

use crate::simulation::{Simulation, Tolerance};
use crate::util::clamp_double;

/// A particle slowing under drag proportional to its speed, plus an optional
/// constant deceleration. Flutter's `FrictionSimulation`.
///
/// With drag coefficient `drag` (in `0..1`; smaller stops sooner), the
/// velocity after `t` seconds is `v * drag^t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrictionSimulation {
    drag: f64,
    drag_log: f64,
    x: f64,
    v: f64,
    constant_deceleration: f64,
    final_time: f64,
    tolerance: Tolerance,
}

impl FrictionSimulation {
    /// A particle at `position` moving at `velocity`, slowed by `drag`.
    pub fn new(drag: f64, position: f64, velocity: f64) -> Self {
        let mut sim = Self {
            drag,
            drag_log: drag.ln(),
            x: position,
            v: velocity,
            constant_deceleration: 0.0,
            final_time: f64::INFINITY,
            tolerance: Tolerance::DEFAULT,
        };
        sim.final_time = sim.solve_final_time();
        sim
    }

    /// Adds a constant deceleration (in units per second squared) opposing the
    /// initial velocity.
    pub fn with_constant_deceleration(mut self, constant_deceleration: f64) -> Self {
        self.constant_deceleration = constant_deceleration * sign(self.v);
        self.final_time = self.solve_final_time();
        self
    }

    /// Replaces the tolerance. The simulation is done once its speed is below
    /// `tolerance.velocity`.
    pub const fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// A friction simulation that passes through `end_position` with speed
    /// `end_velocity`, and is done there.
    ///
    /// The velocities must have the same sign (or be zero), `start_velocity`
    /// must be at least as fast as `end_velocity`, and the motion must head
    /// toward `end_position`. Flutter's `FrictionSimulation.through`.
    pub fn through(start_position: f64, end_position: f64, start_velocity: f64, end_velocity: f64) -> Self {
        let drag = ((start_velocity - end_velocity) / (start_position - end_position)).exp();
        Self::new(drag, start_position, start_velocity).with_tolerance(Tolerance {
            velocity: end_velocity.abs(),
            ..Tolerance::DEFAULT
        })
    }

    /// Velocity ignoring the stop time, used to find the stop time.
    fn raw_dx(&self, time: f64) -> f64 {
        self.v * self.drag.powf(time) - self.constant_deceleration * time
    }

    /// Flutter runs ten steps of Newton's method from 0 to find where the
    /// velocity reaches zero. With no constant deceleration the velocity never
    /// reaches zero, and the result is simply where Newton's method ends up.
    fn solve_final_time(&self) -> f64 {
        let mut guess = 0.0;
        for _ in 0..10 {
            let df = self.v * self.drag.powf(guess) * self.drag_log - self.constant_deceleration;
            guess -= self.raw_dx(guess) / df;
        }
        guess
    }

    /// Where the particle comes to rest.
    pub fn final_x(&self) -> f64 {
        if self.constant_deceleration == 0.0 {
            return self.x - self.v / self.drag_log;
        }
        self.x(self.final_time)
    }

    /// The time at which the particle reaches `x`, or infinity if it never does.
    pub fn time_at_x(&self, x: f64) -> f64 {
        if x == self.x {
            return 0.0;
        }
        let final_x = self.final_x();
        let unreachable = if self.v > 0.0 {
            x < self.x || x > final_x
        } else {
            x > self.x || x < final_x
        };
        if self.v == 0.0 || unreachable {
            return f64::INFINITY;
        }
        (self.drag_log * (x - self.x) / self.v + 1.0).ln() / self.drag_log
    }
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

impl Simulation for FrictionSimulation {
    fn x(&self, time: f64) -> f64 {
        if time > self.final_time {
            return self.final_x();
        }
        self.x + self.v * self.drag.powf(time) / self.drag_log
            - self.v / self.drag_log
            - (self.constant_deceleration / 2.0) * time * time
    }

    fn dx(&self, time: f64) -> f64 {
        if time > self.final_time {
            return 0.0;
        }
        self.raw_dx(time)
    }

    fn is_done(&self, time: f64) -> bool {
        self.dx(time).abs() < self.tolerance.velocity
    }

    fn tolerance(&self) -> Tolerance {
        self.tolerance
    }
}

/// A friction simulation that stops at `min_x` or `max_x`.
/// Flutter's `BoundedFrictionSimulation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundedFrictionSimulation {
    inner: FrictionSimulation,
    min_x: f64,
    max_x: f64,
}

impl BoundedFrictionSimulation {
    /// A particle at `position` (which should lie in `min_x..=max_x`) moving at
    /// `velocity`, slowed by `drag`.
    pub fn new(drag: f64, position: f64, velocity: f64, min_x: f64, max_x: f64) -> Self {
        Self {
            inner: FrictionSimulation::new(drag, position, velocity),
            min_x,
            max_x,
        }
    }

    /// Replaces the tolerance.
    pub const fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.inner.tolerance = tolerance;
        self
    }
}

impl Simulation for BoundedFrictionSimulation {
    fn x(&self, time: f64) -> f64 {
        clamp_double(self.inner.x(time), self.min_x, self.max_x)
    }

    fn dx(&self, time: f64) -> f64 {
        self.inner.dx(time)
    }

    fn is_done(&self, time: f64) -> bool {
        let x = self.x(time);
        let distance = self.inner.tolerance.distance;
        self.inner.is_done(time) || (x - self.min_x).abs() < distance || (x - self.max_x).abs() < distance
    }

    fn tolerance(&self) -> Tolerance {
        self.inner.tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_conditions() {
        let f = FrictionSimulation::new(0.135, 100.0, 500.0);
        assert!((f.x(0.0) - 100.0).abs() < 1e-9);
        assert!((f.dx(0.0) - 500.0).abs() < 1e-9);
        assert!(f.dx(1.0) < f.dx(0.5));
        assert!((f.dx(1.0) - 500.0 * 0.135).abs() < 1e-9);
    }

    #[test]
    fn final_x_matches_large_t() {
        let f = FrictionSimulation::new(0.135, 100.0, 500.0);
        let fx = f.final_x();
        assert!((fx - (100.0 - 500.0 / 0.135_f64.ln())).abs() < 1e-9);
        assert!((f.x(1000.0) - fx).abs() < 1e-9);
        // Close to the end, before the stop time, the position is near the limit.
        assert!((f.x(4.0) - fx).abs() < 1.0);
        assert!(f.is_done(1000.0));
        assert!(!f.is_done(0.0));
    }

    #[test]
    fn time_at_x_round_trips() {
        for (drag, x0, v) in [(0.135, 100.0, 500.0), (0.5, 0.0, -200.0)] {
            let f = FrictionSimulation::new(drag, x0, v);
            for t in [0.0, 0.1, 0.5, 1.0, 2.0] {
                let x = f.x(t);
                assert!((f.time_at_x(x) - t).abs() < 1e-6, "drag {drag} t {t}");
            }
            assert_eq!(f.time_at_x(x0), 0.0);
            // Behind the start or past the end is never reached.
            assert_eq!(f.time_at_x(x0 - v), f64::INFINITY);
            assert_eq!(f.time_at_x(f.final_x() + v.signum()), f64::INFINITY);
        }
        let still = FrictionSimulation::new(0.5, 0.0, 0.0);
        assert_eq!(still.time_at_x(1.0), f64::INFINITY);
    }

    #[test]
    fn through_passes_end_with_end_velocity() {
        let f = FrictionSimulation::through(0.0, 100.0, 500.0, 50.0);
        let t = f.time_at_x(100.0);
        assert!(t.is_finite());
        assert!((f.dx(t) - 50.0).abs() < 1e-6);
        assert_eq!(f.tolerance().velocity, 50.0);
        assert!(!f.is_done(t - 0.01));
        assert!(f.is_done(t + 0.01));
    }

    #[test]
    fn constant_deceleration_stops_in_finite_time() {
        let f = FrictionSimulation::new(0.135, 0.0, 100.0).with_constant_deceleration(50.0);
        // The stop time is where the velocity is zero.
        let stop = f.final_time;
        assert!(stop.is_finite() && stop > 0.0);
        assert!(f.raw_dx(stop).abs() < 1e-6);
        assert_eq!(f.dx(stop + 0.1), 0.0);
        assert!((f.x(stop + 5.0) - f.final_x()).abs() < 1e-12);
        let plain = FrictionSimulation::new(0.135, 0.0, 100.0);
        assert!(f.final_x() < plain.final_x());
    }

    #[test]
    fn bounded_friction_clamps_and_finishes_at_bound() {
        let f = BoundedFrictionSimulation::new(0.135, 50.0, 500.0, 0.0, 100.0);
        assert_eq!(f.x(10.0), 100.0);
        let hit = (0..10_000)
            .map(|i| f64::from(i) * 0.001)
            .find(|&t| f.is_done(t))
            .unwrap();
        assert!((f.x(hit) - 100.0).abs() < 1e-3);
        assert!(f.x(0.0) >= 0.0);
        let tol = Tolerance::new(5.0, 1.0, 1.0);
        assert_eq!(f.with_tolerance(tol).tolerance(), tol);
    }
}
