//! The scroll position state machine, ported from Flutter's
//! `scroll_position.dart` and `scroll_position_with_single_context.dart`,
//! with the drag handling of `scroll_activity.dart` and the input checks of
//! `Scrollable` folded in.

use std::time::Duration;

use molt_animation::Curve;
use molt_core::Axis;

use crate::activity::{
    BallisticActivity, DrivenActivity, LastDragDetails, ScrollActivity, ScrollDragController,
};
use crate::metrics::{AxisDirection, FixedScrollMetrics, ScrollMetrics};
use crate::notification::{
    DragEndDetails, DragStartDetails, DragUpdateDetails, ScrollDirection, ScrollNotification,
};
use crate::physics::ScrollPhysics;
use crate::util::{PRECISION_ERROR_TOLERANCE, clamp_double, near_equal};

/// How [`ScrollPosition::ensure_visible`] aligns its target. Flutter's
/// `ScrollPositionAlignmentPolicy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollPositionAlignmentPolicy {
    /// Use the given alignment.
    #[default]
    Explicit,
    /// Scroll only if needed, so the target's end is visible.
    KeepVisibleAtEnd,
    /// Scroll only if needed, so the target's start is visible.
    KeepVisibleAtStart,
}

/// The scroll offset that puts a target at `alignment` in the viewport:
/// 0 aligns the target's leading edge with the viewport's, 1 its trailing
/// edge with the viewport's, 0.5 centers it. `target_leading` is the target's
/// leading edge in scroll offset coordinates (its distance from the start of
/// the content). The core of Flutter's `RenderViewport.getOffsetToReveal`.
pub fn offset_to_reveal(
    target_leading: f64,
    target_extent: f64,
    viewport_dimension: f64,
    alignment: f64,
) -> f64 {
    target_leading - (viewport_dimension - target_extent) * alignment
}

/// A scroll position: the offset, the range, the current activity and the
/// queued notifications. Flutter's `ScrollPositionWithSingleContext`.
///
/// # Time
///
/// The position never reads a clock. Each ballistic or driven activity has
/// its own clock that starts at zero when the activity begins. The owner
/// calls [`tick`](Self::tick) once per frame with the time elapsed since the
/// previous tick; the clock advances by that amount, then the position
/// samples the motion. Durations are integer microseconds, so a run of ticks
/// adds up exactly and replays bit for bit.
///
/// Flutter's ticker samples time zero on the first frame after an activity
/// starts. Passing [`Duration::ZERO`] to the first tick after a call that
/// starts an activity reproduces that; passing the real time since the event
/// is slightly more accurate.
///
/// # Notifications
///
/// Mutating calls queue [`ScrollNotification`]s in Flutter's dispatch order.
/// Drain them with [`take_notifications`](Self::take_notifications), usually
/// once per event or frame.
///
/// # Input coordinates
///
/// [`drag_update`](Self::drag_update), [`drag_end`](Self::drag_end) and
/// [`pointer_scroll`](Self::pointer_scroll) take values in pointer
/// coordinates along the scroll axis (positive down or right), as gesture
/// recognizers and pointer events report them. The position converts them
/// for the axis direction.
///
/// # Bad input
///
/// NaN or infinite values never reach `pixels`. Calls with them are ignored,
/// velocities are clamped to the physics' fling limit, and reversed ranges
/// are treated as empty.
#[derive(Debug)]
pub struct ScrollPosition {
    physics: Box<dyn ScrollPhysics>,
    pixels: f64,
    min_scroll_extent: Option<f64>,
    max_scroll_extent: Option<f64>,
    viewport_dimension: Option<f64>,
    axis_direction: AxisDirection,
    device_pixel_ratio: f64,
    activity: ScrollActivity,
    user_scroll_direction: ScrollDirection,
    held_previous_velocity: f64,
    have_dimensions: bool,
    did_change_viewport_dimension_or_receive_correction: bool,
    pending_dimensions: bool,
    last_metrics: Option<FixedScrollMetrics>,
    last_axis: Option<Axis>,
    notifications: Vec<ScrollNotification>,
}

impl ScrollPosition {
    /// A position at `initial_pixels` (NaN or infinite means 0), idle, with no
    /// dimensions yet.
    pub fn new<P: ScrollPhysics + 'static>(
        physics: P,
        initial_pixels: f64,
        axis_direction: AxisDirection,
    ) -> Self {
        Self::with_boxed_physics(Box::new(physics), initial_pixels, axis_direction)
    }

    /// Like [`new`](Self::new) with boxed physics.
    pub fn with_boxed_physics(
        physics: Box<dyn ScrollPhysics>,
        initial_pixels: f64,
        axis_direction: AxisDirection,
    ) -> Self {
        Self {
            physics,
            pixels: if initial_pixels.is_finite() {
                initial_pixels
            } else {
                0.0
            },
            min_scroll_extent: None,
            max_scroll_extent: None,
            viewport_dimension: None,
            axis_direction,
            device_pixel_ratio: 1.0,
            activity: ScrollActivity::Idle,
            user_scroll_direction: ScrollDirection::Idle,
            held_previous_velocity: 0.0,
            have_dimensions: false,
            did_change_viewport_dimension_or_receive_correction: true,
            pending_dimensions: false,
            last_metrics: None,
            last_axis: None,
            notifications: Vec::new(),
        }
    }

    // ---------------------------------------------------------------- getters

    /// The physics.
    pub fn physics(&self) -> &dyn ScrollPhysics {
        &*self.physics
    }

    /// The current activity.
    pub const fn activity(&self) -> &ScrollActivity {
        &self.activity
    }

    /// The user scroll direction.
    pub const fn user_scroll_direction(&self) -> ScrollDirection {
        self.user_scroll_direction
    }

    /// Whether the content range is known.
    pub const fn has_content_dimensions(&self) -> bool {
        self.min_scroll_extent.is_some() && self.max_scroll_extent.is_some()
    }

    /// Whether the viewport dimension is known.
    pub const fn has_viewport_dimension(&self) -> bool {
        self.viewport_dimension.is_some()
    }

    /// Whether `apply_content_dimensions` has accepted dimensions once.
    pub const fn have_dimensions(&self) -> bool {
        self.have_dimensions
    }

    /// Whether the activity is a drag, ballistic or driven motion.
    pub const fn is_scrolling(&self) -> bool {
        self.activity.is_scrolling()
    }

    /// Whether the activity needs [`tick`](Self::tick) calls.
    pub const fn is_animating(&self) -> bool {
        matches!(
            self.activity,
            ScrollActivity::Ballistic(_) | ScrollActivity::Driven(_)
        )
    }

    /// Velocity of the current motion, pixels per second.
    pub const fn activity_velocity(&self) -> f64 {
        self.activity.velocity()
    }

    /// Whether the content should ignore pointer events: true while a motion
    /// that the user did not start by touching the content is running in
    /// range. Flutter's `shouldIgnorePointer`.
    pub fn should_ignore_pointer(&self) -> bool {
        !self.out_of_range() && self.activity.should_ignore_pointer()
    }

    /// Whether the widget layer should accept drags and wheel scrolls.
    /// Flutter's `setCanDrag(physics.shouldAcceptUserOffset(this))`.
    pub fn can_drag(&self) -> bool {
        self.have_dimensions && self.physics.should_accept_user_offset(&self.metrics())
    }

    /// The current metrics.
    pub fn metrics(&self) -> FixedScrollMetrics {
        self.to_fixed()
    }

    /// Removes and returns the queued notifications, oldest first.
    pub fn take_notifications(&mut self) -> Vec<ScrollNotification> {
        std::mem::take(&mut self.notifications)
    }

    /// The queued notifications, oldest first.
    pub fn notifications(&self) -> &[ScrollNotification] {
        &self.notifications
    }

    // ---------------------------------------------------------- configuration

    /// Replaces the physics. A running ballistic motion restarts under the
    /// new physics at its current velocity.
    pub fn set_physics<P: ScrollPhysics + 'static>(&mut self, physics: P) {
        self.set_boxed_physics(Box::new(physics));
    }

    /// Like [`set_physics`](Self::set_physics) with boxed physics.
    pub fn set_boxed_physics(&mut self, physics: Box<dyn ScrollPhysics>) {
        self.physics = physics;
        if let ScrollActivity::Ballistic(b) = &self.activity {
            let velocity = b.velocity;
            self.go_ballistic(velocity);
        }
    }

    /// Changes the axis direction. Takes effect at the next
    /// `apply_content_dimensions`, as in Flutter.
    pub fn set_axis_direction(&mut self, axis_direction: AxisDirection) {
        self.axis_direction = axis_direction;
    }

    /// Sets the device pixel ratio, which scales the physics tolerance.
    /// Values that are not positive and finite mean 1.
    pub fn set_device_pixel_ratio(&mut self, device_pixel_ratio: f64) {
        self.device_pixel_ratio = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0.0 {
            device_pixel_ratio
        } else {
            1.0
        };
    }

    // ----------------------------------------------------------------- layout

    /// Called by the viewport during layout with its main-axis extent.
    /// Always returns true, as in Flutter. NaN or infinite values are ignored,
    /// negative ones count as 0.
    pub fn apply_viewport_dimension(&mut self, viewport_dimension: f64) -> bool {
        if !viewport_dimension.is_finite() {
            return true;
        }
        let viewport_dimension = viewport_dimension.max(0.0);
        if self.viewport_dimension != Some(viewport_dimension) {
            self.viewport_dimension = Some(viewport_dimension);
            self.did_change_viewport_dimension_or_receive_correction = true;
        }
        true
    }

    /// Called by the viewport during layout with the scroll range.
    ///
    /// Returns true when the dimensions are accepted as they are, and false
    /// when the physics moved `pixels` to fit them: then the viewport must lay
    /// out again with the new `pixels` and call this again. Same meaning as
    /// Flutter's return value.
    ///
    /// Bad input is repaired: NaN `min` means 0, NaN `max` means `min`, and a
    /// `max` below `min` means `min`. Infinite `max` is allowed.
    pub fn apply_content_dimensions(&mut self, min_scroll_extent: f64, max_scroll_extent: f64) -> bool {
        let min = if min_scroll_extent.is_nan() || min_scroll_extent == f64::INFINITY {
            0.0
        } else {
            min_scroll_extent
        };
        let max = if max_scroll_extent.is_nan() || max_scroll_extent < min {
            min
        } else {
            max_scroll_extent
        };
        let tolerance = molt_animation::Tolerance::DEFAULT.distance;
        let changed = |old: Option<f64>, new: f64| old.is_none_or(|old| !near_equal(old, new, tolerance));
        let axis = self.axis_direction.axis();
        if changed(self.min_scroll_extent, min)
            || changed(self.max_scroll_extent, max)
            || self.did_change_viewport_dimension_or_receive_correction
            || self.last_axis != Some(axis)
        {
            self.min_scroll_extent = Some(min);
            self.max_scroll_extent = Some(max);
            self.last_axis = Some(axis);
            let current = self.metrics();
            self.did_change_viewport_dimension_or_receive_correction = false;
            self.pending_dimensions = true;
            if self.have_dimensions
                && let Some(last) = self.last_metrics
                && !self.correct_for_new_dimensions(&last, &current)
            {
                return false;
            }
            self.have_dimensions = true;
        }
        if self.pending_dimensions {
            self.apply_new_dimensions();
            self.pending_dimensions = false;
        }
        if self.is_metrics_changed() {
            let metrics = self.metrics();
            self.notifications
                .push(ScrollNotification::ScrollMetricsChanged { metrics });
            self.last_metrics = Some(metrics);
        }
        true
    }

    fn is_metrics_changed(&self) -> bool {
        let current = self.metrics();
        self.last_metrics.is_none_or(|last| {
            !(current.extent_before() == last.extent_before()
                && current.extent_inside() == last.extent_inside()
                && current.extent_after() == last.extent_after()
                && current.axis_direction == last.axis_direction)
        })
    }

    fn correct_for_new_dimensions(&mut self, old: &FixedScrollMetrics, new: &FixedScrollMetrics) -> bool {
        let new_pixels = self.physics.adjust_position_for_new_dimensions(
            old,
            new,
            self.activity.is_scrolling(),
            self.activity.velocity(),
        );
        if new_pixels.is_finite() && new_pixels != self.pixels {
            self.correct_pixels(new_pixels);
            return false;
        }
        true
    }

    fn apply_new_dimensions(&mut self) {
        match &self.activity {
            ScrollActivity::Idle => self.go_ballistic(0.0),
            ScrollActivity::Ballistic(b) => {
                let velocity = b.velocity;
                self.go_ballistic(velocity);
            }
            ScrollActivity::Hold | ScrollActivity::Drag(_) | ScrollActivity::Driven(_) => {}
        }
    }

    /// Sets `pixels` without notifications or physics, for use during
    /// layout. Non-finite values are ignored.
    pub fn correct_pixels(&mut self, value: f64) {
        if value.is_finite() {
            self.pixels = value;
        }
    }

    /// Adds `correction` to `pixels` during layout, and makes the next
    /// `apply_content_dimensions` re-run its checks. Non-finite corrections
    /// are ignored.
    pub fn correct_by(&mut self, correction: f64) {
        let new = self.pixels + correction;
        if new.is_finite() {
            self.pixels = new;
            self.did_change_viewport_dimension_or_receive_correction = true;
        }
    }

    // ------------------------------------------------------- programmatic API

    /// Jumps to `value` with no animation, then settles (a value out of range
    /// springs back under the physics). Non-finite values are ignored.
    pub fn jump_to(&mut self, value: f64) {
        if !value.is_finite() {
            return;
        }
        self.go_idle();
        if self.pixels != value {
            let old = self.pixels;
            self.force_pixels(value);
            self.did_start_scroll();
            self.did_update_scroll_position_by(self.pixels - old);
            self.did_end_scroll();
        }
        self.go_ballistic(0.0);
    }

    /// Animates to `to` over `duration` along `curve`. A target within the
    /// physics' distance tolerance, or a zero duration, jumps instead.
    /// Non-finite targets are ignored.
    pub fn animate_to<C: Curve + 'static>(&mut self, to: f64, duration: Duration, curve: C) {
        self.animate_to_boxed(to, duration, Box::new(curve));
    }

    /// Like [`animate_to`](Self::animate_to) with a boxed curve.
    pub fn animate_to_boxed(&mut self, to: f64, duration: Duration, curve: Box<dyn Curve>) {
        if !to.is_finite() {
            return;
        }
        let tolerance = self.physics.tolerance_for(&self.metrics());
        if near_equal(to, self.pixels, tolerance.distance) || duration.is_zero() {
            self.jump_to(to);
            return;
        }
        self.begin_activity(ScrollActivity::Driven(DrivenActivity::new(
            self.pixels,
            to,
            duration,
            curve,
        )));
    }

    /// Scrolls so a target spanning `target_extent` pixels from
    /// `target_leading` (in scroll offset coordinates) shows at `alignment`
    /// (see [`offset_to_reveal`]), clamped into range. Jumps when `duration`
    /// is zero, otherwise animates. Flutter's `ensureVisible`, minus the
    /// render object lookup.
    pub fn ensure_visible<C: Curve + 'static>(
        &mut self,
        target_leading: f64,
        target_extent: f64,
        alignment: f64,
        policy: ScrollPositionAlignmentPolicy,
        duration: Duration,
        curve: C,
    ) {
        if !(target_leading.is_finite() && target_extent.is_finite() && alignment.is_finite()) {
            return;
        }
        let viewport = self.viewport_dimension();
        let reveal = |alignment: f64| offset_to_reveal(target_leading, target_extent, viewport, alignment);
        let policy = if self.axis_direction.is_reversed() {
            match policy {
                ScrollPositionAlignmentPolicy::Explicit => ScrollPositionAlignmentPolicy::Explicit,
                ScrollPositionAlignmentPolicy::KeepVisibleAtEnd => {
                    ScrollPositionAlignmentPolicy::KeepVisibleAtStart
                }
                ScrollPositionAlignmentPolicy::KeepVisibleAtStart => {
                    ScrollPositionAlignmentPolicy::KeepVisibleAtEnd
                }
            }
        } else {
            policy
        };
        let (min, max) = (self.min_scroll_extent(), self.max_scroll_extent());
        let target = match policy {
            ScrollPositionAlignmentPolicy::Explicit => clamp_double(reveal(alignment), min, max),
            ScrollPositionAlignmentPolicy::KeepVisibleAtEnd => {
                clamp_double(reveal(1.0), min, max).max(self.pixels)
            }
            ScrollPositionAlignmentPolicy::KeepVisibleAtStart => {
                clamp_double(reveal(0.0), min, max).min(self.pixels)
            }
        };
        if target == self.pixels || !target.is_finite() {
            return;
        }
        if duration.is_zero() {
            self.jump_to(target);
        } else {
            self.animate_to(target, duration, curve);
        }
    }

    // ------------------------------------------------------------------ input

    /// A pointer went down on the scrollable: stop any motion and remember its
    /// velocity for momentum carry. Flutter's `hold`.
    pub fn hold(&mut self) {
        let previous_velocity = self.activity.velocity();
        self.begin_activity(ScrollActivity::Hold);
        self.held_previous_velocity = previous_velocity;
    }

    /// The pointer went up without dragging. Flutter's
    /// `ScrollHoldController.cancel`. Ignored unless holding.
    pub fn cancel_hold(&mut self) {
        if matches!(self.activity, ScrollActivity::Hold) {
            self.go_ballistic(0.0);
        }
    }

    /// A drag started. Ignored when [`can_drag`](Self::can_drag) is false,
    /// because Flutter's `Scrollable` registers no drag recognizer then.
    pub fn drag_start(&mut self, source_time_stamp: Option<Duration>) {
        if !self.can_drag() {
            return;
        }
        let carried = self.physics.carried_momentum(self.held_previous_velocity);
        let controller = ScrollDragController::new(
            DragStartDetails { source_time_stamp },
            carried,
            self.physics.drag_start_distance_motion_threshold(),
        );
        self.begin_activity(ScrollActivity::Drag(controller));
    }

    /// The drag moved by `primary_delta` along the axis, in pointer
    /// coordinates. Ignored unless dragging or when the delta is not finite.
    pub fn drag_update(&mut self, primary_delta: f64, source_time_stamp: Option<Duration>) {
        if !primary_delta.is_finite() {
            return;
        }
        let ScrollActivity::Drag(controller) = &mut self.activity else {
            return;
        };
        let mut offset = controller.update(DragUpdateDetails {
            primary_delta,
            source_time_stamp,
        });
        if offset == 0.0 {
            return;
        }
        if self.axis_direction.is_reversed() {
            offset = -offset;
        }
        self.apply_user_offset(offset);
    }

    /// The drag ended with `primary_velocity` along the axis, in pointer
    /// coordinates. NaN counts as 0 and infinities as the physics' maximum
    /// fling velocity. Ignored unless dragging.
    pub fn drag_end(&mut self, primary_velocity: f64) {
        let primary_velocity = self.sanitize_velocity(primary_velocity);
        let reversed = self.axis_direction.is_reversed();
        let ScrollActivity::Drag(controller) = &mut self.activity else {
            return;
        };
        let velocity = controller.end(DragEndDetails { primary_velocity }, reversed);
        self.go_ballistic(velocity);
    }

    /// The drag was cancelled. Ignored unless dragging.
    pub fn drag_cancel(&mut self) {
        if matches!(self.activity, ScrollActivity::Drag(_)) {
            self.go_ballistic(0.0);
        }
    }

    /// A mouse wheel or similar scrolled by `delta` along the axis, in pointer
    /// coordinates (positive scrolls down or right). Clamped into range.
    /// Ignored when [`can_drag`](Self::can_drag) is false or the delta is not
    /// finite. Flutter's `pointerScroll` with `Scrollable`'s checks and axis
    /// flip.
    pub fn pointer_scroll(&mut self, delta: f64) {
        if !delta.is_finite() || !self.can_drag() {
            return;
        }
        let delta = if self.axis_direction.is_reversed() {
            -delta
        } else {
            delta
        };
        if delta == 0.0 {
            self.go_ballistic(0.0);
            return;
        }
        let target = (self.pixels + delta)
            .max(self.min_scroll_extent())
            .min(self.max_scroll_extent());
        if target != self.pixels && target.is_finite() {
            self.go_idle();
            self.update_user_scroll_direction(if -delta > 0.0 {
                ScrollDirection::Forward
            } else {
                ScrollDirection::Reverse
            });
            let old = self.pixels;
            self.force_pixels(target);
            self.did_start_scroll();
            self.did_update_scroll_position_by(self.pixels - old);
            self.did_end_scroll();
            self.go_ballistic(0.0);
        }
    }

    // ----------------------------------------------------------- transitions

    /// Starts the physics' ballistic motion at `velocity` (pixels per second,
    /// positive when pixels increase), or goes idle when the physics has none.
    pub fn go_ballistic(&mut self, velocity: f64) {
        let velocity = self.sanitize_velocity(velocity);
        if !self.have_dimensions {
            self.go_idle();
            return;
        }
        let ignore = self.should_ignore_pointer();
        match self
            .physics
            .create_ballistic_simulation(&self.metrics(), velocity)
        {
            Some(simulation) => {
                self.begin_activity(ScrollActivity::Ballistic(BallisticActivity::new(
                    simulation, ignore,
                )));
            }
            None => self.go_idle(),
        }
    }

    /// Stops and goes idle.
    pub fn go_idle(&mut self) {
        self.begin_activity(ScrollActivity::Idle);
    }

    /// Advances the running motion by `dt` and moves to its new value.
    /// Returns whether a motion is still running (call again next frame).
    pub fn tick(&mut self, dt: Duration) -> bool {
        let (value, done) = match &mut self.activity {
            ScrollActivity::Ballistic(b) => b.advance(dt),
            ScrollActivity::Driven(d) => d.advance(dt),
            ScrollActivity::Idle | ScrollActivity::Hold | ScrollActivity::Drag(_) => return false,
        };
        if !value.is_finite() {
            self.go_idle();
            return false;
        }
        // Flutter's `applyMoveTo`: a refused move ends the motion.
        if self.set_pixels(value).abs() >= PRECISION_ERROR_TOLERANCE {
            self.go_idle();
            return self.is_animating();
        }
        if done {
            // A finished controller reports velocity 0, so both ballistic and
            // driven motions settle from rest.
            let velocity = self.activity.velocity();
            self.go_ballistic(velocity);
        }
        self.is_animating()
    }

    // --------------------------------------------------------------- internals

    fn sanitize_velocity(&self, velocity: f64) -> f64 {
        if velocity.is_nan() {
            0.0
        } else if velocity.is_infinite() {
            let max = self.physics.max_fling_velocity();
            let max = if max.is_finite() { max.abs() } else { 0.0 };
            velocity.signum() * max
        } else {
            velocity
        }
    }

    fn apply_user_offset(&mut self, delta: f64) {
        self.update_user_scroll_direction(if delta > 0.0 {
            ScrollDirection::Forward
        } else {
            ScrollDirection::Reverse
        });
        let applied = self.physics.apply_physics_to_user_offset(&self.metrics(), delta);
        self.set_pixels(self.pixels - applied);
    }

    /// Flutter's `setPixels`: moves through the physics' boundary conditions
    /// and returns the overscroll.
    fn set_pixels(&mut self, new_pixels: f64) -> f64 {
        if !new_pixels.is_finite() || new_pixels == self.pixels {
            return 0.0;
        }
        let delta = new_pixels - self.pixels;
        let mut overscroll = self
            .physics
            .apply_boundary_conditions(&self.metrics(), new_pixels);
        if !overscroll.is_finite() {
            overscroll = 0.0;
        }
        // Flutter asserts the overscroll is no larger than the move.
        overscroll = clamp_double(overscroll, -delta.abs(), delta.abs());
        let old = self.pixels;
        self.pixels = new_pixels - overscroll;
        if self.pixels != old {
            self.did_update_scroll_position_by(self.pixels - old);
        }
        if overscroll.abs() > PRECISION_ERROR_TOLERANCE {
            self.did_overscroll_by(overscroll);
            return overscroll;
        }
        0.0
    }

    fn force_pixels(&mut self, value: f64) {
        self.pixels = value;
    }

    fn begin_activity(&mut self, new_activity: ScrollActivity) {
        self.held_previous_velocity = 0.0;
        let was_scrolling = self.activity.is_scrolling();
        if was_scrolling && !new_activity.is_scrolling() {
            self.did_end_scroll();
        }
        self.activity = new_activity;
        if !was_scrolling && self.activity.is_scrolling() {
            self.did_start_scroll();
        }
        if !self.activity.is_scrolling() {
            self.update_user_scroll_direction(ScrollDirection::Idle);
        }
    }

    fn update_user_scroll_direction(&mut self, direction: ScrollDirection) {
        if self.user_scroll_direction == direction {
            return;
        }
        self.user_scroll_direction = direction;
        let metrics = self.metrics();
        self.notifications
            .push(ScrollNotification::UserScroll { metrics, direction });
    }

    fn last_drag_details(&self) -> Option<LastDragDetails> {
        match &self.activity {
            ScrollActivity::Drag(c) => Some(c.last_details()),
            _ => None,
        }
    }

    fn did_start_scroll(&mut self) {
        let drag_details = match self.last_drag_details() {
            Some(LastDragDetails::Start(d)) => Some(d),
            _ => None,
        };
        let metrics = self.metrics();
        self.notifications.push(ScrollNotification::ScrollStart {
            metrics,
            drag_details,
        });
    }

    fn did_update_scroll_position_by(&mut self, scroll_delta: f64) {
        let drag_details = match self.last_drag_details() {
            Some(LastDragDetails::Update(d)) => Some(d),
            _ => None,
        };
        let metrics = self.metrics();
        self.notifications.push(ScrollNotification::ScrollUpdate {
            metrics,
            scroll_delta,
            drag_details,
        });
    }

    fn did_overscroll_by(&mut self, overscroll: f64) {
        let drag_details = match self.last_drag_details() {
            Some(LastDragDetails::Update(d)) => Some(d),
            _ => None,
        };
        let metrics = self.metrics();
        let velocity = self.activity.velocity();
        self.notifications.push(ScrollNotification::Overscroll {
            metrics,
            overscroll,
            velocity,
            drag_details,
        });
    }

    fn did_end_scroll(&mut self) {
        let drag_details = match self.last_drag_details() {
            Some(LastDragDetails::End(d)) => Some(d),
            _ => None,
        };
        let metrics = self.metrics();
        self.notifications.push(ScrollNotification::ScrollEnd {
            metrics,
            drag_details,
        });
    }
}

impl ScrollMetrics for ScrollPosition {
    /// 0 until the content dimensions are known.
    fn min_scroll_extent(&self) -> f64 {
        self.min_scroll_extent.unwrap_or(0.0)
    }

    /// 0 until the content dimensions are known.
    fn max_scroll_extent(&self) -> f64 {
        self.max_scroll_extent.unwrap_or(0.0)
    }

    fn pixels(&self) -> f64 {
        self.pixels
    }

    /// 0 until the viewport dimension is known.
    fn viewport_dimension(&self) -> f64 {
        self.viewport_dimension.unwrap_or(0.0)
    }

    fn axis_direction(&self) -> AxisDirection {
        self.axis_direction
    }

    fn device_pixel_ratio(&self) -> f64 {
        self.device_pixel_ratio
    }
}
