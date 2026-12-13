//! Double taps, ported from `DoubleTapGestureRecognizer` in Flutter's
//! `gestures/multitap.dart`.

use std::time::Duration;

use molt_core::Offset;

use crate::arena::{ArenaEntry, GestureDisposition};
use crate::constants::{DOUBLE_TAP_MIN_TIME, DOUBLE_TAP_SLOP, DOUBLE_TAP_TIMEOUT, compute_hit_slop};
use crate::details::{GestureEvent, TapDownDetails};
use crate::events::{PointerButtons, PointerEvent, PointerEventKind, PointerId};
use crate::recognizer::{
    GestureRecognizer, RecognizerCx, RecognizerSettings, accept_primary_button_only, dispatch_outcomes,
};

/// One tap of a possible double tap. Flutter's `_TapTracker`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TapTracker {
    pointer: PointerId,
    entry: ArenaEntry,
    initial_global_position: Offset,
    initial_buttons: PointerButtons,
    /// When the pointer went down; the double tap minimum time counts from here.
    down_time: Duration,
}

impl TapTracker {
    fn is_within_global_tolerance(&self, event: &PointerEvent, tolerance: f64) -> bool {
        (event.position - self.initial_global_position).distance() <= tolerance
    }

    fn has_elapsed_min_time(&self, now: Duration) -> bool {
        now.saturating_sub(self.down_time) >= DOUBLE_TAP_MIN_TIME
    }

    fn has_same_button(&self, event: &PointerEvent) -> bool {
        event.buttons == self.initial_buttons
    }
}

/// Recognizes two taps in quick succession. Flutter's
/// `DoubleTapGestureRecognizer`.
///
/// After the first tap it holds that tap's arena, so competing recognizers
/// (typically a tap recognizer) cannot win it until the double tap is
/// decided. Emits `DoubleTapDown` when the second tap goes down, then
/// `DoubleTap` when it goes up, or `DoubleTapCancel` when a second tap that
/// went down is abandoned.
///
/// The second tap must go down within [`DOUBLE_TAP_TIMEOUT`] of the first
/// tap's up, within [`DOUBLE_TAP_SLOP`] of the first tap, at least
/// [`DOUBLE_TAP_MIN_TIME`] after the first tap's down, and with the same
/// buttons.
#[derive(Debug)]
pub struct DoubleTapGestureRecognizer {
    /// Device and button filters. The default allows only the primary button.
    pub settings: RecognizerSettings,
    double_tap_timer: Option<Duration>,
    first_tap: Option<TapTracker>,
    trackers: Vec<TapTracker>,
}

impl Default for DoubleTapGestureRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

impl DoubleTapGestureRecognizer {
    /// A double tap recognizer for the primary button.
    pub fn new() -> Self {
        Self {
            settings: RecognizerSettings::with_filter(accept_primary_button_only),
            double_tap_timer: None,
            first_tap: None,
            trackers: Vec::new(),
        }
    }

    fn add_allowed_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if let Some(first) = self.first_tap {
            if !first.is_within_global_tolerance(event, DOUBLE_TAP_SLOP) {
                // Ignore out-of-bounds second taps.
                return;
            } else if !first.has_elapsed_min_time(event.time_stamp) || !first.has_same_button(event) {
                // Restart when the second tap is too close to the first (touch
                // screens often detect touches intermittently), or when the
                // buttons differ.
                self.reset(cx);
                self.track_tap(event, cx);
                return;
            }
            cx.emit(GestureEvent::DoubleTapDown(TapDownDetails {
                global_position: event.position,
                local_position: event.local_position,
                kind: Some(event.device),
            }));
        }
        self.track_tap(event, cx);
    }

    fn track_tap(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        self.double_tap_timer = None;
        let entry = cx.add_to_arena(event.pointer);
        let tracker = TapTracker {
            pointer: event.pointer,
            entry,
            initial_global_position: event.position,
            initial_buttons: event.buttons,
            down_time: event.time_stamp,
        };
        self.remove_tracker(event.pointer);
        self.trackers.push(tracker);
        cx.add_route(event.pointer, event.transform);
    }

    fn tracker(&self, pointer: PointerId) -> Option<TapTracker> {
        self.trackers.iter().find(|t| t.pointer == pointer).copied()
    }

    fn remove_tracker(&mut self, pointer: PointerId) {
        self.trackers.retain(|t| t.pointer != pointer);
    }

    fn reject(&mut self, tracker: TapTracker, cx: &mut RecognizerCx<'_>) {
        self.remove_tracker(tracker.pointer);
        let outcomes = cx.resolve(tracker.entry, GestureDisposition::Rejected);
        dispatch_outcomes(self, outcomes, cx);
        freeze_tracker(&tracker, cx);
        if let Some(first) = self.first_tap {
            if first == tracker {
                self.reset(cx);
            } else {
                check_cancel(cx);
                if self.trackers.is_empty() {
                    self.reset(cx);
                }
            }
        }
    }

    fn reset(&mut self, cx: &mut RecognizerCx<'_>) {
        self.double_tap_timer = None;
        if let Some(first) = self.first_tap {
            if !self.trackers.is_empty() {
                check_cancel(cx);
            }
            // The order matters for the resolve -> reject logic.
            self.first_tap = None;
            self.reject(first, cx);
            let outcomes = cx.release(first.pointer);
            dispatch_outcomes(self, outcomes, cx);
        }
        self.clear_trackers(cx);
    }

    fn register_first_tap(&mut self, tracker: TapTracker, now: Duration, cx: &mut RecognizerCx<'_>) {
        if self.double_tap_timer.is_none() {
            self.double_tap_timer = Some(now + DOUBLE_TAP_TIMEOUT);
        }
        cx.hold(tracker.pointer);
        // The order matters for the clear -> reject logic.
        freeze_tracker(&tracker, cx);
        self.remove_tracker(tracker.pointer);
        self.clear_trackers(cx);
        self.first_tap = Some(tracker);
    }

    fn register_second_tap(&mut self, tracker: TapTracker, cx: &mut RecognizerCx<'_>) {
        if let Some(first) = self.first_tap {
            let outcomes = cx.resolve(first.entry, GestureDisposition::Accepted);
            dispatch_outcomes(self, outcomes, cx);
        }
        let outcomes = cx.resolve(tracker.entry, GestureDisposition::Accepted);
        dispatch_outcomes(self, outcomes, cx);
        freeze_tracker(&tracker, cx);
        self.remove_tracker(tracker.pointer);
        cx.emit(GestureEvent::DoubleTap);
        self.reset(cx);
    }

    fn clear_trackers(&mut self, cx: &mut RecognizerCx<'_>) {
        let trackers = self.trackers.clone();
        for tracker in trackers {
            self.reject(tracker, cx);
        }
    }
}

fn check_cancel(cx: &mut RecognizerCx<'_>) {
    cx.emit(GestureEvent::DoubleTapCancel);
}

/// `_freezeTracker`: stop routing the tracker's pointer here.
fn freeze_tracker(tracker: &TapTracker, cx: &mut RecognizerCx<'_>) {
    cx.remove_route(tracker.pointer);
}

impl GestureRecognizer for DoubleTapGestureRecognizer {
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        // `isPointerAllowed`: when a second tap is not allowed, reset.
        if self.settings.is_pointer_allowed(event) {
            self.add_allowed_pointer(event, cx);
        } else {
            self.reset(cx);
        }
    }

    fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        let Some(tracker) = self.tracker(event.pointer) else {
            return;
        };
        match event.kind {
            PointerEventKind::Up => {
                if self.first_tap.is_none() {
                    self.register_first_tap(tracker, event.time_stamp, cx);
                } else {
                    self.register_second_tap(tracker, cx);
                }
            }
            PointerEventKind::Move => {
                let slop = compute_hit_slop(event.device, self.settings.gesture_settings);
                if !tracker.is_within_global_tolerance(event, slop) {
                    self.reject(tracker, cx);
                }
            }
            PointerEventKind::Cancel => self.reject(tracker, cx),
            _ => {}
        }
    }

    fn accept_gesture(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {}

    fn reject_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        // If the tracker isn't in the list, check if this is the first tap.
        let tracker = self
            .tracker(pointer)
            .or_else(|| self.first_tap.filter(|first| first.pointer == pointer));
        // If there is none, we rejected ourselves already.
        if let Some(tracker) = tracker {
            self.reject(tracker, cx);
        }
    }

    fn handle_timeout(&mut self, now: Duration, cx: &mut RecognizerCx<'_>) {
        if self.double_tap_timer.is_some_and(|at| at <= now) {
            self.double_tap_timer = None;
            self.reset(cx);
        }
    }

    fn next_deadline(&self) -> Option<Duration> {
        self.double_tap_timer
    }

    fn dispose(&mut self, cx: &mut RecognizerCx<'_>) {
        self.reset(cx);
    }
}
