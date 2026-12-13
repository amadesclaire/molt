//! Damped springs, ported from Flutter's `spring_simulation.dart`.

use crate::simulation::{Simulation, Tolerance};
use crate::util::near_zero;

/// The physical properties of a spring. Flutter's `SpringDescription`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringDescription {
    /// The mass on the end of the spring.
    pub mass: f64,
    /// The spring constant: force per unit of stretch.
    pub stiffness: f64,
    /// The damping coefficient: force per unit of velocity.
    pub damping: f64,
}

impl SpringDescription {
    /// Creates a spring from its three coefficients.
    pub const fn new(mass: f64, stiffness: f64, damping: f64) -> Self {
        Self {
            mass,
            stiffness,
            damping,
        }
    }

    /// Creates a spring from a damping ratio instead of a damping coefficient.
    ///
    /// A ratio of 1 is critically damped, below 1 bounces, above 1 creeps in
    /// slowly. Flutter's `SpringDescription.withDampingRatio`.
    pub fn with_damping_ratio(mass: f64, stiffness: f64, ratio: f64) -> Self {
        Self::new(mass, stiffness, ratio * 2.0 * (mass * stiffness).sqrt())
    }
}

/// The kind of motion a spring makes. Flutter's `SpringType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpringType {
    /// Reaches the target as fast as possible without overshooting.
    CriticallyDamped,
    /// Overshoots and oscillates around the target.
    UnderDamped,
    /// Approaches the target slowly without overshooting.
    OverDamped,
}

/// The closed-form solution of the spring equation for one damping regime.
/// Positions are relative to the target.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SpringSolution {
    Critical { r: f64, c1: f64, c2: f64 },
    Overdamped { r1: f64, r2: f64, c1: f64, c2: f64 },
    Underdamped { w: f64, r: f64, c1: f64, c2: f64 },
}

impl SpringSolution {
    fn new(spring: SpringDescription, distance: f64, velocity: f64) -> Self {
        let SpringDescription {
            mass,
            stiffness,
            damping,
        } = spring;
        let cmk = damping * damping - 4.0 * mass * stiffness;
        if cmk == 0.0 {
            let r = -damping / (2.0 * mass);
            let c1 = distance;
            let c2 = velocity - r * distance;
            Self::Critical { r, c1, c2 }
        } else if cmk > 0.0 {
            let r1 = (-damping - cmk.sqrt()) / (2.0 * mass);
            let r2 = (-damping + cmk.sqrt()) / (2.0 * mass);
            let c2 = (velocity - r1 * distance) / (r2 - r1);
            let c1 = distance - c2;
            Self::Overdamped { r1, r2, c1, c2 }
        } else {
            let w = (4.0 * mass * stiffness - damping * damping).sqrt() / (2.0 * mass);
            // Flutter writes `-(damping / 2.0 * mass)`, which is only right for
            // mass 1. This is the decay rate of the real solution for any mass.
            let r = -(damping / (2.0 * mass));
            let c1 = distance;
            let c2 = (velocity - r * distance) / w;
            Self::Underdamped { w, r, c1, c2 }
        }
    }

    fn x(&self, time: f64) -> f64 {
        match *self {
            Self::Critical { r, c1, c2 } => (c1 + c2 * time) * (r * time).exp(),
            Self::Overdamped { r1, r2, c1, c2 } => c1 * (r1 * time).exp() + c2 * (r2 * time).exp(),
            Self::Underdamped { w, r, c1, c2 } => {
                (r * time).exp() * (c1 * (w * time).cos() + c2 * (w * time).sin())
            }
        }
    }

    fn dx(&self, time: f64) -> f64 {
        match *self {
            Self::Critical { r, c1, c2 } => {
                let power = (r * time).exp();
                r * (c1 + c2 * time) * power + c2 * power
            }
            Self::Overdamped { r1, r2, c1, c2 } => c1 * r1 * (r1 * time).exp() + c2 * r2 * (r2 * time).exp(),
            Self::Underdamped { w, r, c1, c2 } => {
                let power = (r * time).exp();
                let cosine = (w * time).cos();
                let sine = (w * time).sin();
                power * (c2 * w * cosine - c1 * w * sine) + r * power * (c2 * sine + c1 * cosine)
            }
        }
    }

    fn spring_type(&self) -> SpringType {
        match self {
            Self::Critical { .. } => SpringType::CriticallyDamped,
            Self::Overdamped { .. } => SpringType::OverDamped,
            Self::Underdamped { .. } => SpringType::UnderDamped,
        }
    }
}

/// A mass on a spring moving toward `end`. Flutter's `SpringSimulation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSimulation {
    end_position: f64,
    solution: SpringSolution,
    snap_to_end: bool,
    tolerance: Tolerance,
}

impl SpringSimulation {
    /// A spring released at `start` with `velocity`, settling at `end`.
    pub fn new(spring: SpringDescription, start: f64, end: f64, velocity: f64) -> Self {
        Self {
            end_position: end,
            solution: SpringSolution::new(spring, start - end, velocity),
            snap_to_end: false,
            tolerance: Tolerance::DEFAULT,
        }
    }

    /// Replaces the tolerance.
    pub const fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// When set, `x` returns exactly `end` and `dx` exactly 0 once done.
    pub const fn with_snap_to_end(mut self, snap_to_end: bool) -> Self {
        self.snap_to_end = snap_to_end;
        self
    }

    /// Which damping regime the spring is in.
    pub fn spring_type(&self) -> SpringType {
        self.solution.spring_type()
    }
}

impl Simulation for SpringSimulation {
    fn x(&self, time: f64) -> f64 {
        if self.snap_to_end && self.is_done(time) {
            return self.end_position;
        }
        self.end_position + self.solution.x(time)
    }

    fn dx(&self, time: f64) -> f64 {
        if self.snap_to_end && self.is_done(time) {
            return 0.0;
        }
        self.solution.dx(time)
    }

    fn is_done(&self, time: f64) -> bool {
        near_zero(self.solution.x(time), self.tolerance.distance)
            && near_zero(self.solution.dx(time), self.tolerance.velocity)
    }

    fn tolerance(&self) -> Tolerance {
        self.tolerance
    }
}

/// A spring for scroll physics: `x` returns exactly `end` once done.
/// Flutter's `ScrollSpringSimulation`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollSpringSimulation {
    inner: SpringSimulation,
}

impl ScrollSpringSimulation {
    /// A spring released at `start` with `velocity`, settling at `end`.
    pub fn new(spring: SpringDescription, start: f64, end: f64, velocity: f64) -> Self {
        Self {
            inner: SpringSimulation::new(spring, start, end, velocity),
        }
    }

    /// Replaces the tolerance.
    pub const fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.inner.tolerance = tolerance;
        self
    }

    /// Which damping regime the spring is in.
    pub fn spring_type(&self) -> SpringType {
        self.inner.spring_type()
    }
}

impl Simulation for ScrollSpringSimulation {
    fn x(&self, time: f64) -> f64 {
        if self.is_done(time) {
            self.inner.end_position
        } else {
            self.inner.x(time)
        }
    }

    fn dx(&self, time: f64) -> f64 {
        self.inner.dx(time)
    }

    fn is_done(&self, time: f64) -> bool {
        self.inner.is_done(time)
    }

    fn tolerance(&self) -> Tolerance {
        self.inner.tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn critical() -> SpringDescription {
        // damping^2 = 4 * m * k exactly: 20^2 = 4 * 1 * 100.
        SpringDescription::new(1.0, 100.0, 20.0)
    }

    fn under() -> SpringDescription {
        SpringDescription::with_damping_ratio(1.0, 100.0, 0.3)
    }

    fn over() -> SpringDescription {
        SpringDescription::with_damping_ratio(1.0, 100.0, 2.0)
    }

    fn settle_time(sim: &dyn Simulation) -> Option<f64> {
        (0..100_000)
            .map(|i| f64::from(i) * 0.001)
            .find(|&t| sim.is_done(t))
    }

    #[test]
    fn types() {
        assert_eq!(
            SpringSimulation::new(critical(), 0.0, 1.0, 0.0).spring_type(),
            SpringType::CriticallyDamped
        );
        assert_eq!(
            SpringSimulation::new(under(), 0.0, 1.0, 0.0).spring_type(),
            SpringType::UnderDamped
        );
        assert_eq!(
            SpringSimulation::new(over(), 0.0, 1.0, 0.0).spring_type(),
            SpringType::OverDamped
        );
    }

    #[test]
    fn damping_ratio() {
        let s = SpringDescription::with_damping_ratio(4.0, 25.0, 0.5);
        assert!((s.damping - 10.0).abs() < 1e-12);
    }

    #[test]
    fn initial_conditions_and_settling_for_all_regimes() {
        for spring in [
            critical(),
            under(),
            over(),
            SpringDescription::new(3.0, 50.0, 4.0),
        ] {
            let sim = SpringSimulation::new(spring, 10.0, 50.0, -7.0);
            assert!((sim.x(0.0) - 10.0).abs() < 1e-9, "{spring:?}");
            assert!((sim.dx(0.0) + 7.0).abs() < 1e-9, "{spring:?}");
            let done = settle_time(&sim).expect("spring never settled");
            assert!((sim.x(done) - 50.0).abs() < 1e-3, "{spring:?}");
            assert!((sim.x(done + 50.0) - 50.0).abs() < 1e-3);
            assert!(sim.is_done(done + 50.0));
        }
    }

    #[test]
    fn velocity_is_derivative_of_position() {
        for spring in [critical(), under(), over()] {
            let sim = SpringSimulation::new(spring, 0.0, 1.0, 3.0);
            for i in 1..50 {
                let t = f64::from(i) * 0.01;
                let h = 1e-6;
                let numeric = (sim.x(t + h) - sim.x(t - h)) / (2.0 * h);
                assert!((numeric - sim.dx(t)).abs() < 1e-4, "{spring:?} at {t}");
            }
        }
    }

    #[test]
    fn mass_other_than_one_is_physical() {
        // Underdamped with mass 2: the envelope decays at damping / (2 * mass).
        let spring = SpringDescription::new(2.0, 200.0, 4.0);
        let sim = SpringSimulation::new(spring, 1.0, 0.0, 0.0);
        let period = 2.0 * std::f64::consts::PI / ((4.0 * 2.0 * 200.0 - 16.0_f64).sqrt() / 4.0);
        // After one whole period the sine term is zero and the cosine is one, so
        // the displacement is the envelope e^(-t). Flutter's formula would decay
        // at damping * mass / 2 = 4 instead of 1.
        let t = period;
        assert!((sim.x(t) - (-1.0 * t).exp()).abs() < 1e-9);
    }

    #[test]
    fn underdamped_overshoots_critical_does_not() {
        let max_x = |spring| {
            let sim = SpringSimulation::new(spring, 0.0, 1.0, 0.0);
            (0..5000)
                .map(|i| sim.x(f64::from(i) * 0.001))
                .fold(f64::NEG_INFINITY, f64::max)
        };
        assert!(max_x(under()) > 1.1);
        assert!(max_x(critical()) <= 1.0);
        assert!(max_x(over()) <= 1.0);
    }

    #[test]
    fn snap_to_end() {
        let sim = SpringSimulation::new(under(), 0.0, 1.0, 0.0).with_snap_to_end(true);
        let done = settle_time(&sim).unwrap();
        assert_eq!(sim.x(done), 1.0);
        assert_eq!(sim.dx(done), 0.0);
        assert_ne!(sim.x(0.05), 1.0);
    }

    #[test]
    fn scroll_spring_snaps() {
        let sim = ScrollSpringSimulation::new(over(), 0.0, 100.0, 0.0);
        let done = settle_time(&sim).unwrap();
        assert_eq!(sim.x(done), 100.0);
        assert_eq!(sim.spring_type(), SpringType::OverDamped);
        let tol = Tolerance::new(1.0, 0.1, 1.0);
        let loose = sim.with_tolerance(tol);
        assert_eq!(loose.tolerance(), tol);
        assert!(settle_time(&loose).unwrap() < done);
    }
}
