//! Scale and rotation, ported from `ScaleGestureRecognizer` in Flutter's
//! `gestures/scale.dart`.

use std::collections::HashMap;
use std::time::Duration;

use molt_core::{Affine, Offset};

use crate::arena::GestureDisposition;
use crate::constants::{MAX_FLING_VELOCITY, MIN_FLING_VELOCITY, compute_pan_slop, compute_scale_slop};
use crate::details::{GestureEvent, ScaleEndDetails, ScaleStartDetails, ScaleUpdateDetails};
use crate::events::{PointerDeviceKind, PointerEvent, PointerEventKind, PointerId, transform_position};
use crate::lsq_solver::count_f64;
use crate::recognizer::{
    DragStartBehavior, GestureRecognizer, OneSequence, OneSequenceState, RecognizerCx, RecognizerSettings,
    dispose_one_sequence, start_tracking_pointer, stop_tracking_if_pointer_no_longer_down, stop_tracking_pointer,
};
use crate::velocity_tracker::{Velocity, VelocityTracker};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum ScaleState {
    #[default]
    Ready,
    Possible,
    Accepted,
    Started,
}

/// The line between the first two pointers, for rotation.
/// Flutter's `_LineBetweenPointers`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LineBetweenPointers {
    start_id: PointerId,
    start: Offset,
    end_id: PointerId,
    end: Offset,
}

/// A trackpad pan/zoom in progress. Flutter's `_PointerPanZoomData`
/// (without `trackpadScrollCausesScale`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct PanZoomData {
    position: Offset,
    pan: Offset,
    scale: f64,
    rotation: f64,
}

impl PanZoomData {
    fn focal_point(&self) -> Offset {
        self.position + self.pan
    }
}

/// Recognizes pinch (scale), rotation and multi-pointer pans. Flutter's
/// `ScaleGestureRecognizer`.
///
/// Emits `ScaleStart` once it wins the arena (it claims the arena when the
/// focal point moves past the pan slop or the span changes past the scale
/// slop), then a `ScaleUpdate` for every move. When a pointer is added or
/// removed while started it emits `ScaleEnd`, and `ScaleStart` again on the
/// next move, so every update is relative to a fixed set of pointers.
///
/// Flutter's `trackpadScrollCausesScale` (scroll wheel as zoom) is not ported.
#[derive(Debug)]
pub struct ScaleGestureRecognizer {
    /// Device and button filters.
    pub settings: RecognizerSettings,
    /// Whether values are relative to the down position or to the position
    /// where the scale was accepted. Default [`DragStartBehavior::Down`].
    pub drag_start_behavior: DragStartBehavior,
    one_sequence: OneSequenceState,
    state: ScaleState,
    last_transform: Option<Affine>,
    initial_focal_point: Offset,
    current_focal_point: Option<Offset>,
    initial_span: f64,
    current_span: f64,
    initial_horizontal_span: f64,
    current_horizontal_span: f64,
    initial_vertical_span: f64,
    current_vertical_span: f64,
    local_focal_point: Offset,
    initial_line: Option<LineBetweenPointers>,
    current_line: Option<LineBetweenPointers>,
    pointer_locations: Vec<(PointerId, Offset)>,
    pointer_queue: Vec<PointerId>,
    velocity_trackers: HashMap<PointerId, VelocityTracker>,
    scale_velocity_tracker: Option<VelocityTracker>,
    delta: Offset,
    pointer_pan_zooms: Vec<(PointerId, PanZoomData)>,
    initial_pan_zoom_scale_factor: f64,
    initial_pan_zoom_rotation_factor: f64,
    initial_event_timestamp: Option<Duration>,
}

impl Default for ScaleGestureRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

impl ScaleGestureRecognizer {
    /// A scale recognizer with Flutter's defaults.
    pub fn new() -> Self {
        Self {
            settings: RecognizerSettings::default(),
            drag_start_behavior: DragStartBehavior::Down,
            one_sequence: OneSequenceState::default(),
            state: ScaleState::Ready,
            last_transform: None,
            initial_focal_point: Offset::ZERO,
            current_focal_point: None,
            initial_span: 0.0,
            current_span: 0.0,
            initial_horizontal_span: 0.0,
            current_horizontal_span: 0.0,
            initial_vertical_span: 0.0,
            current_vertical_span: 0.0,
            local_focal_point: Offset::ZERO,
            initial_line: None,
            current_line: None,
            pointer_locations: Vec::new(),
            pointer_queue: Vec::new(),
            velocity_trackers: HashMap::new(),
            scale_velocity_tracker: None,
            delta: Offset::ZERO,
            pointer_pan_zooms: Vec::new(),
            initial_pan_zoom_scale_factor: 1.0,
            initial_pan_zoom_rotation_factor: 0.0,
            initial_event_timestamp: None,
        }
    }

    /// The same recognizer with another start behavior.
    pub fn with_drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.drag_start_behavior = behavior;
        self
    }

    /// Number of pointers (touches and trackpad gestures) in the scale.
    pub fn pointer_count(&self) -> usize {
        self.pointer_pan_zooms.len() + self.pointer_queue.len()
    }

    fn pointer_scale_factor(&self) -> f64 {
        if self.initial_span > 0.0 { self.current_span / self.initial_span } else { 1.0 }
    }

    fn pointer_horizontal_scale_factor(&self) -> f64 {
        if self.initial_horizontal_span > 0.0 {
            self.current_horizontal_span / self.initial_horizontal_span
        } else {
            1.0
        }
    }

    fn pointer_vertical_scale_factor(&self) -> f64 {
        if self.initial_vertical_span > 0.0 {
            self.current_vertical_span / self.initial_vertical_span
        } else {
            1.0
        }
    }

    fn pan_zoom_scale(&self) -> f64 {
        self.pointer_pan_zooms
            .iter()
            .map(|(_, p)| p.scale / self.initial_pan_zoom_scale_factor)
            .product()
    }

    fn scale_factor(&self) -> f64 {
        self.pointer_scale_factor() * self.pan_zoom_scale()
    }

    fn horizontal_scale_factor(&self) -> f64 {
        self.pointer_horizontal_scale_factor() * self.pan_zoom_scale()
    }

    fn vertical_scale_factor(&self) -> f64 {
        self.pointer_vertical_scale_factor() * self.pan_zoom_scale()
    }

    fn compute_rotation_factor(&self) -> f64 {
        let mut factor = 0.0;
        if let (Some(initial), Some(current)) = (self.initial_line, self.current_line) {
            let angle1 = (initial.start.dy - initial.end.dy).atan2(initial.start.dx - initial.end.dx);
            let angle2 = (current.start.dy - current.end.dy).atan2(current.start.dx - current.end.dx);
            factor = angle2 - angle1;
        }
        for (_, p) in &self.pointer_pan_zooms {
            factor += p.rotation;
        }
        factor - self.initial_pan_zoom_rotation_factor
    }

    fn location(&self, pointer: PointerId) -> Option<Offset> {
        self.pointer_locations
            .iter()
            .find(|(p, _)| *p == pointer)
            .map(|(_, o)| *o)
    }

    fn set_location(&mut self, pointer: PointerId, position: Offset) {
        if let Some(slot) = self.pointer_locations.iter_mut().find(|(p, _)| *p == pointer) {
            slot.1 = position;
        } else {
            self.pointer_locations.push((pointer, position));
        }
    }

    fn remove_pointer(&mut self, pointer: PointerId) {
        self.pointer_locations.retain(|(p, _)| *p != pointer);
        self.pointer_queue.retain(|&p| p != pointer);
        self.pointer_pan_zooms.retain(|(p, _)| *p != pointer);
    }

    fn set_pan_zoom(&mut self, pointer: PointerId, data: PanZoomData) {
        if let Some(slot) = self.pointer_pan_zooms.iter_mut().find(|(p, _)| *p == pointer) {
            slot.1 = data;
        } else {
            self.pointer_pan_zooms.push((pointer, data));
        }
    }

    fn add_pointer_common(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        start_tracking_pointer(self, event.pointer, event.transform, cx);
        let kind = if matches!(event.kind, PointerEventKind::PanZoomStart) {
            // Flutter uses touch for trackpad gestures here.
            PointerDeviceKind::Touch
        } else {
            event.device
        };
        self.velocity_trackers.insert(event.pointer, VelocityTracker::new(kind));
        self.initial_event_timestamp = Some(event.time_stamp);
        if self.state == ScaleState::Ready {
            self.state = ScaleState::Possible;
            self.initial_span = 0.0;
            self.current_span = 0.0;
            self.initial_horizontal_span = 0.0;
            self.current_horizontal_span = 0.0;
            self.initial_vertical_span = 0.0;
            self.current_vertical_span = 0.0;
        }
    }

    /// Updates the lines between the first two pointers.
    fn update_lines(&mut self) {
        let count = self.pointer_locations.len();
        if count < 2 {
            self.initial_line = self.current_line;
            return;
        }
        let (Some(&first), Some(&second)) = (self.pointer_queue.first(), self.pointer_queue.get(1)) else {
            return;
        };
        let (Some(start), Some(end)) = (self.location(first), self.location(second)) else {
            return;
        };
        let line = LineBetweenPointers {
            start_id: first,
            start,
            end_id: second,
            end,
        };
        if self
            .initial_line
            .is_some_and(|initial| initial.start_id == first && initial.end_id == second)
        {
            // Rotation updated.
            self.current_line = Some(line);
        } else {
            // A new rotation starts.
            self.initial_line = Some(line);
            self.current_line = Some(line);
        }
    }

    fn update(&mut self) {
        let previous_focal_point = self.current_focal_point;
        let mut focal_point = Offset::ZERO;
        for (_, location) in &self.pointer_locations {
            focal_point += *location;
        }
        for (_, p) in &self.pointer_pan_zooms {
            focal_point += p.focal_point();
        }
        let pointer_count = self.pointer_count();
        let current = if pointer_count > 0 {
            focal_point / count_f64(pointer_count)
        } else {
            Offset::ZERO
        };
        self.current_focal_point = Some(current);
        let local = transform_position(self.last_transform, current);
        self.delta = if previous_focal_point.is_some() {
            local - self.local_focal_point
        } else {
            Offset::ZERO
        };
        self.local_focal_point = local;

        let count = self.pointer_locations.len();
        let mut pointer_focal_point = Offset::ZERO;
        for (_, location) in &self.pointer_locations {
            pointer_focal_point += *location;
        }
        if count > 0 {
            pointer_focal_point = pointer_focal_point / count_f64(count);
        }
        // Span is the average deviation from the focal point. Horizontal and
        // vertical spans are the average deviations along each axis.
        let mut total_deviation = 0.0;
        let mut total_horizontal_deviation = 0.0;
        let mut total_vertical_deviation = 0.0;
        for (_, location) in &self.pointer_locations {
            total_deviation += (pointer_focal_point - *location).distance();
            total_horizontal_deviation += (pointer_focal_point.dx - location.dx).abs();
            total_vertical_deviation += (pointer_focal_point.dy - location.dy).abs();
        }
        let n = count_f64(count);
        self.current_span = if count > 0 { total_deviation / n } else { 0.0 };
        self.current_horizontal_span = if count > 0 { total_horizontal_deviation / n } else { 0.0 };
        self.current_vertical_span = if count > 0 { total_vertical_deviation / n } else { 0.0 };
    }

    fn reset_initial_values(&mut self) {
        self.initial_focal_point = self.current_focal_point.unwrap_or(Offset::ZERO);
        self.initial_span = self.current_span;
        self.initial_line = self.current_line;
        self.initial_horizontal_span = self.current_horizontal_span;
        self.initial_vertical_span = self.current_vertical_span;
        if self.pointer_pan_zooms.is_empty() {
            self.initial_pan_zoom_scale_factor = 1.0;
            self.initial_pan_zoom_rotation_factor = 0.0;
        } else {
            self.initial_pan_zoom_scale_factor = self.pointer_pan_zooms.iter().map(|(_, p)| p.scale).product();
            self.initial_pan_zoom_rotation_factor = self.pointer_pan_zooms.iter().map(|(_, p)| p.rotation).sum();
        }
    }

    /// Flutter's `_reconfigure`: the pointer set changed. Ends a started
    /// scale and returns false in that case.
    fn reconfigure(&mut self, pointer: PointerId, now: Duration, cx: &mut RecognizerCx<'_>) -> bool {
        self.reset_initial_values();
        if self.state == ScaleState::Started {
            let mut velocity = self
                .velocity_trackers
                .get(&pointer)
                .map_or(Velocity::ZERO, |t| t.velocity_at(now));
            let scale_velocity = self
                .scale_velocity_tracker
                .as_ref()
                .map_or(-1.0, |t| t.velocity_at(now).pixels_per_second.dx);
            if is_fling_gesture(velocity) {
                let pps = velocity.pixels_per_second;
                if pps.distance_squared() > MAX_FLING_VELOCITY * MAX_FLING_VELOCITY {
                    velocity = Velocity::new(pps / pps.distance() * MAX_FLING_VELOCITY);
                }
            } else {
                velocity = Velocity::ZERO;
            }
            cx.emit(GestureEvent::ScaleEnd(ScaleEndDetails {
                velocity,
                scale_velocity,
                pointer_count: self.pointer_count(),
            }));
            self.state = ScaleState::Accepted;
            // Flutter uses an arbitrary device kind here.
            self.scale_velocity_tracker = Some(VelocityTracker::new(PointerDeviceKind::Touch));
            return false;
        }
        self.scale_velocity_tracker = Some(VelocityTracker::new(PointerDeviceKind::Touch));
        true
    }

    fn advance_state_machine(&mut self, should_start_if_accepted: bool, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.state == ScaleState::Ready {
            self.state = ScaleState::Possible;
        }
        if self.state == ScaleState::Possible {
            let span_delta = (self.current_span - self.initial_span).abs();
            let focal_point_delta =
                (self.current_focal_point.unwrap_or(Offset::ZERO) - self.initial_focal_point).distance();
            let ratio = (self.scale_factor() / self.pointer_scale_factor())
                .max(self.pointer_scale_factor() / self.scale_factor());
            if span_delta > compute_scale_slop(event.device)
                || focal_point_delta > compute_pan_slop(event.device, self.settings.gesture_settings)
                || ratio > 1.05
            {
                OneSequence::resolve(self, GestureDisposition::Accepted, cx);
            }
        } else if self.state >= ScaleState::Accepted {
            OneSequence::resolve(self, GestureDisposition::Accepted, cx);
        }

        if self.state == ScaleState::Accepted && should_start_if_accepted {
            self.initial_event_timestamp = Some(event.time_stamp);
            self.state = ScaleState::Started;
            self.dispatch_on_start(cx);
        }

        if self.state == ScaleState::Started {
            let scale = self.scale_factor();
            if let Some(tracker) = self.scale_velocity_tracker.as_mut() {
                tracker.add_position(event.time_stamp, Offset::new(scale, 0.0));
            }
            cx.emit(GestureEvent::ScaleUpdate(ScaleUpdateDetails {
                focal_point: self.current_focal_point.unwrap_or(Offset::ZERO),
                local_focal_point: self.local_focal_point,
                scale,
                horizontal_scale: self.horizontal_scale_factor(),
                vertical_scale: self.vertical_scale_factor(),
                rotation: self.compute_rotation_factor(),
                pointer_count: self.pointer_count(),
                focal_point_delta: self.delta,
                source_time_stamp: Some(event.time_stamp),
            }));
        }
    }

    fn dispatch_on_start(&mut self, cx: &mut RecognizerCx<'_>) {
        cx.emit(GestureEvent::ScaleStart(ScaleStartDetails {
            focal_point: self.current_focal_point.unwrap_or(Offset::ZERO),
            local_focal_point: self.local_focal_point,
            pointer_count: self.pointer_count(),
            source_time_stamp: self.initial_event_timestamp,
        }));
    }
}

fn is_fling_gesture(velocity: Velocity) -> bool {
    velocity.pixels_per_second.distance_squared() > MIN_FLING_VELOCITY * MIN_FLING_VELOCITY
}

impl GestureRecognizer for ScaleGestureRecognizer {
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.settings.is_pointer_allowed(event) {
            self.add_pointer_common(event, cx);
        } else {
            OneSequence::resolve(self, GestureDisposition::Rejected, cx);
        }
    }

    fn add_pointer_pan_zoom(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.settings.is_pointer_pan_zoom_allowed(event) {
            self.add_pointer_common(event, cx);
        }
    }

    fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.state == ScaleState::Ready {
            return;
        }
        let mut did_change_configuration = false;
        let mut should_start_if_accepted = false;
        match event.kind {
            PointerEventKind::Move => {
                if !event.synthesized
                    && let Some(tracker) = self.velocity_trackers.get_mut(&event.pointer)
                {
                    tracker.add_position(event.time_stamp, event.position);
                }
                self.set_location(event.pointer, event.position);
                should_start_if_accepted = true;
                self.last_transform = event.transform;
            }
            PointerEventKind::Down => {
                self.set_location(event.pointer, event.position);
                self.pointer_queue.push(event.pointer);
                did_change_configuration = true;
                should_start_if_accepted = true;
                self.last_transform = event.transform;
            }
            PointerEventKind::Up | PointerEventKind::Cancel => {
                self.pointer_locations.retain(|(p, _)| *p != event.pointer);
                self.pointer_queue.retain(|&p| p != event.pointer);
                did_change_configuration = true;
                self.last_transform = event.transform;
            }
            PointerEventKind::PanZoomStart => {
                self.set_pan_zoom(
                    event.pointer,
                    PanZoomData {
                        position: event.position,
                        pan: Offset::ZERO,
                        scale: 1.0,
                        rotation: 0.0,
                    },
                );
                did_change_configuration = true;
                should_start_if_accepted = true;
                self.last_transform = event.transform;
            }
            PointerEventKind::PanZoomUpdate {
                pan, scale, rotation, ..
            } => {
                if !event.synthesized
                    && let Some(tracker) = self.velocity_trackers.get_mut(&event.pointer)
                {
                    tracker.add_position(event.time_stamp, pan);
                }
                self.set_pan_zoom(
                    event.pointer,
                    PanZoomData {
                        position: event.position,
                        pan,
                        scale,
                        rotation,
                    },
                );
                self.last_transform = event.transform;
                should_start_if_accepted = true;
            }
            PointerEventKind::PanZoomEnd => {
                self.pointer_pan_zooms.retain(|(p, _)| *p != event.pointer);
                did_change_configuration = true;
            }
            _ => {}
        }

        self.update_lines();
        self.update();

        if !did_change_configuration || self.reconfigure(event.pointer, event.time_stamp, cx) {
            self.advance_state_machine(should_start_if_accepted, event, cx);
        }
        stop_tracking_if_pointer_no_longer_down(self, event, cx);
    }

    fn accept_gesture(&mut self, _pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        if self.state == ScaleState::Possible {
            self.state = ScaleState::Started;
            self.dispatch_on_start(cx);
            if self.drag_start_behavior == DragStartBehavior::Start {
                self.reset_initial_values();
            }
        }
    }

    fn reject_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        self.remove_pointer(pointer);
        stop_tracking_pointer(self, pointer, cx);
    }

    fn dispose(&mut self, cx: &mut RecognizerCx<'_>) {
        dispose_one_sequence(self, cx);
    }
}

impl OneSequence for ScaleGestureRecognizer {
    fn one_sequence(&mut self) -> &mut OneSequenceState {
        &mut self.one_sequence
    }

    fn did_stop_tracking_last_pointer(&mut self, _pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        if self.state == ScaleState::Possible {
            OneSequence::resolve(self, GestureDisposition::Rejected, cx);
        }
        // Flutter asserts the state is not ready or started here; in release
        // mode it resets either way, which molt does too.
        self.state = ScaleState::Ready;
    }
}
