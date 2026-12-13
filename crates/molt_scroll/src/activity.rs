//! Scroll activities, ported from Flutter's `scroll_activity.dart`.
//!
//! Flutter's activities call back into their position. Here they are plain
//! state held by [`ScrollPosition`](crate::ScrollPosition), which runs the
//! transitions itself.

use std::time::Duration;

use molt_animation::{Curve, Simulation};

use crate::notification::{DragEndDetails, DragStartDetails, DragUpdateDetails};
use crate::util::{clamp_double, seconds, sign};

/// What a scroll position is doing.
#[derive(Debug)]
pub enum ScrollActivity {
    /// At rest. Flutter's `IdleScrollActivity`.
    Idle,
    /// A pointer is down but has not started dragging. Flutter's
    /// `HoldScrollActivity`.
    Hold,
    /// Following a drag. Flutter's `DragScrollActivity` with its
    /// `ScrollDragController`.
    Drag(ScrollDragController),
    /// Following a simulation. Flutter's `BallisticScrollActivity`.
    Ballistic(BallisticActivity),
    /// Animating to a target over a duration. Flutter's `DrivenScrollActivity`.
    Driven(DrivenActivity),
}

/// The activity kinds, without data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollActivityKind {
    /// [`ScrollActivity::Idle`].
    Idle,
    /// [`ScrollActivity::Hold`].
    Hold,
    /// [`ScrollActivity::Drag`].
    Drag,
    /// [`ScrollActivity::Ballistic`].
    Ballistic,
    /// [`ScrollActivity::Driven`].
    Driven,
}

impl ScrollActivity {
    /// The kind of activity.
    pub const fn kind(&self) -> ScrollActivityKind {
        match self {
            Self::Idle => ScrollActivityKind::Idle,
            Self::Hold => ScrollActivityKind::Hold,
            Self::Drag(_) => ScrollActivityKind::Drag,
            Self::Ballistic(_) => ScrollActivityKind::Ballistic,
            Self::Driven(_) => ScrollActivityKind::Driven,
        }
    }

    /// Whether the activity counts as scrolling (drag, ballistic, driven).
    pub const fn is_scrolling(&self) -> bool {
        matches!(self, Self::Drag(_) | Self::Ballistic(_) | Self::Driven(_))
    }

    /// Whether pointer events to the content should be ignored.
    pub const fn should_ignore_pointer(&self) -> bool {
        match self {
            Self::Idle | Self::Hold => false,
            Self::Drag(_) | Self::Driven(_) => true,
            Self::Ballistic(b) => b.should_ignore_pointer,
        }
    }

    /// Velocity of the motion in pixels per second; 0 unless ballistic or
    /// driven.
    pub const fn velocity(&self) -> f64 {
        match self {
            Self::Idle | Self::Hold | Self::Drag(_) => 0.0,
            Self::Ballistic(b) => b.velocity,
            Self::Driven(d) => d.velocity,
        }
    }
}

/// A ballistic motion in progress.
#[derive(Debug)]
pub struct BallisticActivity {
    pub(crate) simulation: Box<dyn Simulation>,
    pub(crate) elapsed: Duration,
    pub(crate) velocity: f64,
    pub(crate) should_ignore_pointer: bool,
}

impl BallisticActivity {
    pub(crate) fn new(simulation: Box<dyn Simulation>, should_ignore_pointer: bool) -> Self {
        let velocity = simulation.dx(0.0);
        Self {
            simulation,
            elapsed: Duration::ZERO,
            velocity,
            should_ignore_pointer,
        }
    }

    /// The simulation being followed.
    pub fn simulation(&self) -> &dyn Simulation {
        &*self.simulation
    }

    /// Time since the activity began, as advanced by `tick`.
    pub const fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Advances the clock and samples: `(x, done, velocity)`.
    pub(crate) fn advance(&mut self, dt: Duration) -> (f64, bool) {
        self.elapsed = self.elapsed.saturating_add(dt);
        let t = seconds(self.elapsed);
        let x = self.simulation.x(t);
        let done = self.simulation.is_done(t);
        // A finished AnimationController reports velocity 0.
        self.velocity = if done { 0.0 } else { self.simulation.dx(t) };
        (x, done)
    }
}

/// An animation to a target over a fixed duration.
#[derive(Debug)]
pub struct DrivenActivity {
    pub(crate) from: f64,
    pub(crate) to: f64,
    pub(crate) duration: Duration,
    pub(crate) curve: Box<dyn Curve>,
    pub(crate) elapsed: Duration,
    pub(crate) velocity: f64,
}

impl DrivenActivity {
    pub(crate) fn new(from: f64, to: f64, duration: Duration, curve: Box<dyn Curve>) -> Self {
        let mut activity = Self {
            from,
            to,
            duration,
            curve,
            elapsed: Duration::ZERO,
            velocity: 0.0,
        };
        activity.velocity = activity.dx(0.0);
        activity
    }

    /// Start value.
    pub const fn from(&self) -> f64 {
        self.from
    }

    /// Target value.
    pub const fn to(&self) -> f64 {
        self.to
    }

    /// Total duration.
    pub const fn duration(&self) -> Duration {
        self.duration
    }

    /// Time since the activity began, as advanced by `tick`.
    pub const fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Flutter's `_InterpolationSimulation.x`.
    fn x(&self, time: f64) -> f64 {
        let t = clamp_double(time / seconds(self.duration), 0.0, 1.0);
        if t == 0.0 {
            self.from
        } else if t == 1.0 {
            self.to
        } else {
            self.from + (self.to - self.from) * self.curve.transform(t)
        }
    }

    /// Flutter's `_InterpolationSimulation.dx`: a central difference with
    /// the default time tolerance.
    fn dx(&self, time: f64) -> f64 {
        let epsilon = 1e-3;
        (self.x(time + epsilon) - self.x(time - epsilon)) / (2.0 * epsilon)
    }

    pub(crate) fn advance(&mut self, dt: Duration) -> (f64, bool) {
        self.elapsed = self.elapsed.saturating_add(dt);
        let t = seconds(self.elapsed);
        let x = self.x(t);
        // `_InterpolationSimulation.isDone` is strictly after the duration.
        let done = t > seconds(self.duration);
        self.velocity = if done { 0.0 } else { self.dx(t) };
        (x, done)
    }
}

/// The last drag event a drag activity saw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LastDragDetails {
    /// The drag start.
    Start(DragStartDetails),
    /// A drag move.
    Update(DragUpdateDetails),
    /// The release.
    End(DragEndDetails),
}

/// Drag bookkeeping: the motion start threshold and momentum carried from
/// the motion the drag interrupted. Flutter's `ScrollDragController`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollDragController {
    carried_velocity: f64,
    motion_start_distance_threshold: Option<f64>,
    last_non_stationary_timestamp: Option<Duration>,
    retain_momentum: bool,
    offset_since_last_stop: Option<f64>,
    last_details: LastDragDetails,
}

impl ScrollDragController {
    /// How long a drag may hold still before losing carried momentum.
    pub const MOMENTUM_RETAIN_STATIONARY_DURATION_THRESHOLD: Duration = Duration::from_millis(20);
    /// A release must be at least this share of the carried velocity, in the
    /// same direction, to keep it.
    pub const MOMENTUM_RETAIN_VELOCITY_THRESHOLD_FACTOR: f64 = 0.5;
    /// How long a drag must hold still before the motion threshold applies
    /// again.
    pub const MOTION_STOPPED_DURATION_THRESHOLD: Duration = Duration::from_millis(50);
    /// A move this large breaks the threshold in one go, unshortened.
    pub const BIG_THRESHOLD_BREAK_DISTANCE: f64 = 24.0;

    pub(crate) fn new(
        details: DragStartDetails,
        carried_velocity: f64,
        motion_start_distance_threshold: Option<f64>,
    ) -> Self {
        let threshold = motion_start_distance_threshold.filter(|t| t.is_finite() && *t > 0.0);
        let carried_velocity = if carried_velocity.is_finite() {
            carried_velocity
        } else {
            0.0
        };
        Self {
            carried_velocity,
            motion_start_distance_threshold: threshold,
            last_non_stationary_timestamp: details.source_time_stamp,
            retain_momentum: carried_velocity != 0.0,
            offset_since_last_stop: threshold.map(|_| 0.0),
            last_details: LastDragDetails::Start(details),
        }
    }

    /// The velocity carried over from the interrupted motion.
    pub const fn carried_velocity(&self) -> f64 {
        self.carried_velocity
    }

    /// Whether the carried momentum will still be added on release.
    pub const fn retains_momentum(&self) -> bool {
        self.retain_momentum
    }

    /// The last event seen.
    pub const fn last_details(&self) -> LastDragDetails {
        self.last_details
    }

    /// `timestamp - last > threshold`, where a missing `last` counts as long
    /// ago and a negative difference as not.
    fn elapsed_more_than(&self, timestamp: Duration, threshold: Duration) -> bool {
        match self.last_non_stationary_timestamp {
            None => true,
            Some(last) => timestamp.checked_sub(last).is_some_and(|d| d > threshold),
        }
    }

    /// Records an update and returns the offset to apply (before reversing
    /// for the axis direction). Flutter's `update` up to `applyUserOffset`.
    pub(crate) fn update(&mut self, details: DragUpdateDetails) -> f64 {
        self.last_details = LastDragDetails::Update(details);
        let offset = details.primary_delta;
        if offset != 0.0 {
            self.last_non_stationary_timestamp = details.source_time_stamp;
        }
        self.maybe_lose_momentum(offset, details.source_time_stamp);
        self.adjust_for_scroll_start_threshold(offset, details.source_time_stamp)
    }

    fn maybe_lose_momentum(&mut self, offset: f64, timestamp: Option<Duration>) {
        if self.retain_momentum
            && offset == 0.0
            && timestamp.is_none_or(|ts| {
                self.elapsed_more_than(ts, Self::MOMENTUM_RETAIN_STATIONARY_DURATION_THRESHOLD)
            })
        {
            self.retain_momentum = false;
        }
    }

    fn adjust_for_scroll_start_threshold(&mut self, offset: f64, timestamp: Option<Duration>) -> f64 {
        let Some(timestamp) = timestamp else {
            return offset;
        };
        if offset == 0.0 {
            if self.motion_start_distance_threshold.is_some()
                && self.offset_since_last_stop.is_none()
                && self.elapsed_more_than(timestamp, Self::MOTION_STOPPED_DURATION_THRESHOLD)
            {
                // Stopped long enough: the next motion has to break the
                // threshold again.
                self.offset_since_last_stop = Some(0.0);
            }
            return 0.0;
        }
        let (Some(accumulated), Some(threshold)) =
            (self.offset_since_last_stop, self.motion_start_distance_threshold)
        else {
            return offset;
        };
        let accumulated = accumulated + offset;
        if accumulated.abs() > threshold {
            self.offset_since_last_stop = None;
            if offset.abs() > Self::BIG_THRESHOLD_BREAK_DISTANCE {
                offset
            } else {
                (threshold / 3.0).min(offset.abs()) * sign(offset)
            }
        } else {
            self.offset_since_last_stop = Some(accumulated);
            0.0
        }
    }

    /// Records the release and returns the scroll velocity to fling with.
    /// Flutter's `end` up to `goBallistic`.
    pub(crate) fn end(&mut self, details: DragEndDetails, reversed: bool) -> f64 {
        let mut velocity = -details.primary_velocity;
        if reversed {
            velocity = -velocity;
        }
        self.last_details = LastDragDetails::End(details);
        if self.retain_momentum {
            let same_direction = sign(velocity) == sign(self.carried_velocity);
            let not_much_less = velocity.abs()
                > self.carried_velocity.abs() * Self::MOMENTUM_RETAIN_VELOCITY_THRESHOLD_FACTOR;
            if same_direction && not_much_less {
                velocity += self.carried_velocity;
            }
        }
        velocity
    }
}
