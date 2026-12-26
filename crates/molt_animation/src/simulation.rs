//! The simulation protocol, ported from Flutter's `physics` library.

use std::fmt;

use crate::util::clamp_double;

/// How close a simulation must get to count as settled. Flutter's `Tolerance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// Largest distance from the target that counts as there.
    pub distance: f64,
    /// Largest time difference, in seconds, that counts as the same moment.
    pub time: f64,
    /// Largest speed, in units per second, that counts as stopped.
    pub velocity: f64,
}

impl Tolerance {
    /// Flutter's `Tolerance.defaultTolerance`: `1e-3` for each field.
    pub const DEFAULT: Self = Self::new(1e-3, 1e-3, 1e-3);

    /// Creates a tolerance.
    pub const fn new(distance: f64, time: f64, velocity: f64) -> Self {
        Self {
            distance,
            time,
            velocity,
        }
    }
}

impl Default for Tolerance {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A one-dimensional motion as a function of time. Flutter's `Simulation`.
///
/// Time is in seconds from the start of the simulation, as in Flutter.
pub trait Simulation: fmt::Debug {
    /// Position at `time`.
    fn x(&self, time: f64) -> f64;

    /// Velocity at `time`.
    fn dx(&self, time: f64) -> f64;

    /// Whether the simulation has settled by `time`.
    fn is_done(&self, time: f64) -> bool;

    /// How close to settled counts as settled.
    fn tolerance(&self) -> Tolerance {
        Tolerance::DEFAULT
    }
}

impl<S: Simulation + ?Sized> Simulation for Box<S> {
    fn x(&self, time: f64) -> f64 {
        (**self).x(time)
    }

    fn dx(&self, time: f64) -> f64 {
        (**self).dx(time)
    }

    fn is_done(&self, time: f64) -> bool {
        (**self).is_done(time)
    }

    fn tolerance(&self) -> Tolerance {
        (**self).tolerance()
    }
}

/// Another simulation with its position and velocity clamped to ranges.
/// Flutter's `ClampedSimulation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClampedSimulation<S> {
    /// The simulation being clamped.
    pub simulation: S,
    /// Smallest position.
    pub x_min: f64,
    /// Largest position.
    pub x_max: f64,
    /// Smallest velocity.
    pub dx_min: f64,
    /// Largest velocity.
    pub dx_max: f64,
}

impl<S: Simulation> ClampedSimulation<S> {
    /// Wraps `simulation` with no limits. Set the fields to add some.
    pub const fn new(simulation: S) -> Self {
        Self {
            simulation,
            x_min: f64::NEG_INFINITY,
            x_max: f64::INFINITY,
            dx_min: f64::NEG_INFINITY,
            dx_max: f64::INFINITY,
        }
    }

    /// Limits the position to `min..=max`.
    pub const fn with_x_range(mut self, min: f64, max: f64) -> Self {
        self.x_min = min;
        self.x_max = max;
        self
    }

    /// Limits the velocity to `min..=max`.
    pub const fn with_dx_range(mut self, min: f64, max: f64) -> Self {
        self.dx_min = min;
        self.dx_max = max;
        self
    }
}

impl<S: Simulation> Simulation for ClampedSimulation<S> {
    fn x(&self, time: f64) -> f64 {
        clamp_double(self.simulation.x(time), self.x_min, self.x_max)
    }

    fn dx(&self, time: f64) -> f64 {
        clamp_double(self.simulation.dx(time), self.dx_min, self.dx_max)
    }

    fn is_done(&self, time: f64) -> bool {
        self.simulation.is_done(time)
    }

    fn tolerance(&self) -> Tolerance {
        self.simulation.tolerance()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gravity::GravitySimulation;

    #[test]
    fn default_tolerance() {
        assert_eq!(Tolerance::default(), Tolerance::new(0.001, 0.001, 0.001));
    }

    #[test]
    fn clamped_simulation_clamps() {
        let g = GravitySimulation::new(10.0, 0.0, 1000.0, 0.0);
        let c = ClampedSimulation::new(g)
            .with_x_range(0.0, 5.0)
            .with_dx_range(-1.0, 3.0);
        assert_eq!(c.x(0.5), 1.25);
        assert_eq!(c.x(10.0), 5.0);
        assert_eq!(c.dx(0.1), 1.0);
        assert_eq!(c.dx(10.0), 3.0);
        assert_eq!(c.is_done(1.0), g.is_done(1.0));
        assert_eq!(c.is_done(100.0), g.is_done(100.0));
        let boxed: Box<dyn Simulation> = Box::new(c);
        assert_eq!(boxed.x(10.0), 5.0);
        assert_eq!(boxed.tolerance(), Tolerance::DEFAULT);
    }
}
