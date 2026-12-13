//! The animation controller, ported from Flutter's `animation_controller.dart`.
//!
//! The controller is a plain value. It never reads a clock and never calls
//! back: its owner passes the frame time to [`AnimationController::tick`] once
//! per frame and reads the [`TickResult`] to learn what changed.

use std::time::Duration;

use crate::curve::{Curve, Linear};
use crate::simulation::{Simulation, Tolerance};
use crate::spring::{SpringDescription, SpringSimulation};
use crate::status::AnimationStatus;
use crate::tween::AnimationValue;
use crate::util::{clamp_double, duration_seconds, lerp_double, scale_duration};

/// The spring [`AnimationController::fling`] uses when none is given:
/// critically damped, mass 1, stiffness 500. Flutter's `_kFlingSpringDescription`.
pub fn default_fling_spring() -> SpringDescription {
    SpringDescription::with_damping_ratio(1.0, 500.0, 1.0)
}

/// The tolerance of a fling. The spring aims `distance` past the bound so the
/// value reaches the bound before the spring settles. Flutter's `_kFlingTolerance`.
pub const FLING_TOLERANCE: Tolerance = Tolerance {
    distance: 0.01,
    time: 1e-3,
    velocity: f64::INFINITY,
};

/// What a call that can move the controller did.
///
/// Returned by [`AnimationController::tick`] and by every method that can
/// change the value or the status, so the owner never has to poll for status
/// changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickResult {
    /// The value changed during the call.
    pub changed: bool,
    /// The status after the call, if it differs from the last status reported.
    ///
    /// Each change is reported once. When one call passes through several
    /// statuses (for example `forward(Some(0.0))` on a completed controller,
    /// which Flutter reports as dismissed and then forward), only the final one
    /// is reported.
    pub status_changed: Option<AnimationStatus>,
    /// The controller is running a simulation and wants another tick.
    pub animating: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Forward,
    Reverse,
}

/// Flutter's `_InterpolationSimulation`: from `begin` to `end` over a duration,
/// shaped by a curve.
#[derive(Debug)]
struct InterpolationSimulation {
    begin: f64,
    end: f64,
    duration_seconds: f64,
    curve: Box<dyn Curve>,
}

impl Simulation for InterpolationSimulation {
    fn x(&self, time: f64) -> f64 {
        let t = clamp_double(time / self.duration_seconds, 0.0, 1.0);
        if t == 0.0 {
            self.begin
        } else if t == 1.0 {
            self.end
        } else {
            self.begin + (self.end - self.begin) * self.curve.transform(t)
        }
    }

    fn dx(&self, time: f64) -> f64 {
        let epsilon = self.tolerance().time;
        (self.x(time + epsilon) - self.x(time - epsilon)) / (2.0 * epsilon)
    }

    fn is_done(&self, time: f64) -> bool {
        time > self.duration_seconds
    }
}

/// Flutter's `_RepeatingSimulation`: sweeps `min..max` once per period, forever,
/// optionally alternating direction.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RepeatingSimulation {
    min: f64,
    max: f64,
    reverse: bool,
    period_seconds: f64,
    initial_t: f64,
}

impl RepeatingSimulation {
    fn new(initial_value: f64, min: f64, max: f64, reverse: bool, period: Duration) -> Self {
        let period_seconds = duration_seconds(period);
        let initial_t = if max == min {
            0.0
        } else {
            (clamp_double(initial_value, min, max) - min) / (max - min) * period_seconds
        };
        Self {
            min,
            max,
            reverse,
            period_seconds,
            initial_t,
        }
    }

    /// Whether `time` falls in an odd-numbered sweep that plays backwards.
    fn playing_reverse(&self, time: f64) -> bool {
        let total = time + self.initial_t;
        self.reverse && (total / self.period_seconds).floor() % 2.0 == 1.0
    }

    fn direction_at(&self, time: f64) -> Direction {
        if self.playing_reverse(time) {
            Direction::Reverse
        } else {
            Direction::Forward
        }
    }
}

impl Simulation for RepeatingSimulation {
    fn x(&self, time: f64) -> f64 {
        let total = time + self.initial_t;
        let t = (total / self.period_seconds) % 1.0;
        if self.playing_reverse(time) {
            lerp_double(self.max, self.min, t)
        } else {
            lerp_double(self.min, self.max, t)
        }
    }

    fn dx(&self, _time: f64) -> f64 {
        (self.max - self.min) / self.period_seconds
    }

    fn is_done(&self, _time: f64) -> bool {
        false
    }
}

#[derive(Debug)]
enum ActiveSimulation {
    Interpolation(InterpolationSimulation),
    Repeating(RepeatingSimulation),
    Custom(Box<dyn Simulation>),
}

impl ActiveSimulation {
    fn as_simulation(&self) -> &dyn Simulation {
        match self {
            Self::Interpolation(s) => s,
            Self::Repeating(s) => s,
            Self::Custom(s) => s.as_ref(),
        }
    }
}

/// Drives a value between two bounds over time. Flutter's `AnimationController`.
///
/// The value is normally in `0.0..=1.0`. Start an animation with
/// [`forward`](Self::forward), [`reverse`](Self::reverse),
/// [`animate_to`](Self::animate_to), [`repeat`](Self::repeat),
/// [`fling`](Self::fling) or [`animate_with`](Self::animate_with), then call
/// [`tick`](Self::tick) once per frame with the frame time until
/// [`TickResult::animating`] is false.
///
/// The first tick after an animation starts takes its frame time as the
/// animation's start, like the first callback of a Flutter `Ticker`, which
/// always has zero elapsed time.
#[derive(Debug)]
pub struct AnimationController {
    value: f64,
    lower_bound: f64,
    upper_bound: f64,
    /// How long a full run from the lower to the upper bound takes.
    pub duration: Duration,
    /// How long a full run from the upper to the lower bound takes, when it
    /// differs from [`duration`](Self::duration).
    pub reverse_duration: Option<Duration>,
    status: AnimationStatus,
    direction: Direction,
    simulation: Option<ActiveSimulation>,
    /// Frame time of the first tick of the current simulation.
    start_time: Option<Duration>,
    /// Elapsed time at the last tick of the current simulation.
    last_elapsed: Option<Duration>,
    last_reported_status: AnimationStatus,
}

impl AnimationController {
    /// A controller from 0 to 1 that takes `duration` for a full run. Starts dismissed at 0.
    pub fn new(duration: Duration) -> Self {
        let mut controller = Self {
            value: 0.0,
            lower_bound: 0.0,
            upper_bound: 1.0,
            duration,
            reverse_duration: None,
            status: AnimationStatus::Dismissed,
            direction: Direction::Forward,
            simulation: None,
            start_time: None,
            last_elapsed: None,
            last_reported_status: AnimationStatus::Dismissed,
        };
        controller.reset_to(0.0);
        controller
    }

    /// A controller with no bounds, starting at `value`, with zero duration.
    /// Flutter's `AnimationController.unbounded`. Use it with
    /// [`animate_with`](Self::animate_with) to run simulations.
    pub fn unbounded(value: f64) -> Self {
        Self::new(Duration::ZERO)
            .with_bounds(f64::NEG_INFINITY, f64::INFINITY)
            .with_value(value)
    }

    /// Replaces the bounds and moves the value to the new lower bound, which is
    /// where Flutter's constructor starts. Call [`with_value`](Self::with_value)
    /// afterwards to start elsewhere. Bounds given in the wrong order are swapped.
    pub fn with_bounds(mut self, lower_bound: f64, upper_bound: f64) -> Self {
        let (lower, upper) = if lower_bound > upper_bound {
            (upper_bound, lower_bound)
        } else {
            (lower_bound, upper_bound)
        };
        self.lower_bound = lower;
        self.upper_bound = upper;
        self.reset_to(lower);
        self
    }

    /// Starts the controller at `value`, clamped to the bounds.
    pub fn with_value(mut self, value: f64) -> Self {
        self.reset_to(value);
        self
    }

    /// Replaces the duration.
    pub fn with_duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Sets a separate duration for runs toward the lower bound.
    pub fn with_reverse_duration(mut self, reverse_duration: Duration) -> Self {
        self.reverse_duration = Some(reverse_duration);
        self
    }

    /// Construction-time value setting: no status change is reported for it.
    fn reset_to(&mut self, value: f64) {
        self.stop();
        self.internal_set_value(value);
        self.last_reported_status = self.status;
    }

    /// The current value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// The smallest value.
    pub fn lower_bound(&self) -> f64 {
        self.lower_bound
    }

    /// The largest value.
    pub fn upper_bound(&self) -> f64 {
        self.upper_bound
    }

    /// The current status.
    pub fn status(&self) -> AnimationStatus {
        self.status
    }

    /// Whether a simulation is running, so the owner should keep ticking.
    pub fn is_animating(&self) -> bool {
        self.simulation.is_some()
    }

    /// Whether the status is [`AnimationStatus::Completed`].
    pub fn is_completed(&self) -> bool {
        self.status.is_completed()
    }

    /// Whether the status is [`AnimationStatus::Dismissed`].
    pub fn is_dismissed(&self) -> bool {
        self.status.is_dismissed()
    }

    /// The rate of change of the value, in units per second, at the last tick.
    /// Zero when not animating.
    pub fn velocity(&self) -> f64 {
        match (&self.simulation, self.last_elapsed) {
            (Some(sim), Some(elapsed)) => sim.as_simulation().dx(duration_seconds(elapsed)),
            _ => 0.0,
        }
    }

    /// Stops any animation and sets the value, clamped to the bounds.
    ///
    /// The status becomes dismissed at the lower bound, completed at the upper
    /// bound, and otherwise forward or reverse by the last direction, as in Flutter.
    pub fn set_value(&mut self, value: f64) -> TickResult {
        let old = self.value;
        self.stop();
        self.internal_set_value(value);
        self.finish(old)
    }

    /// Stops any animation and sets the value to the lower bound.
    pub fn reset(&mut self) -> TickResult {
        self.set_value(self.lower_bound)
    }

    /// Stops the running animation, if any, leaving the value and status as they are.
    pub fn stop(&mut self) {
        self.simulation = None;
        self.start_time = None;
        self.last_elapsed = None;
    }

    /// Runs toward the upper bound, optionally jumping to `from` first.
    ///
    /// The run takes the part of [`duration`](Self::duration) that matches the
    /// part of the range left to cover.
    pub fn forward(&mut self, from: Option<f64>) -> TickResult {
        let old = self.value;
        self.direction = Direction::Forward;
        if let Some(from) = from {
            self.stop();
            self.internal_set_value(from);
        }
        self.animate_to_internal(self.upper_bound, None, Box::new(Linear));
        self.finish(old)
    }

    /// Runs toward the lower bound, optionally jumping to `from` first.
    ///
    /// Uses [`reverse_duration`](Self::reverse_duration) when set.
    pub fn reverse(&mut self, from: Option<f64>) -> TickResult {
        let old = self.value;
        self.direction = Direction::Reverse;
        if let Some(from) = from {
            self.stop();
            self.internal_set_value(from);
        }
        self.animate_to_internal(self.lower_bound, None, Box::new(Linear));
        self.finish(old)
    }

    /// Runs forward if the status is forward or completed, and in reverse otherwise.
    pub fn toggle(&mut self, from: Option<f64>) -> TickResult {
        if self.status.is_forward_or_completed() {
            self.reverse(from)
        } else {
            self.forward(from)
        }
    }

    /// Runs to `target` along `curve`, reporting the direction as forward.
    ///
    /// With `duration` set to `None`, the duration is scaled by the part of the
    /// range to cover. When the run takes no time the value jumps and the status
    /// becomes completed, even if `target` is not the upper bound, as in Flutter.
    pub fn animate_to(
        &mut self,
        target: f64,
        duration: Option<Duration>,
        curve: impl Curve + 'static,
    ) -> TickResult {
        let old = self.value;
        self.direction = Direction::Forward;
        self.animate_to_internal(target, duration, Box::new(curve));
        self.finish(old)
    }

    /// Runs to `target` along `curve`, reporting the direction as reverse.
    pub fn animate_back(
        &mut self,
        target: f64,
        duration: Option<Duration>,
        curve: impl Curve + 'static,
    ) -> TickResult {
        let old = self.value;
        self.direction = Direction::Reverse;
        self.animate_to_internal(target, duration, Box::new(curve));
        self.finish(old)
    }

    /// Sweeps from `min` to `max` (defaulting to the bounds) once per `period`
    /// (defaulting to [`duration`](Self::duration)), forever. With `reverse`,
    /// every other sweep runs from `max` back to `min`.
    ///
    /// The sweep starts from the current value. A zero period does nothing.
    pub fn repeat(
        &mut self,
        min: Option<f64>,
        max: Option<f64>,
        reverse: bool,
        period: Option<Duration>,
    ) -> TickResult {
        let old = self.value;
        let min = min.unwrap_or(self.lower_bound);
        let max = max.unwrap_or(self.upper_bound);
        let period = period.unwrap_or(self.duration);
        self.stop();
        if period.is_zero() {
            return self.finish(old);
        }
        let sim = RepeatingSimulation::new(self.value, min, max, reverse, period);
        self.start_simulation(ActiveSimulation::Repeating(sim));
        self.finish(old)
    }

    /// Flings toward the upper bound (positive `velocity`) or the lower bound
    /// (negative), driven by `spring` or [`default_fling_spring`].
    pub fn fling(&mut self, velocity: f64, spring: Option<SpringDescription>) -> TickResult {
        let old = self.value;
        let spring = spring.unwrap_or_else(default_fling_spring);
        let (direction, target) = if velocity < 0.0 {
            (Direction::Reverse, self.lower_bound - FLING_TOLERANCE.distance)
        } else {
            (Direction::Forward, self.upper_bound + FLING_TOLERANCE.distance)
        };
        self.direction = direction;
        let sim = SpringSimulation::new(spring, self.value, target, velocity).with_tolerance(FLING_TOLERANCE);
        self.stop();
        self.start_simulation(ActiveSimulation::Custom(Box::new(sim)));
        self.finish(old)
    }

    /// Drives the value with `simulation`, reporting the direction as forward.
    /// The value is clamped to the bounds.
    pub fn animate_with(&mut self, simulation: Box<dyn Simulation>) -> TickResult {
        let old = self.value;
        self.stop();
        self.direction = Direction::Forward;
        self.start_simulation(ActiveSimulation::Custom(simulation));
        self.finish(old)
    }

    /// Drives the value with `simulation`, reporting the direction as reverse.
    pub fn animate_back_with(&mut self, simulation: Box<dyn Simulation>) -> TickResult {
        let old = self.value;
        self.stop();
        self.direction = Direction::Reverse;
        self.start_simulation(ActiveSimulation::Custom(simulation));
        self.finish(old)
    }

    /// Advances the running animation to `frame_time`.
    ///
    /// `frame_time` is any monotonic clock reading. The first tick after an
    /// animation starts sets that animation's zero; later ticks use the time
    /// since then. A frame time earlier than a previous one is treated as no
    /// time passing, so the value never runs backwards in time.
    pub fn tick(&mut self, frame_time: Duration) -> TickResult {
        let old = self.value;
        let Some(sim) = &self.simulation else {
            return self.finish(old);
        };
        let start = *self.start_time.get_or_insert(frame_time);
        let mut elapsed = frame_time.saturating_sub(start);
        if let Some(last) = self.last_elapsed {
            elapsed = elapsed.max(last);
        }
        let seconds = duration_seconds(elapsed);
        let x = sim.as_simulation().x(seconds);
        let done = sim.as_simulation().is_done(seconds);
        let repeat_direction = match sim {
            ActiveSimulation::Repeating(r) => Some(r.direction_at(seconds)),
            _ => None,
        };

        self.last_elapsed = Some(elapsed);
        self.value = clamp_double(x, self.lower_bound, self.upper_bound);
        if let Some(direction) = repeat_direction {
            self.direction = direction;
            self.status = self.running_status();
        }
        if done {
            self.status = self.stopped_status();
            self.stop();
        }
        self.finish(old)
    }

    /// Flutter's `_internalSetValue`.
    fn internal_set_value(&mut self, value: f64) {
        self.value = clamp_double(value, self.lower_bound, self.upper_bound);
        self.status = if self.value == self.lower_bound {
            AnimationStatus::Dismissed
        } else if self.value == self.upper_bound {
            AnimationStatus::Completed
        } else {
            self.running_status()
        };
    }

    fn running_status(&self) -> AnimationStatus {
        match self.direction {
            Direction::Forward => AnimationStatus::Forward,
            Direction::Reverse => AnimationStatus::Reverse,
        }
    }

    fn stopped_status(&self) -> AnimationStatus {
        match self.direction {
            Direction::Forward => AnimationStatus::Completed,
            Direction::Reverse => AnimationStatus::Dismissed,
        }
    }

    /// Flutter's `_animateToInternal`, minus the accessibility time scale.
    fn animate_to_internal(&mut self, target: f64, duration: Option<Duration>, curve: Box<dyn Curve>) {
        let simulation_duration = match duration {
            None => {
                let range = self.upper_bound - self.lower_bound;
                let remaining_fraction = if range.is_finite() {
                    (target - self.value).abs() / range
                } else {
                    1.0
                };
                let direction_duration = match (self.direction, self.reverse_duration) {
                    (Direction::Reverse, Some(reverse)) => reverse,
                    _ => self.duration,
                };
                scale_duration(direction_duration, remaining_fraction)
            }
            Some(_) if target == self.value => Duration::ZERO,
            Some(duration) => duration,
        };
        self.stop();
        if simulation_duration.is_zero() {
            if self.value != target {
                self.value = clamp_double(target, self.lower_bound, self.upper_bound);
            }
            self.status = self.stopped_status();
            return;
        }
        let sim = InterpolationSimulation {
            begin: self.value,
            end: target,
            duration_seconds: duration_seconds(simulation_duration),
            curve,
        };
        self.start_simulation(ActiveSimulation::Interpolation(sim));
    }

    /// Flutter's `_startSimulation`. The clock starts at the next tick.
    fn start_simulation(&mut self, simulation: ActiveSimulation) {
        let x = simulation.as_simulation().x(0.0);
        if let ActiveSimulation::Repeating(r) = &simulation {
            self.direction = r.direction_at(0.0);
        }
        self.value = clamp_double(x, self.lower_bound, self.upper_bound);
        self.simulation = Some(simulation);
        self.start_time = None;
        self.last_elapsed = Some(Duration::ZERO);
        self.status = self.running_status();
    }

    /// Builds the result of a public call and records the reported status.
    fn finish(&mut self, old_value: f64) -> TickResult {
        let status_changed = if self.status == self.last_reported_status {
            None
        } else {
            self.last_reported_status = self.status;
            Some(self.status)
        };
        TickResult {
            changed: self.value != old_value,
            status_changed,
            animating: self.is_animating(),
        }
    }
}

impl AnimationValue for AnimationController {
    fn value(&self) -> f64 {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves;
    use crate::gravity::GravitySimulation;
    use AnimationStatus::{Completed, Dismissed, Forward, Reverse};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// Ticks at each time and collects values and reported status changes.
    fn run(c: &mut AnimationController, times: &[u64]) -> (Vec<f64>, Vec<AnimationStatus>) {
        let mut values = Vec::new();
        let mut statuses = Vec::new();
        for &t in times {
            let r = c.tick(ms(t));
            values.push(c.value());
            statuses.extend(r.status_changed);
        }
        (values, statuses)
    }

    #[test]
    fn new_controller_is_dismissed() {
        let c = AnimationController::new(ms(300));
        assert_eq!(c.value(), 0.0);
        assert_eq!(c.status(), Dismissed);
        assert!(c.is_dismissed() && !c.is_completed() && !c.is_animating());
        assert_eq!(c.velocity(), 0.0);
        assert_eq!((c.lower_bound(), c.upper_bound()), (0.0, 1.0));
    }

    #[test]
    fn forward_over_300ms() {
        let mut c = AnimationController::new(ms(300));
        let start = c.forward(None);
        assert_eq!(start.status_changed, Some(Forward));
        assert!(start.animating && !start.changed);
        let (values, statuses) = run(&mut c, &[1000, 1100, 1200, 1300, 1400]);
        let want = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 1.0];
        for (v, w) in values.iter().zip(want) {
            assert!(close(*v, w), "{values:?}");
        }
        assert_eq!(statuses, vec![Completed]);
        assert!(c.is_completed());
        assert!(!c.is_animating());
        // Further ticks do nothing.
        let r = c.tick(ms(2000));
        assert_eq!(
            r,
            TickResult {
                changed: false,
                status_changed: None,
                animating: false
            }
        );
    }

    #[test]
    fn forward_reports_forward_then_completed_exactly_once() {
        let mut c = AnimationController::new(ms(300));
        let mut all = Vec::new();
        all.extend(c.forward(None).status_changed);
        for t in [0, 100, 200, 300, 400, 500] {
            all.extend(c.tick(ms(t)).status_changed);
        }
        assert_eq!(all, vec![Forward, Completed]);
    }

    #[test]
    fn velocity_while_running() {
        let mut c = AnimationController::new(ms(500));
        c.forward(None);
        c.tick(ms(0));
        c.tick(ms(250));
        assert!((c.velocity() - 2.0).abs() < 1e-6);
    }

    #[test]
    fn reverse_runs_down() {
        let mut c = AnimationController::new(ms(200)).with_value(1.0);
        assert_eq!(c.status(), Completed);
        assert_eq!(c.reverse(None).status_changed, Some(Reverse));
        let (values, statuses) = run(&mut c, &[0, 50, 100, 200, 250]);
        assert!(close(values[1], 0.75) && close(values[2], 0.5));
        assert_eq!(values[3], 0.0);
        assert_eq!(statuses, vec![Dismissed]);
        assert!(c.is_dismissed());
    }

    #[test]
    fn reverse_duration_is_used_for_reverse() {
        let mut c = AnimationController::new(ms(100))
            .with_reverse_duration(ms(400))
            .with_value(1.0);
        c.reverse(None);
        let (values, _) = run(&mut c, &[0, 100, 200]);
        assert!(close(values[1], 0.75));
        assert!(close(values[2], 0.5));
        // Forward still uses the forward duration.
        c.forward(None);
        let (values, _) = run(&mut c, &[1000, 1025]);
        assert!(close(values[1], 0.75));
    }

    #[test]
    fn forward_from_middle_scales_duration() {
        let mut c = AnimationController::new(ms(1000));
        c.set_value(0.5);
        c.forward(None);
        let (values, statuses) = run(&mut c, &[0, 250, 500, 501]);
        assert!(close(values[1], 0.75));
        assert_eq!(values[2], 1.0);
        assert_eq!(statuses, vec![Completed]);
    }

    #[test]
    fn forward_from_jumps_first() {
        let mut c = AnimationController::new(ms(1000)).with_value(1.0);
        let r = c.forward(Some(0.0));
        assert!(r.changed);
        assert_eq!(c.value(), 0.0);
        // Completed -> Dismissed -> Forward collapses to the final status.
        assert_eq!(r.status_changed, Some(Forward));
        let (values, _) = run(&mut c, &[0, 500]);
        assert!(close(values[1], 0.5));
    }

    #[test]
    fn stop_freezes_value() {
        let mut c = AnimationController::new(ms(100));
        c.forward(None);
        c.tick(ms(0));
        c.tick(ms(50));
        c.stop();
        assert!(!c.is_animating());
        assert!(close(c.value(), 0.5));
        assert_eq!(c.status(), Forward);
        assert_eq!(c.velocity(), 0.0);
        let r = c.tick(ms(100));
        assert!(!r.changed && !r.animating);
        assert!(close(c.value(), 0.5));
    }

    #[test]
    fn set_value_sets_status() {
        let mut c = AnimationController::new(ms(100));
        assert_eq!(c.set_value(1.0).status_changed, Some(Completed));
        assert_eq!(c.set_value(5.0).status_changed, None);
        assert_eq!(c.value(), 1.0);
        assert_eq!(c.set_value(0.0).status_changed, Some(Dismissed));
        assert_eq!(c.set_value(-1.0).status_changed, None);
        assert_eq!(c.value(), 0.0);
        // In between takes the last direction.
        assert_eq!(c.set_value(0.5).status_changed, Some(Forward));
        assert_eq!(c.reverse(None).status_changed, Some(Reverse));
        let r = c.set_value(0.3);
        assert!(!c.is_animating());
        assert_eq!(c.status(), Reverse);
        assert_eq!(r.status_changed, None);
        assert_eq!(c.reset().status_changed, Some(Dismissed));
    }

    #[test]
    fn set_value_stops_animation() {
        let mut c = AnimationController::new(ms(100));
        c.forward(None);
        c.tick(ms(0));
        c.set_value(0.2);
        assert!(!c.is_animating());
        c.tick(ms(50));
        assert_eq!(c.value(), 0.2);
    }

    #[test]
    fn repeat_wraps() {
        let mut c = AnimationController::new(ms(100));
        let r = c.repeat(None, None, false, None);
        assert_eq!(r.status_changed, Some(Forward));
        let (values, statuses) = run(&mut c, &[0, 50, 99, 150, 250, 1_000_030]);
        assert!(close(values[1], 0.5));
        assert!(close(values[2], 0.99));
        assert!(close(values[3], 0.5));
        assert!(close(values[4], 0.5));
        assert!(close(values[5], 0.3));
        assert!(statuses.is_empty());
        assert!(c.is_animating());
        assert!((c.velocity() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn repeat_reverse_ping_pongs() {
        let mut c = AnimationController::new(ms(100));
        c.repeat(None, None, true, None);
        let (values, statuses) = run(&mut c, &[0, 25, 125, 150, 225]);
        assert!(close(values[1], 0.25));
        assert!(close(values[2], 0.75));
        assert!(close(values[3], 0.5));
        assert!(close(values[4], 0.25));
        assert_eq!(statuses, vec![Reverse, Forward]);
    }

    #[test]
    fn repeat_with_range_and_period_starts_from_current_value() {
        let mut c = AnimationController::new(ms(100)).with_value(0.5);
        c.repeat(Some(0.4), Some(0.8), false, Some(ms(400)));
        // 0.5 is a quarter of the way through 0.4..0.8, so 100 ms into the period.
        let (values, _) = run(&mut c, &[0, 100, 250, 350]);
        assert!(close(values[0], 0.5));
        assert!(close(values[1], 0.6));
        assert!(close(values[2], 0.75));
        // Wrapped back to the start of the range.
        assert!(close(values[3], 0.45));
    }

    #[test]
    fn repeat_with_zero_period_does_nothing() {
        let mut c = AnimationController::new(Duration::ZERO);
        let r = c.repeat(None, None, false, None);
        assert!(!r.animating && r.status_changed.is_none());
    }

    #[test]
    fn animate_to_with_curve() {
        let mut c = AnimationController::new(ms(1000));
        c.animate_to(0.5, Some(ms(200)), curves::EASE_IN);
        let (values, statuses) = run(&mut c, &[0, 100, 200, 201]);
        assert!(close(values[1], 0.5 * curves::EASE_IN.transform(0.5)));
        assert_eq!(values[2], 0.5);
        // animate_to always finishes as completed, as in Flutter.
        assert_eq!(statuses, vec![Completed]);
        assert_eq!(c.status(), Completed);
    }

    #[test]
    fn animate_to_without_duration_scales() {
        let mut c = AnimationController::new(ms(1000));
        c.animate_to(0.25, None, Linear);
        let (values, _) = run(&mut c, &[0, 125, 250, 251]);
        assert!(close(values[1], 0.125));
        assert_eq!(values[3], 0.25);
        assert!(!c.is_animating());
    }

    #[test]
    fn animate_back_finishes_dismissed() {
        let mut c = AnimationController::new(ms(1000)).with_value(0.8);
        let r = c.animate_back(0.4, Some(ms(100)), Linear);
        assert_eq!(r.status_changed, Some(Reverse));
        let (_, statuses) = run(&mut c, &[0, 101]);
        assert_eq!(c.value(), 0.4);
        assert_eq!(statuses, vec![Dismissed]);
    }

    #[test]
    fn zero_duration_completes_immediately() {
        let mut c = AnimationController::new(Duration::ZERO);
        let r = c.forward(None);
        assert_eq!(c.value(), 1.0);
        assert!(r.changed && !r.animating);
        assert_eq!(r.status_changed, Some(Completed));
        let r = c.reverse(None);
        assert_eq!(c.value(), 0.0);
        assert_eq!(r.status_changed, Some(Dismissed));
    }

    #[test]
    fn already_at_target_completes_immediately() {
        let mut c = AnimationController::new(ms(300)).with_value(1.0);
        let r = c.forward(None);
        assert!(!r.changed && !r.animating);
        // Already completed at construction, so nothing new to report.
        assert_eq!(r.status_changed, None);
        let mut c = AnimationController::new(ms(300)).with_value(0.5);
        let r = c.animate_to(0.5, Some(ms(100)), Linear);
        assert!(!r.animating);
        assert_eq!(r.status_changed, Some(Completed));
    }

    #[test]
    fn fling_ends_at_bound() {
        let mut c = AnimationController::new(ms(300));
        let r = c.fling(2.0, None);
        assert_eq!(r.status_changed, Some(Forward));
        let mut statuses = Vec::new();
        let mut t = 0;
        while c.is_animating() && t < 10_000 {
            statuses.extend(c.tick(ms(t)).status_changed);
            t += 16;
        }
        assert_eq!(c.value(), 1.0);
        assert_eq!(statuses, vec![Completed]);

        let r = c.fling(-2.0, None);
        assert_eq!(r.status_changed, Some(Reverse));
        let mut t = 0;
        while c.is_animating() && t < 10_000 {
            c.tick(ms(t));
            t += 16;
        }
        assert_eq!(c.value(), 0.0);
        assert!(c.is_dismissed());
    }

    #[test]
    fn animate_with_custom_simulation_clamps() {
        let mut c = AnimationController::new(ms(300));
        c.animate_with(Box::new(GravitySimulation::new(2.0, 0.0, 0.5, 0.0)));
        // x = t^2, done once x >= 0.5 (t of about 0.707 s).
        let (values, statuses) = run(&mut c, &[0, 400, 600]);
        assert!(close(values[1], 0.16));
        assert!(close(values[2], 0.36));
        assert!(statuses.is_empty());
        let (values, statuses) = run(&mut c, &[800]);
        assert!(close(values[0], 0.64));
        assert_eq!(statuses, vec![Completed]);
        assert!(!c.is_animating());

        let mut u = AnimationController::unbounded(0.0);
        assert_eq!(u.status(), Forward);
        u.animate_with(Box::new(GravitySimulation::new(0.0, 0.0, 100.0, 50.0)));
        let (values, _) = run(&mut u, &[0, 1000, 2000]);
        assert_eq!(values, vec![0.0, 50.0, 100.0]);
        assert!(u.is_completed());
    }

    #[test]
    fn animate_back_with_reports_reverse() {
        let mut c = AnimationController::new(ms(300)).with_value(1.0);
        let r = c.animate_back_with(Box::new(GravitySimulation::new(0.0, 1.0, 2.0, -10.0)));
        assert_eq!(r.status_changed, Some(Reverse));
        let (_, statuses) = run(&mut c, &[0, 300]);
        assert_eq!(statuses, vec![Dismissed]);
        assert_eq!(c.value(), 0.0);
    }

    #[test]
    fn backwards_and_equal_frame_times_do_not_go_back() {
        let mut c = AnimationController::new(ms(1000));
        c.forward(None);
        c.tick(ms(500));
        c.tick(ms(800));
        let v = c.value();
        let r = c.tick(ms(800));
        assert!(!r.changed);
        let r = c.tick(ms(600));
        assert!(!r.changed);
        assert_eq!(c.value(), v);
        // Before the start time entirely.
        c.tick(ms(0));
        assert_eq!(c.value(), v);
        c.tick(ms(900));
        assert!(close(c.value(), 0.4));
    }

    #[test]
    fn new_animation_mid_flight_restarts_clock() {
        let mut c = AnimationController::new(ms(1000));
        c.forward(None);
        c.tick(ms(5000));
        c.tick(ms(5500));
        assert!(close(c.value(), 0.5));
        let r = c.reverse(None);
        assert_eq!(r.status_changed, Some(Reverse));
        // The next tick is the reverse animation's zero, whatever the clock says.
        c.tick(ms(9000));
        assert!(close(c.value(), 0.5));
        c.tick(ms(9250));
        assert!(close(c.value(), 0.25));
    }

    #[test]
    fn toggle_switches_direction() {
        let mut c = AnimationController::new(Duration::ZERO);
        c.toggle(None);
        assert!(c.is_completed());
        c.toggle(None);
        assert!(c.is_dismissed());
    }

    #[test]
    fn custom_bounds() {
        let mut c = AnimationController::new(ms(1000)).with_bounds(10.0, -10.0);
        assert_eq!((c.lower_bound(), c.upper_bound()), (-10.0, 10.0));
        assert_eq!(c.value(), -10.0);
        assert!(c.is_dismissed());
        c.forward(None);
        let (values, _) = run(&mut c, &[0, 500]);
        assert!(close(values[1], 0.0));
        let c = c.with_duration(ms(5));
        assert_eq!(c.duration, ms(5));
    }

    #[test]
    fn controller_is_an_animation_value() {
        use crate::tween::{Animatable, Tween};
        let mut c = AnimationController::new(ms(100));
        c.set_value(0.25);
        assert_eq!(Tween::new(0.0, 8.0).evaluate(&c), 2.0);
    }
}
