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
        one_axis_fling(
            estimate,
            kind,
            config,
            final_position,
            |o| o.dy,
            |v| Offset::new(0.0, v),
        )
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
        one_axis_fling(
            estimate,
            kind,
            config,
            final_position,
            |o| o.dx,
            |v| Offset::new(v, 0.0),
        )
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
    fn add_pointer_common(
        &mut self,
        event: &PointerEvent,
        buttons: PointerButtons,
        cx: &mut RecognizerCx<'_>,
    ) {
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
            _ => (
                event.delta,
                event.local_delta,
                event.position,
                event.local_position,
            ),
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
            let global_update_delta = transform_delta_via_positions(
                local_to_global,
                corrected_local_position,
                local_update_delta,
                None,
            );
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
            if let (Some(position), Some(tracker)) =
                (position, self.velocity_trackers.get_mut(&event.pointer))
            {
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

#[cfg(test)]
mod tests {
    use molt_core::{Affine, Offset};

    use super::*;
    use crate::test_util::{close, ms, names, of};
    use crate::{GestureEvents, GestureSystem, RecognizerId, TapGestureRecognizer, TestPointer};

    fn assert_clean(system: &GestureSystem) {
        assert!(system.arena().is_empty(), "arena leak: {:?}", system.arena());
        assert!(!system.has_routes());
        assert_eq!(system.next_deadline(), None);
    }

    fn tap_and_vertical(behavior: DragStartBehavior) -> (GestureSystem, RecognizerId, RecognizerId) {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(
            VerticalDragGestureRecognizer::new().with_drag_start_behavior(behavior),
        ));
        (system, tap, drag)
    }

    fn update(event: &GestureEvent) -> DragUpdateDetails {
        match event {
            GestureEvent::DragUpdate(d) => *d,
            other => panic!("expected drag update, got {other:?}"),
        }
    }

    fn end(events: &GestureEvents) -> DragEndDetails {
        match events.last().map(|(_, e)| *e) {
            Some(GestureEvent::DragEnd(d)) => d,
            other => panic!("expected drag end, got {other:?}"),
        }
    }

    /// Moves down by 10 px every 10 ms from `from` to `to` (inclusive), in ms.
    fn steady_moves(system: &mut GestureSystem, p: &mut TestPointer, from: u64, to: u64) -> GestureEvents {
        let mut out = Vec::new();
        let mut t = from;
        while t <= to {
            out.extend(system.pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(t))));
            t += 10;
        }
        out
    }

    #[test]
    fn small_move_then_up_is_a_tap() {
        let (mut system, tap, drag) = tap_and_vertical(DragStartBehavior::Start);
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.down(Offset::new(100.0, 100.0), ms(0)), &[tap, drag]);
        assert_eq!(names(&out), vec![(drag, "DragDown")]);
        assert!(
            system
                .pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(20)))
                .is_empty()
        );
        let out = system.pointer_event(&p.up(ms(40)));
        assert_eq!(
            names(&out),
            vec![
                (drag, "DragCancel"),
                (tap, "TapDown"),
                (tap, "TapUp"),
                (tap, "Tap")
            ]
        );
        assert_clean(&system);
    }

    #[test]
    fn moving_past_slop_is_a_drag_with_start_behavior() {
        let (mut system, tap, drag) = tap_and_vertical(DragStartBehavior::Start);
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::new(100.0, 100.0), ms(0)), &[tap, drag]);
        assert_eq!(names(&system.advance_time(ms(100))), vec![(tap, "TapDown")]);
        assert!(
            system
                .pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(110)))
                .is_empty()
        );
        let out = system.pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(120)));
        assert_eq!(names(&out), vec![(tap, "TapCancel"), (drag, "DragStart")]);
        assert_eq!(
            out[1].1,
            GestureEvent::DragStart(DragStartDetails {
                source_time_stamp: Some(ms(120)),
                global_position: Offset::new(100.0, 120.0),
                local_position: Offset::new(100.0, 120.0),
                kind: Some(PointerDeviceKind::Touch),
            })
        );
        let out = steady_moves(&mut system, &mut p, 130, 200);
        assert_eq!(out.len(), 8);
        for (i, (id, e)) in out.iter().enumerate() {
            assert_eq!(*id, drag);
            let u = update(e);
            assert_eq!(u.delta, Offset::new(0.0, 10.0));
            assert_eq!(u.primary_delta, Some(10.0));
            let y = 130.0 + 10.0 * f64::from(u32::try_from(i).unwrap());
            assert_eq!(u.global_position, Offset::new(100.0, y));
        }
        let out = system.pointer_event(&p.up(ms(200)));
        assert_eq!(names(&out), vec![(drag, "DragEnd")]);
        let e = end(&out);
        assert!(close(e.velocity.pixels_per_second.dy, 1000.0, 1e-6), "{e:?}");
        assert_eq!(e.velocity.pixels_per_second.dx, 0.0);
        assert!(close(e.primary_velocity.unwrap(), 1000.0, 1e-6));
        assert_eq!(e.global_position, Offset::new(100.0, 200.0));
        assert_clean(&system);
    }

    #[test]
    fn down_behavior_reports_the_slop_as_first_update() {
        let (mut system, tap, drag) = tap_and_vertical(DragStartBehavior::Down);
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::new(100.0, 100.0), ms(0)), &[tap, drag]);
        system.pointer_event(&p.move_by(Offset::new(3.0, 10.0), ms(10)));
        let out = system.pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(20)));
        assert_eq!(names(&out), vec![(drag, "DragStart"), (drag, "DragUpdate")]);
        let GestureEvent::DragStart(start) = out[0].1 else {
            panic!("expected start");
        };
        assert_eq!(start.global_position, Offset::new(100.0, 100.0));
        let u = update(&out[1].1);
        // Only the axis part of the pending movement, at the corrected position.
        assert_eq!(u.delta, Offset::new(0.0, 20.0));
        assert_eq!(u.primary_delta, Some(20.0));
        assert_eq!(u.global_position, Offset::new(100.0, 120.0));
        assert_eq!(u.source_time_stamp, Some(ms(20)));
    }

    #[test]
    fn upward_drag_has_negative_velocity() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::new(0.0, 500.0), ms(0)), &[tap, drag]);
        for i in 1..=10_u64 {
            system.pointer_event(&p.move_by(Offset::new(0.0, -15.0), ms(i * 10)));
        }
        let out = system.pointer_event(&p.up(ms(105)));
        let e = end(&out);
        assert!(close(e.velocity.pixels_per_second.dy, -1500.0, 1e-6), "{e:?}");
        assert!(close(e.primary_velocity.unwrap(), -1500.0, 1e-6));
    }

    #[test]
    fn slow_or_stopped_drags_are_not_flings() {
        // 1 px every 10 ms: 100 px/s is above the minimum velocity, but the
        // 100 ms window covers under 18 px, so it is not a fling.
        let mut system = GestureSystem::new();
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[drag]);
        for i in 1..=30_u64 {
            system.pointer_event(&p.move_by(Offset::new(0.0, 1.0), ms(i * 10)));
        }
        let e = end(&system.pointer_event(&p.up(ms(300))));
        assert_eq!(e.velocity, Velocity::ZERO);
        assert_eq!(e.primary_velocity, Some(0.0));

        // Fast, then holding still for more than 40 ms before lifting.
        let mut p = TestPointer::new(2);
        system.pointer_down(&p.down(Offset::ZERO, ms(1000)), &[drag]);
        for i in 1..=10_u64 {
            system.pointer_event(&p.move_by(Offset::new(0.0, 20.0), ms(1000 + i * 10)));
        }
        let e = end(&system.pointer_event(&p.up(ms(1141))));
        assert_eq!(e.velocity, Velocity::ZERO);
        assert_clean(&system);
    }

    #[test]
    fn fling_velocity_is_clamped() {
        let mut system = GestureSystem::new();
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[drag]);
        for i in 1..=5_u64 {
            // 20000 px/s.
            system.pointer_event(&p.move_by(Offset::new(0.0, 200.0), ms(i * 10)));
        }
        let e = end(&system.pointer_event(&p.up(ms(50))));
        assert_eq!(e.velocity.pixels_per_second, Offset::new(0.0, MAX_FLING_VELOCITY));
        assert_eq!(e.primary_velocity, Some(MAX_FLING_VELOCITY));
    }

    #[test]
    fn larger_movement_axis_wins() {
        let mut system = GestureSystem::new();
        let vertical = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let horizontal = system.add_recognizer(Box::new(HorizontalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[vertical, horizontal]);
        assert_eq!(
            names(&out),
            vec![(vertical, "DragDown"), (horizontal, "DragDown")]
        );
        let out = system.pointer_event(&p.move_by(Offset::new(20.0, 5.0), ms(10)));
        // The loser only reports the cancel of its pending drag.
        assert_eq!(
            names(&out),
            vec![(vertical, "DragCancel"), (horizontal, "DragStart")]
        );
        let out = system.pointer_event(&p.move_by(Offset::new(7.0, 30.0), ms(20)));
        assert_eq!(names(&out), vec![(horizontal, "DragUpdate")]);
        assert_eq!(update(&out[0].1).delta, Offset::new(7.0, 0.0));
        let out = system.pointer_event(&p.up(ms(30)));
        assert_eq!(names(&out), vec![(horizontal, "DragEnd")]);
        assert_clean(&system);

        let mut p = TestPointer::new(2);
        system.pointer_down(&p.down(Offset::ZERO, ms(100)), &[vertical, horizontal]);
        let out = system.pointer_event(&p.move_by(Offset::new(5.0, -20.0), ms(110)));
        assert_eq!(
            names(&out),
            vec![(horizontal, "DragCancel"), (vertical, "DragStart")]
        );
        let mut out = system.pointer_event(&p.move_by(Offset::new(5.0, -5.0), ms(120)));
        assert_eq!(update(&out[0].1).primary_delta, Some(-5.0));
        out.extend(system.pointer_event(&p.up(ms(130))));
        assert!(of(&out, horizontal).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn movement_back_along_the_axis_cancels_out() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        // +15 then -15 then +15: the signed distance never exceeds 18, so the
        // drag does not accept. The tap is rejected by the first move only
        // when the distance from the down position exceeds its slop, which
        // it does not either.
        for (i, dy) in [15.0, -15.0, 15.0].iter().enumerate() {
            let t = ms(10 * (u64::try_from(i).unwrap() + 1));
            assert!(
                system
                    .pointer_event(&p.move_by(Offset::new(0.0, *dy), t))
                    .is_empty()
            );
        }
        let out = system.pointer_event(&p.up(ms(50)));
        assert_eq!(names(&out)[0], (drag, "DragCancel"));
        assert_eq!(names(&out)[3], (tap, "Tap"));
    }

    #[test]
    fn pan_alone_starts_on_down_and_ends_on_up() {
        let mut system = GestureSystem::new();
        let pan = system.add_recognizer(Box::new(PanGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.down(Offset::new(5.0, 6.0), ms(0)), &[pan]);
        assert_eq!(names(&out), vec![(pan, "DragDown"), (pan, "DragStart")]);
        assert_eq!(
            out[1].1,
            GestureEvent::DragStart(DragStartDetails {
                source_time_stamp: Some(ms(0)),
                global_position: Offset::new(5.0, 6.0),
                local_position: Offset::new(5.0, 6.0),
                kind: Some(PointerDeviceKind::Touch),
            })
        );
        let out = system.pointer_event(&p.up(ms(10)));
        assert_eq!(
            out,
            vec![(
                pan,
                GestureEvent::DragEnd(DragEndDetails {
                    velocity: Velocity::ZERO,
                    primary_velocity: Some(0.0),
                    global_position: Offset::new(5.0, 6.0),
                    local_position: Offset::new(5.0, 6.0),
                })
            )]
        );
        assert_clean(&system);
    }

    #[test]
    fn pan_updates_in_both_axes_and_flings_diagonally() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let pan = system.add_recognizer(Box::new(PanGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, pan]);
        // The pan slop is 36: 30 px rejects the tap but does not reach the
        // pan's slop. The pan then wins by default as the sole member, after
        // the event, and starts where the pointer is.
        let out = system.pointer_event(&p.move_by(Offset::new(30.0, 0.0), ms(10)));
        assert_eq!(names(&out), vec![(pan, "DragStart")]);
        let out = system.pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(20)));
        assert_eq!(names(&out), vec![(pan, "DragUpdate")]);
        let u = update(&out[0].1);
        assert_eq!(u.delta, Offset::new(0.0, 10.0));
        assert_eq!(u.primary_delta, None);
        // Long enough that the 100 ms window holds only the steady part.
        for i in 3..=14_u64 {
            system.pointer_event(&p.move_by(Offset::new(30.0, 40.0), ms(i * 10)));
        }
        let e = end(&system.pointer_event(&p.up(ms(140))));
        assert!(close(e.velocity.pixels_per_second.dx, 3000.0, 1e-6), "{e:?}");
        assert!(close(e.velocity.pixels_per_second.dy, 4000.0, 1e-6), "{e:?}");
        assert_eq!(e.primary_velocity, None);
    }

    #[test]
    fn pan_won_by_default_starts_right_away() {
        // With a tap competitor the pan wins once the tap leaves.
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let pan = system.add_recognizer(Box::new(PanGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, pan]);
        let out = system.pointer_event(&p.move_by(Offset::new(19.0, 0.0), ms(10)));
        // Tap rejected; the pan wins by default after the event.
        assert_eq!(names(&out), vec![(pan, "DragStart")]);
        let GestureEvent::DragStart(start) = out[0].1 else {
            panic!("expected start");
        };
        assert_eq!(start.global_position, Offset::new(19.0, 0.0));
    }

    #[test]
    fn mouse_pan_uses_the_precise_slop() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let vertical = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1).with_device(PointerDeviceKind::Mouse);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, vertical]);
        // The drag's slop is the mouse hit slop (1); the tap keeps the touch
        // slop and loses only because the drag claims the arena.
        let out = system.pointer_event(&p.move_by(Offset::new(0.0, 1.5), ms(10)));
        assert_eq!(names(&out), vec![(vertical, "DragStart")]);
        assert!(
            system
                .pointer_event(&p.up(ms(20)))
                .iter()
                .all(|(id, _)| *id == vertical)
        );
        let _ = tap;
    }

    #[test]
    fn latest_pointer_moves_the_drag() {
        let mut system = GestureSystem::new();
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[drag]);
        let out = system.pointer_event(&p1.move_by(Offset::new(0.0, 10.0), ms(10)));
        assert_eq!(update(&out[0].1).delta, Offset::new(0.0, 10.0));
        assert!(
            system
                .pointer_down(&p2.down(Offset::new(50.0, 0.0), ms(20)), &[drag])
                .is_empty()
        );
        // The first pointer no longer moves the drag.
        assert!(
            system
                .pointer_event(&p1.move_by(Offset::new(0.0, 10.0), ms(30)))
                .is_empty()
        );
        let out = system.pointer_event(&p2.move_by(Offset::new(0.0, 5.0), ms(40)));
        assert_eq!(update(&out[0].1).delta, Offset::new(0.0, 5.0));
        assert!(system.pointer_event(&p2.up(ms(50))).is_empty());
        // Back to the first pointer.
        let out = system.pointer_event(&p1.move_by(Offset::new(0.0, 7.0), ms(60)));
        assert_eq!(update(&out[0].1).delta, Offset::new(0.0, 7.0));
        let out = system.pointer_event(&p1.up(ms(70)));
        assert_eq!(names(&out), vec![(drag, "DragEnd")]);
        assert_clean(&system);
    }

    #[test]
    fn sum_all_pointers_adds_movement() {
        let mut system = GestureSystem::new();
        let mut recognizer = VerticalDragGestureRecognizer::new();
        recognizer.multitouch_drag_strategy = MultitouchDragStrategy::SumAllPointers;
        let drag = system.add_recognizer(Box::new(recognizer));
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[drag]);
        system.pointer_down(&p2.down(Offset::ZERO, ms(5)), &[drag]);
        let out = system.pointer_event(&p1.move_by(Offset::new(0.0, 4.0), ms(10)));
        assert_eq!(update(&out[0].1).delta, Offset::new(0.0, 4.0));
        let out = system.pointer_event(&p2.move_by(Offset::new(0.0, 6.0), ms(20)));
        assert_eq!(update(&out[0].1).delta, Offset::new(0.0, 6.0));
    }

    #[test]
    fn cancel_before_and_after_acceptance() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        let out = system.pointer_event(&p.cancel(ms(10)));
        assert_eq!(names(&out), vec![(drag, "DragCancel")]);
        assert_clean(&system);

        // As in Flutter, cancelling a started drag ends it.
        let mut p = TestPointer::new(2);
        system.pointer_down(&p.down(Offset::ZERO, ms(100)), &[tap, drag]);
        system.pointer_event(&p.move_by(Offset::new(0.0, 30.0), ms(110)));
        let out = system.pointer_event(&p.cancel(ms(120)));
        assert_eq!(names(&out), vec![(drag, "DragEnd")]);
        assert_clean(&system);
    }

    #[test]
    fn button_change_gives_up() {
        let mut system = GestureSystem::new();
        let drag = system.add_recognizer(Box::new(PanGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[drag]);
        let mv = p
            .move_by(Offset::new(50.0, 0.0), ms(10))
            .with_buttons(PointerButtons::SECONDARY);
        let out = system.pointer_event(&mv);
        assert_eq!(names(&out), vec![(drag, "DragEnd")]);
        assert!(system.pointer_event(&p.up(ms(20))).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn only_accept_on_threshold_waits_for_the_slop() {
        let mut system = GestureSystem::new();
        let mut recognizer = PanGestureRecognizer::new();
        recognizer.only_accept_drag_on_threshold = true;
        let pan = system.add_recognizer(Box::new(recognizer));
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[pan]);
        assert_eq!(names(&out), vec![(pan, "DragDown")]);
        assert!(
            system
                .pointer_event(&p.move_by(Offset::new(30.0, 0.0), ms(10)))
                .is_empty()
        );
        let out = system.pointer_event(&p.move_by(Offset::new(10.0, 0.0), ms(20)));
        assert_eq!(names(&out), vec![(pan, "DragStart")]);
    }

    #[test]
    fn transformed_drag_measures_slop_globally() {
        // The target is scaled 2x: local deltas are twice the global ones,
        // but acceptance uses the global distance.
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let t = Some(Affine::scale(2.0, 2.0));
        let mut p = TestPointer::new(1);
        system.pointer_down_transformed(&p.down(Offset::ZERO, ms(0)), &[(tap, t), (drag, t)]);
        assert!(
            system
                .pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(10)))
                .is_empty()
        );
        let out = system.pointer_event(&p.move_by(Offset::new(0.0, 10.0), ms(20)));
        assert_eq!(names(&out), vec![(drag, "DragStart")]);
        let GestureEvent::DragStart(start) = out[0].1 else {
            panic!("expected start");
        };
        assert_eq!(start.global_position, Offset::new(0.0, 20.0));
        assert_eq!(start.local_position, Offset::new(0.0, 40.0));
        let out = system.pointer_event(&p.move_by(Offset::new(0.0, 5.0), ms(30)));
        let u = update(&out[0].1);
        assert_eq!(u.delta, Offset::new(0.0, 10.0));
        assert_eq!(u.global_position, Offset::new(0.0, 25.0));
        assert_eq!(u.local_position, Offset::new(0.0, 50.0));
    }

    #[test]
    fn trackpad_pan_zoom_drives_a_pan() {
        let mut system = GestureSystem::new();
        let pan = system.add_recognizer(Box::new(PanGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.pan_zoom_start(Offset::new(10.0, 10.0), ms(0)), &[pan]);
        assert_eq!(names(&out), vec![(pan, "DragDown"), (pan, "DragStart")]);
        let out = system.pointer_event(&p.pan_zoom_update(
            Offset::new(5.0, 0.0),
            Offset::new(5.0, 0.0),
            1.0,
            0.0,
            ms(10),
        ));
        let u = update(&out[0].1);
        assert_eq!(u.delta, Offset::new(5.0, 0.0));
        assert_eq!(u.global_position, Offset::new(15.0, 10.0));
        let out = system.pointer_event(&p.pan_zoom_end(ms(20)));
        assert_eq!(names(&out), vec![(pan, "DragEnd")]);
        assert_clean(&system);
    }

    #[test]
    fn dart_sign_matches_dart() {
        assert_eq!(dart_sign(3.0), 1.0);
        assert_eq!(dart_sign(-0.5), -1.0);
        assert_eq!(dart_sign(0.0), 0.0);
    }
}
