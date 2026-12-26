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

#[cfg(test)]
mod tests {
    use molt_core::Offset;

    use super::*;
    use crate::test_util::{ms, names};
    use crate::{GestureSystem, RecognizerId, TapGestureRecognizer, TestPointer};

    fn system() -> (GestureSystem, RecognizerId, RecognizerId) {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let double = system.add_recognizer(Box::new(DoubleTapGestureRecognizer::new()));
        (system, tap, double)
    }

    fn assert_clean(system: &GestureSystem) {
        assert!(system.arena().is_empty(), "arena leak: {:?}", system.arena());
        assert!(!system.has_routes());
        assert_eq!(system.next_deadline(), None);
    }

    #[test]
    fn single_tap_waits_for_the_double_tap_timeout() {
        let (mut system, tap, double) = system();
        let mut p = TestPointer::new(1);
        assert!(
            system
                .pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, double])
                .is_empty()
        );
        assert!(system.pointer_event(&p.up(ms(50))).is_empty());
        // The first tap's arena is held until the timeout.
        assert!(system.arena().is_held(p.pointer));
        assert_eq!(system.next_deadline(), Some(ms(350)));
        assert!(system.advance_time(ms(349)).is_empty());
        let out = system.advance_time(ms(350));
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp"), (tap, "Tap")]);
        assert_clean(&system);
    }

    #[test]
    fn two_quick_taps_make_a_double_tap() {
        let (mut system, tap, double) = system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::new(10.0, 10.0), ms(0)), &[tap, double]);
        system.pointer_event(&p1.up(ms(50)));
        let out = system.pointer_down(&p2.down(Offset::new(20.0, 20.0), ms(150)), &[tap, double]);
        assert_eq!(names(&out), vec![(double, "DoubleTapDown")]);
        assert_eq!(
            out[0].1,
            GestureEvent::DoubleTapDown(TapDownDetails {
                global_position: Offset::new(20.0, 20.0),
                local_position: Offset::new(20.0, 20.0),
                kind: Some(crate::PointerDeviceKind::Touch),
            })
        );
        let out = system.pointer_event(&p2.up(ms(200)));
        assert_eq!(names(&out), vec![(double, "DoubleTap")]);
        assert!(system.advance_time(ms(1000)).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn late_second_tap_makes_two_single_taps() {
        let (mut system, tap, double) = system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[tap, double]);
        system.pointer_event(&p1.up(ms(50)));
        // The down at 400 first fires the timeout due at 350.
        let out = system.pointer_down(&p2.down(Offset::ZERO, ms(400)), &[tap, double]);
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp"), (tap, "Tap")]);
        assert!(system.pointer_event(&p2.up(ms(450))).is_empty());
        let out = system.advance_time(ms(750));
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp"), (tap, "Tap")]);
        assert_clean(&system);
    }

    #[test]
    fn far_second_tap_drops_the_first_tap() {
        // Flutter's behavior: the far second tap is ignored by the double tap
        // recognizer and wins on its own at once, while the tap recognizer
        // drops the first, unresolved tap when the second pointer goes down.
        let (mut system, tap, double) = system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[tap, double]);
        system.pointer_event(&p1.up(ms(50)));
        let out = system.pointer_down(&p2.down(Offset::new(150.0, 0.0), ms(150)), &[tap, double]);
        assert_eq!(names(&out), vec![(tap, "TapDown")]);
        let out = system.pointer_event(&p2.up(ms(200)));
        assert_eq!(names(&out), vec![(tap, "TapUp"), (tap, "Tap")]);
        let GestureEvent::TapUp { details, .. } = out[0].1 else {
            panic!("expected tap up");
        };
        assert_eq!(details.global_position, Offset::new(150.0, 0.0));
        assert!(system.advance_time(ms(350)).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn too_quick_second_tap_restarts() {
        let (mut system, tap, double) = system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[tap, double]);
        system.pointer_event(&p1.up(ms(10)));
        // 30 ms after the first down: under the 40 ms minimum. No double tap
        // down; the second tap becomes a new first tap.
        assert!(
            system
                .pointer_down(&p2.down(Offset::ZERO, ms(30)), &[tap, double])
                .is_empty()
        );
        assert!(system.pointer_event(&p2.up(ms(40))).is_empty());
        assert_eq!(system.next_deadline(), Some(ms(340)));
        let out = system.advance_time(ms(340));
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp"), (tap, "Tap")]);
        assert_clean(&system);
    }

    #[test]
    fn second_tap_moving_away_cancels() {
        let (mut system, tap, double) = system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[tap, double]);
        system.pointer_event(&p1.up(ms(50)));
        system.pointer_down(&p2.down(Offset::ZERO, ms(150)), &[tap, double]);
        let out = system.pointer_event(&p2.move_to(Offset::new(30.0, 0.0), ms(160)));
        assert_eq!(names(&out), vec![(double, "DoubleTapCancel")]);
        assert!(system.pointer_event(&p2.up(ms(170))).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn second_tap_cancel_cancels_the_double_tap() {
        let (mut system, tap, double) = system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[tap, double]);
        system.pointer_event(&p1.up(ms(50)));
        system.pointer_down(&p2.down(Offset::ZERO, ms(150)), &[tap, double]);
        let out = system.pointer_event(&p2.cancel(ms(160)));
        assert_eq!(names(&out), vec![(double, "DoubleTapCancel")]);
        assert_clean(&system);
    }

    #[test]
    fn double_tap_alone() {
        let mut system = GestureSystem::new();
        let double = system.add_recognizer(Box::new(DoubleTapGestureRecognizer::new()));
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[double]);
        system.pointer_event(&p1.up(ms(50)));
        system.pointer_down(&p2.down(Offset::ZERO, ms(100)), &[double]);
        let out = system.pointer_event(&p2.up(ms(120)));
        assert_eq!(names(&out), vec![(double, "DoubleTap")]);
        assert_clean(&system);
        // A single tap that times out says nothing.
        let mut p3 = TestPointer::new(3);
        system.pointer_down(&p3.down(Offset::ZERO, ms(1000)), &[double]);
        system.pointer_event(&p3.up(ms(1010)));
        assert!(system.advance_time(ms(2000)).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn secondary_button_is_not_a_double_tap() {
        let (mut system, tap, double) = system();
        let mut p = TestPointer::new(1).with_buttons(PointerButtons::SECONDARY);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, double]);
        assert!(system.pointer_event(&p.up(ms(10))).is_empty());
        assert_clean(&system);
    }
}
