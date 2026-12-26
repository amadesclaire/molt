//! Constant acceleration.

use crate::simulation::{Simulation, Tolerance};

/// Motion under constant acceleration. Flutter's `GravitySimulation`.
///
/// Done once the absolute position reaches `end_distance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GravitySimulation {
    acceleration: f64,
    distance: f64,
    end_distance: f64,
    velocity: f64,
    tolerance: Tolerance,
}

impl GravitySimulation {
    /// Starts at `distance` with `velocity`, accelerating by `acceleration`
    /// units per second squared, and finishes when `|x| >= end_distance`.
    pub const fn new(acceleration: f64, distance: f64, end_distance: f64, velocity: f64) -> Self {
        Self {
            acceleration,
            distance,
            end_distance,
            velocity,
            tolerance: Tolerance::DEFAULT,
        }
    }

    /// Replaces the tolerance.
    pub const fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.tolerance = tolerance;
        self
    }
}

impl Simulation for GravitySimulation {
    fn x(&self, time: f64) -> f64 {
        self.distance + self.velocity * time + 0.5 * self.acceleration * time * time
    }

    fn dx(&self, time: f64) -> f64 {
        self.velocity + time * self.acceleration
    }

    fn is_done(&self, time: f64) -> bool {
        self.x(time).abs() >= self.end_distance
    }

    fn tolerance(&self) -> Tolerance {
        self.tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_closed_form() {
        let g = GravitySimulation::new(9.8, 2.0, 100.0, -3.0);
        for i in 0..20 {
            let t = f64::from(i) * 0.25;
            let x = 2.0 - 3.0 * t + 0.5 * 9.8 * t * t;
            assert!((g.x(t) - x).abs() < 1e-12);
            assert!((g.dx(t) - (-3.0 + 9.8 * t)).abs() < 1e-12);
        }
        assert_eq!(g.x(0.0), 2.0);
        assert_eq!(g.dx(0.0), -3.0);
    }

    #[test]
    fn done_at_end_distance() {
        let g = GravitySimulation::new(2.0, 0.0, 9.0, 0.0);
        // x = t^2 reaches 9 at t = 3.
        assert!(!g.is_done(2.9));
        assert!(g.is_done(3.0));
        let tol = Tolerance::new(1.0, 1.0, 1.0);
        assert_eq!(g.with_tolerance(tol).tolerance(), tol);
    }
}
