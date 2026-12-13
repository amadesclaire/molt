//! Drags along one axis or both, ported from `DragGestureRecognizer`,
//! `VerticalDragGestureRecognizer`, `HorizontalDragGestureRecognizer` and
//! `PanGestureRecognizer` in Flutter's `gestures/monodrag.dart`.

use std::collections::HashMap;
use std::fmt::Debug;
use std::marker::PhantomData;
use std::time::Duration;

use molt_core::Offset;

use crate::arena::GestureDisposition;
use crate::constants::{
    DeviceGestureSettings, MAX_FLING_VELOCITY, MIN_FLING_VELOCITY, compute_hit_slop, compute_pan_slop,
};
use crate::details::{DragDownDetails, DragEndDetails, DragStartDetails, DragUpdateDetails, GestureEvent};
use crate::events::{
    OffsetPair, PointerButtons, PointerDeviceKind, PointerEvent, PointerEventKind, PointerId,
    transform_delta_via_positions,
};
use crate::recognizer::{
    DragStartBehavior, GestureRecognizer, OneSequence, OneSequenceState, RecognizerCx, RecognizerSettings,
    accept_primary_button_only, dispose_one_sequence, resolve_pointer, start_tracking_pointer,
    stop_tracking_pointer,
};
use crate::velocity_tracker::{Velocity, VelocityEstimate, VelocityTracker};

/// How a drag combines the movement of several pointers. Flutter's
/// `MultitouchDragStrategy`.
///
/// Flutter's `averageBoundaryPointers` is not ported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MultitouchDragStrategy {
    /// Only the latest accepted pointer moves the drag; when it goes up, the
    /// first remaining accepted pointer takes over.
    #[default]
    LatestPointer,
    /// Every pointer's movement adds up.
    SumAllPointers,
}

/// The axis-specific parts of a drag: Flutter's abstract members of
/// `DragGestureRecognizer`. Implemented by [`VerticalAxis`],
/// [`HorizontalAxis`] and [`PanAxis`].
pub trait DragAxis: Debug + Default + 'static {
    /// Whether the movement is long enough to accept the drag.
    fn has_sufficient_global_distance_to_accept(
        global_distance_moved: f64,
        kind: PointerDeviceKind,
        settings: Option<DeviceGestureSettings>,
    ) -> bool;

    /// The part of a delta this drag reports.
    fn delta_for_details(delta: Offset) -> Offset;

    /// The delta along the axis, `None` for a pan.
    fn primary_value(value: Offset) -> Option<f64>;

    /// Whether the end of the drag is a fling.
    fn is_fling_gesture(estimate: &VelocityEstimate, kind: PointerDeviceKind, config: &FlingConfig) -> bool;

    /// The end details of a fling, or `None` when it is not one.
    fn consider_fling(
        estimate: &VelocityEstimate,
        kind: PointerDeviceKind,
        config: &FlingConfig,
        final_position: OffsetPair,
    ) -> Option<DragEndDetails>;
}

/// Fling thresholds of a drag. `None` uses Flutter's defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlingConfig {
    /// Minimum distance; default the hit slop of the device.
    pub min_fling_distance: Option<f64>,
    /// Minimum velocity; default [`MIN_FLING_VELOCITY`].
    pub min_fling_velocity: Option<f64>,
    /// Maximum velocity; default [`MAX_FLING_VELOCITY`].
    pub max_fling_velocity: Option<f64>,
    /// Device-specific slops, for the default minimum distance.
    pub gesture_settings: Option<DeviceGestureSettings>,
}

impl FlingConfig {
    fn min_velocity(&self) -> f64 {
        self.min_fling_velocity.unwrap_or(MIN_FLING_VELOCITY)
    }

    fn max_velocity(&self) -> f64 {
        self.max_fling_velocity.unwrap_or(MAX_FLING_VELOCITY)
    }

    fn min_distance(&self, kind: PointerDeviceKind) -> f64 {
        self.min_fling_distance
            .unwrap_or_else(|| compute_hit_slop(kind, self.gesture_settings))
    }
}

/// Vertical drags. Flutter's `VerticalDragGestureRecognizer` overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VerticalAxis;

/// Horizontal drags. Flutter's `HorizontalDragGestureRecognizer` overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HorizontalAxis;

/// Drags in any direction. Flutter's `PanGestureRecognizer` overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanAxis;

fn one_axis_fling(
    estimate: &VelocityEstimate,
    kind: PointerDeviceKind,
    config: &FlingConfig,
    final_position: OffsetPair,
    along: fn(Offset) -> f64,
    make: fn(f64) -> Offset,
) -> Option<DragEndDetails> {
    let is_fling = along(estimate.pixels_per_second).abs() > config.min_velocity()
        && along(estimate.offset).abs() > config.min_distance(kind);
    if !is_fling {
        return None;
    }
    let max = config.max_velocity();
    let v = along(estimate.pixels_per_second).clamp(-max, max);
    Some(DragEndDetails {
        velocity: Velocity::new(make(v)),
        primary_velocity: Some(v),
        global_position: final_position.global,
        local_position: final_position.local,
    })
}

impl DragAxis for VerticalAxis {
    fn has_sufficient_global_distance_to_accept(
        global_distance_moved: f64,
        kind: PointerDeviceKind,
        settings: Option<DeviceGestureSettings>,
    ) -> bool {
        global_distance_moved.abs() > compute_hit_slop(kind, settings)
    }

    fn delta_for_details(delta: Offset) -> Offset {
        Offset::new(0.0, delta.dy)
    }

    fn primary_value(value: Offset) -> Option<f64> {
        Some(value.dy)
    }

    fn is_fling_gesture(estimate: &VelocityEstimate, kind: PointerDeviceKind, config: &FlingConfig) -> bool {
        estimate.pixels_per_second.dy.abs() > config.min_velocity()
            && estimate.offset.dy.abs() > config.min_distance(kind)
    }

    fn consider_fling(
        estimate: &VelocityEstimate,
        kind: PointerDeviceKind,
        config: &FlingConfig,
        final_position: OffsetPair,
    ) -> Option<DragEndDetails> {
        one_axis_fling(estimate, kind, config, final_position, |o| o.dy, |v| Offset::new(0.0, v))
    }
}

impl DragAxis for HorizontalAxis {
    fn has_sufficient_global_distance_to_accept(
        global_distance_moved: f64,
        kind: PointerDeviceKind,
        settings: Option<DeviceGestureSettings>,
    ) -> bool {
        global_distance_moved.abs() > compute_hit_slop(kind, settings)
    }

    fn delta_for_details(delta: Offset) -> Offset {
        Offset::new(delta.dx, 0.0)
    }

    fn primary_value(value: Offset) -> Option<f64> {
        Some(value.dx)
    }

    fn is_fling_gesture(estimate: &VelocityEstimate, kind: PointerDeviceKind, config: &FlingConfig) -> bool {
        estimate.pixels_per_second.dx.abs() > config.min_velocity()
            && estimate.offset.dx.abs() > config.min_distance(kind)
    }

    fn consider_fling(
        estimate: &VelocityEstimate,
        kind: PointerDeviceKind,
        config: &FlingConfig,
        final_position: OffsetPair,
    ) -> Option<DragEndDetails> {
        one_axis_fling(estimate, kind, config, final_position, |o| o.dx, |v| Offset::new(v, 0.0))
    }
}

impl DragAxis for PanAxis {
    fn has_sufficient_global_distance_to_accept(
        global_distance_moved: f64,
        kind: PointerDeviceKind,
        settings: Option<DeviceGestureSettings>,
    ) -> bool {
        global_distance_moved.abs() > compute_pan_slop(kind, settings)
    }

    fn delta_for_details(delta: Offset) -> Offset {
        delta
    }

    fn primary_value(_value: Offset) -> Option<f64> {
        None
    }

    fn is_fling_gesture(estimate: &VelocityEstimate, kind: PointerDeviceKind, config: &FlingConfig) -> bool {
        let min_velocity = config.min_velocity();
        let min_distance = config.min_distance(kind);
        estimate.pixels_per_second.distance_squared() > min_velocity * min_velocity
            && estimate.offset.distance_squared() > min_distance * min_distance
    }

    fn consider_fling(
        estimate: &VelocityEstimate,
        kind: PointerDeviceKind,
        config: &FlingConfig,
        final_position: OffsetPair,
    ) -> Option<DragEndDetails> {
        if !Self::is_fling_gesture(estimate, kind, config) {
            return None;
        }
        let velocity = Velocity::new(estimate.pixels_per_second)
            .clamp_magnitude(config.min_velocity(), config.max_velocity());
        Some(DragEndDetails {
            velocity,
            primary_velocity: None,
            global_position: final_position.global,
            local_position: final_position.local,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DragState {
    #[default]
    Ready,
    Possible,
    Accepted,
}

/// Dart's `double.sign`: -1, 0 or 1 (`f64::signum` gives 1 for +0).
fn dart_sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        value
    }
}

fn check_update(
    source_time_stamp: Option<Duration>,
    delta: Offset,
    primary_delta: Option<f64>,
    global_position: Offset,
    local_position: Offset,
    cx: &mut RecognizerCx<'_>,
) {
    cx.emit(GestureEvent::DragUpdate(DragUpdateDetails {
        source_time_stamp,
        delta,
        primary_delta,
        global_position,
        local_position,
    }));
}

/// Recognizes drags. Flutter's `DragGestureRecognizer`, generic over the
/// axis instead of subclassed. Use the aliases
/// [`VerticalDragGestureRecognizer`], [`HorizontalDragGestureRecognizer`]
/// and [`PanGestureRecognizer`].
///
/// Emits `DragDown` when a pointer goes down, `DragStart` once the drag wins
/// the arena (it claims the arena once the pointer moved past the slop along
/// its axis), `DragUpdate` for each move after that, and `DragEnd` with the
/// fling velocity when the last pointer goes up, or `DragCancel` when the
/// drag gives up before starting.
#[derive(Debug)]
pub struct DragGestureRecognizer<A: DragAxis> {
    /// Device and button filters. The default allows only the primary button.
    pub settings: RecognizerSettings,
    /// Where the drag reports its start. Default [`DragStartBehavior::Start`].
    pub drag_start_behavior: DragStartBehavior,
    /// How several pointers combine. Default [`MultitouchDragStrategy::LatestPointer`].
    pub multitouch_drag_strategy: MultitouchDragStrategy,
    /// Minimum distance of a fling; default the device's hit slop.
    pub min_fling_distance: Option<f64>,
    /// Minimum velocity of a fling; default [`MIN_FLING_VELOCITY`].
    pub min_fling_velocity: Option<f64>,
    /// Maximum velocity of a fling; default [`MAX_FLING_VELOCITY`].
    pub max_fling_velocity: Option<f64>,
    /// Start only once the slop is crossed, even after winning the arena by
    /// default. Flutter's `onlyAcceptDragOnThreshold`.
    pub only_accept_drag_on_threshold: bool,
    one_sequence: OneSequenceState,
    state: DragState,
    initial_position: OffsetPair,
    pending_drag_offset: OffsetPair,
    final_position: OffsetPair,
    last_pending_event_timestamp: Option<Duration>,
    initial_buttons: Option<PointerButtons>,
    last_transform: Option<molt_core::Affine>,
    global_distance_moved: f64,
    has_drag_threshold_been_met: bool,
    velocity_trackers: HashMap<PointerId, VelocityTracker>,
    accepted_active_pointers: Vec<PointerId>,
    active_pointer: Option<PointerId>,
    /// Time stamp of the last event handled, for the velocity estimate.
    last_event_time: Duration,
    axis: PhantomData<A>,
}

/// Recognizes vertical drags. Flutter's `VerticalDragGestureRecognizer`.
pub type VerticalDragGestureRecognizer = DragGestureRecognizer<VerticalAxis>;
/// Recognizes horizontal drags. Flutter's `HorizontalDragGestureRecognizer`.
pub type HorizontalDragGestureRecognizer = DragGestureRecognizer<HorizontalAxis>;
/// Recognizes drags in any direction. Flutter's `PanGestureRecognizer`.
pub type PanGestureRecognizer = DragGestureRecognizer<PanAxis>;

impl<A: DragAxis> Default for DragGestureRecognizer<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: DragAxis> DragGestureRecognizer<A> {
    /// A drag recognizer with Flutter's defaults.
    pub fn new() -> Self {
        Self {
            settings: RecognizerSettings::with_filter(accept_primary_button_only),
            drag_start_behavior: DragStartBehavior::Start,
            multitouch_drag_strategy: MultitouchDragStrategy::LatestPointer,
            min_fling_distance: None,
            min_fling_velocity: None,
            max_fling_velocity: None,
            only_accept_drag_on_threshold: false,
            one_sequence: OneSequenceState::default(),
            state: DragState::Ready,
            initial_position: OffsetPair::ZERO,
            pending_drag_offset: OffsetPair::ZERO,
            final_position: OffsetPair::ZERO,
            last_pending_event_timestamp: None,
            initial_buttons: None,
            last_transform: None,
            global_distance_moved: 0.0,
            has_drag_threshold_been_met: false,
            velocity_trackers: HashMap::new(),
            accepted_active_pointers: Vec::new(),
            active_pointer: None,
            last_event_time: Duration::ZERO,
            axis: PhantomData,
        }
    }

    /// The same recognizer with another start behavior.
    pub fn with_drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.drag_start_behavior = behavior;
        self
    }

    fn fling_config(&self) -> FlingConfig {
        FlingConfig {
            min_fling_distance: self.min_fling_distance,
            min_fling_velocity: self.min_fling_velocity,
            max_fling_velocity: self.max_fling_velocity,
            gesture_settings: self.settings.gesture_settings,
        }
    }

    fn is_pointer_allowed(&self, event: &PointerEvent) -> bool {
        if let Some(initial) = self.initial_buttons {
            // Several pointers can drag at once; they must use the same buttons.
            if event.buttons != initial {
                return false;
            }
        }
        self.settings.is_pointer_allowed(event)
    }

    /// The shared part of `addAllowedPointer` and `addAllowedPointerPanZoom`.
    fn add_pointer_common(&mut self, event: &PointerEvent, buttons: PointerButtons, cx: &mut RecognizerCx<'_>) {
        self.last_event_time = event.time_stamp;
        start_tracking_pointer(self, event.pointer, event.transform, cx);
        self.velocity_trackers
            .insert(event.pointer, VelocityTracker::new(event.device));
        match self.state {
            DragState::Ready => {
                self.state = DragState::Possible;
                self.initial_position = OffsetPair::from_event_position(event);
                self.final_position = self.initial_position;
                self.initial_buttons = Some(buttons);
                self.pending_drag_offset = OffsetPair::ZERO;
                self.global_distance_moved = 0.0;
                self.last_pending_event_timestamp = Some(event.time_stamp);
                self.last_transform = event.transform;
                self.check_down(cx);
            }
            DragState::Possible => {}
            DragState::Accepted => OneSequence::resolve(self, GestureDisposition::Accepted, cx),
        }
    }

    fn should_track_move_event(&self, pointer: PointerId) -> bool {
        match self.multitouch_drag_strategy {
            MultitouchDragStrategy::SumAllPointers => true,
            MultitouchDragStrategy::LatestPointer => self.active_pointer.is_none_or(|p| p == pointer),
        }
    }

    fn handle_move(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        let (delta, local_delta, position, local_position) = match event.kind {
            PointerEventKind::PanZoomUpdate {
                pan,
                pan_delta,
                local_pan,
                local_pan_delta,
                ..
            } => (
                pan_delta,
                local_pan_delta,
                event.position + pan,
                event.local_position + local_pan,
            ),
            _ => (event.delta, event.local_delta, event.position, event.local_position),
        };
        self.final_position = OffsetPair::new(local_position, position);
        // `_resolveLocalDeltaForMultitouch` is the identity for both strategies.
        let resolved_delta = local_delta;
        match self.state {
            DragState::Ready | DragState::Possible => {
                self.pending_drag_offset = self.pending_drag_offset + OffsetPair::new(local_delta, delta);
                self.last_pending_event_timestamp = Some(event.time_stamp);
                self.last_transform = event.transform;
                let moved_locally = A::delta_for_details(local_delta);
                let local_to_global = event.transform.and_then(molt_core::Affine::inverse);
                let moved_globally =
                    transform_delta_via_positions(local_to_global, local_position, moved_locally, None);
                self.global_distance_moved +=
                    moved_globally.distance() * dart_sign(A::primary_value(moved_locally).unwrap_or(1.0));
                if A::has_sufficient_global_distance_to_accept(
                    self.global_distance_moved,
                    event.device,
                    self.settings.gesture_settings,
                ) {
                    self.has_drag_threshold_been_met = true;
                    if self.accepted_active_pointers.contains(&event.pointer) {
                        self.check_drag(event.pointer, cx);
                    } else {
                        OneSequence::resolve(self, GestureDisposition::Accepted, cx);
                    }
                }
            }
            DragState::Accepted => {
                check_update(
                    Some(event.time_stamp),
                    A::delta_for_details(resolved_delta),
                    A::primary_value(resolved_delta),
                    position,
                    local_position,
                    cx,
                );
            }
        }
    }

    fn give_up_pointer(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        stop_tracking_pointer(self, pointer, cx);
        // A pointer that was never accepted is rejected: this recognizer is
        // no longer interested in winning its arena.
        if let Some(index) = self.accepted_active_pointers.iter().position(|&p| p == pointer) {
            self.accepted_active_pointers.remove(index);
        } else {
            resolve_pointer(self, pointer, GestureDisposition::Rejected, cx);
        }
        if self.active_pointer == Some(pointer) {
            self.active_pointer = self.accepted_active_pointers.first().copied();
        }
    }

    fn check_down(&mut self, cx: &mut RecognizerCx<'_>) {
        cx.emit(GestureEvent::DragDown(DragDownDetails {
            global_position: self.initial_position.global,
            local_position: self.initial_position.local,
        }));
    }

    fn check_drag(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        if self.state == DragState::Accepted {
            return;
        }
        self.state = DragState::Accepted;
        let delta = self.pending_drag_offset;
        let timestamp = self.last_pending_event_timestamp;
        let transform = self.last_transform;
        let local_update_delta = match self.drag_start_behavior {
            DragStartBehavior::Start => {
                self.initial_position = self.initial_position + delta;
                Offset::ZERO
            }
            DragStartBehavior::Down => A::delta_for_details(delta.local),
        };
        self.pending_drag_offset = OffsetPair::ZERO;
        self.last_pending_event_timestamp = None;
        self.last_transform = None;
        self.check_start(timestamp, pointer, cx);
        if local_update_delta != Offset::ZERO {
            let local_to_global = transform.and_then(molt_core::Affine::inverse);
            let corrected_local_position = self.initial_position.local + local_update_delta;
            let global_update_delta =
                transform_delta_via_positions(local_to_global, corrected_local_position, local_update_delta, None);
            let update_delta = OffsetPair::new(local_update_delta, global_update_delta);
            // Only adds the delta for the down behavior.
            let corrected_position = self.initial_position + update_delta;
            check_update(
                timestamp,
                local_update_delta,
                A::primary_value(local_update_delta),
                corrected_position.global,
                corrected_position.local,
                cx,
            );
        }
        // The acceptance may have come from a pointer down; then this is a no-op.
        OneSequence::resolve(self, GestureDisposition::Accepted, cx);
    }

    fn check_start(&mut self, timestamp: Option<Duration>, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        let kind = self.velocity_trackers.get(&pointer).map(|t| t.kind);
        cx.emit(GestureEvent::DragStart(DragStartDetails {
            source_time_stamp: timestamp,
            global_position: self.initial_position.global,
            local_position: self.initial_position.local,
            kind,
        }));
    }

    fn check_end(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        let details = self.velocity_trackers.get(&pointer).and_then(|tracker| {
            let estimate = tracker.velocity_estimate_at(self.last_event_time)?;
            A::consider_fling(&estimate, tracker.kind, &self.fling_config(), self.final_position)
        });
        let details = details.unwrap_or(DragEndDetails {
            velocity: Velocity::ZERO,
            primary_velocity: Some(0.0),
            global_position: self.final_position.global,
            local_position: self.final_position.local,
        });
        cx.emit(GestureEvent::DragEnd(details));
    }
}

impl<A: DragAxis> GestureRecognizer for DragGestureRecognizer<A> {
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.is_pointer_allowed(event) {
            self.add_pointer_common(event, event.buttons, cx);
        } else {
            OneSequence::resolve(self, GestureDisposition::Rejected, cx);
        }
    }

    fn add_pointer_pan_zoom(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.settings.is_pointer_pan_zoom_allowed(event) {
            self.add_pointer_common(event, PointerButtons::PRIMARY, cx);
        }
    }

    fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.state == DragState::Ready {
            return;
        }
        self.last_event_time = event.time_stamp;
        if !event.synthesized {
            let position = match event.kind {
                PointerEventKind::Down | PointerEventKind::Move => Some(event.local_position),
                PointerEventKind::PanZoomStart => Some(Offset::ZERO),
                PointerEventKind::PanZoomUpdate { pan, .. } => Some(pan),
                _ => None,
            };
            if let (Some(position), Some(tracker)) = (position, self.velocity_trackers.get_mut(&event.pointer)) {
                tracker.add_position(event.time_stamp, position);
            }
        }
        if event.kind == PointerEventKind::Move && Some(event.buttons) != self.initial_buttons {
            self.give_up_pointer(event.pointer, cx);
            return;
        }
        let is_move = matches!(
            event.kind,
            PointerEventKind::Move | PointerEventKind::PanZoomUpdate { .. }
        );
        if is_move && self.should_track_move_event(event.pointer) {
            self.handle_move(event, cx);
        }
        if event.is_end() {
            self.give_up_pointer(event.pointer, cx);
        }
    }

    fn accept_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        if !self.accepted_active_pointers.contains(&pointer) {
            self.accepted_active_pointers.push(pointer);
        }
        self.active_pointer = Some(pointer);
        if !self.only_accept_drag_on_threshold || self.has_drag_threshold_been_met {
            self.check_drag(pointer, cx);
        }
    }

    fn reject_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        self.give_up_pointer(pointer, cx);
    }

    fn dispose(&mut self, cx: &mut RecognizerCx<'_>) {
        dispose_one_sequence(self, cx);
    }
}

impl<A: DragAxis> OneSequence for DragGestureRecognizer<A> {
    fn one_sequence(&mut self) -> &mut OneSequenceState {
        &mut self.one_sequence
    }

    fn did_stop_tracking_last_pointer(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        match self.state {
            DragState::Ready => {}
            DragState::Possible => {
                OneSequence::resolve(self, GestureDisposition::Rejected, cx);
                cx.emit(GestureEvent::DragCancel);
            }
            DragState::Accepted => self.check_end(pointer, cx),
        }
        self.has_drag_threshold_been_met = false;
        self.velocity_trackers.clear();
        self.initial_buttons = None;
        self.state = DragState::Ready;
    }
}
