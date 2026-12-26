//! Taps, ported from `BaseTapGestureRecognizer` and `TapGestureRecognizer`
//! in Flutter's `gestures/tap.dart`.

use std::time::Duration;

use crate::arena::GestureDisposition;
use crate::constants::{PRESS_TIMEOUT, TOUCH_SLOP};
use crate::details::{GestureButton, GestureEvent, TapDownDetails, TapUpDetails};
use crate::events::{PointerButtons, PointerEvent, PointerEventKind, PointerId};
use crate::recognizer::{
    GestureRecognizer, OneSequence, OneSequenceState, PrimaryConfig, PrimaryPointer, PrimaryPointerState,
    PrimaryState, RecognizerCx, RecognizerSettings, dispose_one_sequence, primary_accept_gesture,
    primary_add_allowed_pointer, primary_did_stop_tracking_last_pointer, primary_handle_event,
    primary_handle_timeout, primary_reject_gesture, resolve_all, stop_tracking_pointer,
};

/// Recognizes taps with the primary, secondary or tertiary button.
/// Flutter's `TapGestureRecognizer`.
///
/// Emits, in Flutter's order:
///
/// - `TapDown` when the recognizer wins the arena or after
///   [`PRESS_TIMEOUT`], whichever comes first;
/// - `TapUp` then `Tap` (no `Tap` for the tertiary button) when the pointer
///   went up and the recognizer won;
/// - `TapCancel` when it loses or is cancelled after `TapDown` was sent.
///
/// A pointer that moves more than the slop from where it went down rejects
/// the tap.
#[derive(Debug)]
pub struct TapGestureRecognizer {
    /// Device and button filters. The default allows every button
    /// combination; [`enabled_buttons`](Self::enabled_buttons) narrows it.
    pub settings: RecognizerSettings,
    /// Which buttons to recognize taps for. Flutter enables a button when
    /// any of its callbacks is set. Default: primary only.
    pub enabled_buttons: PointerButtons,
    /// Movement allowed before the arena is won. Default [`TOUCH_SLOP`].
    pub pre_accept_slop_tolerance: Option<f64>,
    /// Movement allowed after the arena is won. Default [`TOUCH_SLOP`].
    pub post_accept_slop_tolerance: Option<f64>,
    one_sequence: OneSequenceState,
    primary: PrimaryPointerState,
    sent_tap_down: bool,
    won_arena_for_primary_pointer: bool,
    down: Option<PointerEvent>,
    up: Option<PointerEvent>,
}

impl Default for TapGestureRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

impl TapGestureRecognizer {
    /// A tap recognizer for the primary button.
    pub fn new() -> Self {
        Self {
            settings: RecognizerSettings::default(),
            enabled_buttons: PointerButtons::PRIMARY,
            pre_accept_slop_tolerance: Some(TOUCH_SLOP),
            post_accept_slop_tolerance: Some(TOUCH_SLOP),
            one_sequence: OneSequenceState::default(),
            primary: PrimaryPointerState::default(),
            sent_tap_down: false,
            won_arena_for_primary_pointer: false,
            down: None,
            up: None,
        }
    }

    /// The same recognizer, recognizing taps for `buttons`.
    pub fn with_buttons(mut self, buttons: PointerButtons) -> Self {
        self.enabled_buttons = buttons;
        self
    }

    fn is_pointer_allowed(&self, event: &PointerEvent) -> bool {
        let enabled = GestureButton::from_buttons(event.buttons)
            .is_some_and(|button| self.enabled_buttons.contains(button.buttons()));
        enabled && self.settings.is_pointer_allowed(event)
    }

    /// `BaseTapGestureRecognizer.addAllowedPointer`.
    fn add_allowed_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.primary.state == PrimaryState::Ready {
            // If there is no result in the previous gesture arena, ignore it
            // and prepare to accept a new pointer.
            if self.down.is_some() && self.up.is_some() {
                self.reset();
            }
            self.down = Some(*event);
        }
        if self.down.is_some() {
            // `down` is None when this tap was rejected while the pointer is
            // down and another allowed pointer is added: all pointers are
            // then ignored.
            primary_add_allowed_pointer(self, event, cx);
        }
    }

    fn button(&self) -> GestureButton {
        self.down
            .and_then(|down| GestureButton::from_buttons(down.buttons))
            .unwrap_or(GestureButton::Primary)
    }

    fn check_down(&mut self, cx: &mut RecognizerCx<'_>) {
        if self.sent_tap_down {
            return;
        }
        let Some(down) = self.down else {
            return;
        };
        cx.emit(GestureEvent::TapDown {
            button: self.button(),
            details: TapDownDetails {
                global_position: down.position,
                local_position: down.local_position,
                kind: Some(down.device),
            },
        });
        self.sent_tap_down = true;
    }

    fn check_up(&mut self, cx: &mut RecognizerCx<'_>) {
        if !self.won_arena_for_primary_pointer {
            return;
        }
        let Some(up) = self.up else {
            return;
        };
        let button = self.button();
        cx.emit(GestureEvent::TapUp {
            button,
            details: TapUpDetails {
                global_position: up.position,
                local_position: up.local_position,
                kind: up.device,
            },
        });
        if button != GestureButton::Tertiary {
            cx.emit(GestureEvent::Tap { button });
        }
        self.reset();
    }

    fn check_cancel(&mut self, cx: &mut RecognizerCx<'_>) {
        cx.emit(GestureEvent::TapCancel {
            button: self.button(),
        });
    }

    fn reset(&mut self) {
        self.sent_tap_down = false;
        self.won_arena_for_primary_pointer = false;
        self.up = None;
        self.down = None;
    }
}

impl GestureRecognizer for TapGestureRecognizer {
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.is_pointer_allowed(event) {
            self.add_allowed_pointer(event, cx);
        } else {
            // `OneSequenceGestureRecognizer.handleNonAllowedPointer`.
            OneSequence::resolve(self, GestureDisposition::Rejected, cx);
        }
    }

    fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        primary_handle_event(self, event, cx);
    }

    fn accept_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        primary_accept_gesture(self, pointer);
        if self.primary.primary_pointer == Some(pointer) {
            self.check_down(cx);
            self.won_arena_for_primary_pointer = true;
            self.check_up(cx);
        }
    }

    fn reject_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
        primary_reject_gesture(self, pointer);
        if self.primary.primary_pointer == Some(pointer) {
            // Another gesture won the arena.
            if self.sent_tap_down {
                self.check_cancel(cx);
            }
            self.reset();
        }
    }

    fn handle_timeout(&mut self, now: Duration, cx: &mut RecognizerCx<'_>) {
        primary_handle_timeout(self, now, cx);
    }

    fn next_deadline(&self) -> Option<Duration> {
        self.primary.timer.map(|(at, _)| at)
    }

    fn dispose(&mut self, cx: &mut RecognizerCx<'_>) {
        dispose_one_sequence(self, cx);
    }
}

impl OneSequence for TapGestureRecognizer {
    fn one_sequence(&mut self) -> &mut OneSequenceState {
        &mut self.one_sequence
    }

    fn did_stop_tracking_last_pointer(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {
        primary_did_stop_tracking_last_pointer(self);
    }

    /// `BaseTapGestureRecognizer.resolve`.
    fn resolve(&mut self, disposition: GestureDisposition, cx: &mut RecognizerCx<'_>) {
        if self.won_arena_for_primary_pointer && disposition == GestureDisposition::Rejected {
            // The gesture was cancelled after winning: the pointer moved past
            // the slop, the buttons changed, or the recognizer is disposed.
            self.check_cancel(cx);
            self.reset();
        }
        resolve_all(self, disposition, cx);
    }
}

impl PrimaryPointer for TapGestureRecognizer {
    fn primary_config(&self) -> PrimaryConfig {
        PrimaryConfig {
            deadline: Some(PRESS_TIMEOUT),
            pre_accept_slop_tolerance: self.pre_accept_slop_tolerance,
            post_accept_slop_tolerance: self.post_accept_slop_tolerance,
        }
    }

    fn primary(&mut self) -> &mut PrimaryPointerState {
        &mut self.primary
    }

    /// `BaseTapGestureRecognizer.handlePrimaryPointer`.
    fn handle_primary_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        match event.kind {
            PointerEventKind::Up => {
                self.up = Some(*event);
                self.check_up(cx);
            }
            PointerEventKind::Cancel => {
                OneSequence::resolve(self, GestureDisposition::Rejected, cx);
                if self.sent_tap_down {
                    self.check_cancel(cx);
                }
                self.reset();
            }
            _ => {
                if self.down.is_some_and(|down| down.buttons != event.buttons) {
                    OneSequence::resolve(self, GestureDisposition::Rejected, cx);
                    if let Some(primary) = self.primary.primary_pointer {
                        stop_tracking_pointer(self, primary, cx);
                    }
                }
            }
        }
    }

    /// `BaseTapGestureRecognizer.didExceedDeadline`.
    fn did_exceed_deadline(&mut self, _down: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        self.check_down(cx);
    }
}

#[cfg(test)]
mod tests {
    use molt_core::{Affine, Offset};

    use super::*;
    use crate::test_util::{ms, names, of};
    use crate::{GestureSystem, PointerDeviceKind, RecognizerId, TestPointer, VerticalDragGestureRecognizer};

    fn tap_system() -> (GestureSystem, RecognizerId) {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        (system, tap)
    }

    fn assert_clean(system: &GestureSystem) {
        assert!(system.arena().is_empty(), "arena leak: {:?}", system.arena());
        assert!(!system.has_routes());
        assert_eq!(system.next_deadline(), None);
    }

    #[test]
    fn sole_tap_wins_at_down_and_taps_on_up() {
        let (mut system, tap) = tap_system();
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.down(Offset::new(10.0, 20.0), ms(0)), &[tap]);
        assert_eq!(names(&out), vec![(tap, "TapDown")]);
        assert_eq!(
            out[0].1,
            GestureEvent::TapDown {
                button: GestureButton::Primary,
                details: TapDownDetails {
                    global_position: Offset::new(10.0, 20.0),
                    local_position: Offset::new(10.0, 20.0),
                    kind: Some(PointerDeviceKind::Touch),
                },
            }
        );
        // Moving within the slop changes nothing.
        assert!(
            system
                .pointer_event(&p.move_to(Offset::new(20.0, 30.0), ms(10)))
                .is_empty()
        );
        let out = system.pointer_event(&p.up(ms(20)));
        assert_eq!(names(&out), vec![(tap, "TapUp"), (tap, "Tap")]);
        assert_eq!(
            out[0].1,
            GestureEvent::TapUp {
                button: GestureButton::Primary,
                details: TapUpDetails {
                    global_position: Offset::new(20.0, 30.0),
                    local_position: Offset::new(20.0, 30.0),
                    kind: PointerDeviceKind::Touch,
                },
            }
        );
        assert_clean(&system);
    }

    #[test]
    fn won_tap_moving_past_slop_cancels() {
        let (mut system, tap) = tap_system();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap]);
        // Exactly the slop is still a tap.
        assert!(
            system
                .pointer_event(&p.move_to(Offset::new(18.0, 0.0), ms(10)))
                .is_empty()
        );
        let out = system.pointer_event(&p.move_to(Offset::new(18.5, 0.0), ms(20)));
        assert_eq!(names(&out), vec![(tap, "TapCancel")]);
        assert!(system.pointer_event(&p.up(ms(30))).is_empty());
        assert_clean(&system);
    }

    fn tap_and_drag() -> (GestureSystem, RecognizerId, RecognizerId) {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        (system, tap, drag)
    }

    #[test]
    fn contested_tap_reports_down_after_press_timeout() {
        let (mut system, tap, drag) = tap_and_drag();
        let mut p = TestPointer::new(1);
        let out = system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        assert_eq!(names(&out), vec![(drag, "DragDown")]);
        assert_eq!(system.next_deadline(), Some(ms(100)));
        assert!(system.advance_time(ms(99)).is_empty());
        let out = system.advance_time(ms(100));
        assert_eq!(names(&out), vec![(tap, "TapDown")]);
        let out = system.pointer_event(&p.up(ms(150)));
        assert_eq!(
            names(&out),
            vec![(drag, "DragCancel"), (tap, "TapUp"), (tap, "Tap")]
        );
        assert_clean(&system);
    }

    #[test]
    fn up_before_press_timeout_still_sends_down_first() {
        let (mut system, tap, drag) = tap_and_drag();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        let out = system.pointer_event(&p.up(ms(50)));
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
    fn slop_cancel_before_press_timeout_sends_nothing() {
        let (mut system, tap, drag) = tap_and_drag();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        let out = system.pointer_event(&p.move_to(Offset::new(0.0, 30.0), ms(50)));
        assert_eq!(names(&out), vec![(drag, "DragStart")]);
        assert!(of(&out, tap).is_empty());
    }

    #[test]
    fn slop_cancel_after_press_timeout_sends_cancel() {
        let (mut system, tap, drag) = tap_and_drag();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        // The move at 150 first fires the press timeout due at 100.
        let out = system.pointer_event(&p.move_to(Offset::new(0.0, 30.0), ms(150)));
        assert_eq!(
            names(&out),
            vec![(tap, "TapDown"), (tap, "TapCancel"), (drag, "DragStart")]
        );
    }

    #[test]
    fn secondary_and_tertiary_buttons() {
        let mut system = GestureSystem::new();
        let all = PointerButtons::PRIMARY | PointerButtons::SECONDARY | PointerButtons::TERTIARY;
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new().with_buttons(all)));
        let mut p = TestPointer::new(1)
            .with_device(PointerDeviceKind::Mouse)
            .with_buttons(PointerButtons::SECONDARY);
        let mut out = system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap]);
        out.extend(system.pointer_event(&p.up(ms(10))));
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp"), (tap, "Tap")]);
        assert!(
            out.iter()
                .all(|(_, e)| e.button() == Some(GestureButton::Secondary))
        );

        let mut p = TestPointer::new(2)
            .with_device(PointerDeviceKind::Mouse)
            .with_buttons(PointerButtons::TERTIARY);
        let mut out = system.pointer_down(&p.down(Offset::ZERO, ms(20)), &[tap]);
        out.extend(system.pointer_event(&p.up(ms(30))));
        // Flutter has no tertiary tap callback: no `Tap`.
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp")]);
        assert!(
            out.iter()
                .all(|(_, e)| e.button() == Some(GestureButton::Tertiary))
        );
        assert_clean(&system);
    }

    #[test]
    fn disabled_buttons_and_chords_are_ignored() {
        let (mut system, tap) = tap_system();
        let mut p = TestPointer::new(1).with_buttons(PointerButtons::SECONDARY);
        let mut out = system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap]);
        out.extend(system.pointer_event(&p.up(ms(10))));
        assert!(out.is_empty());
        let mut p = TestPointer::new(2).with_buttons(PointerButtons::PRIMARY | PointerButtons::SECONDARY);
        let mut out = system.pointer_down(&p.down(Offset::ZERO, ms(20)), &[tap]);
        out.extend(system.pointer_event(&p.up(ms(30))));
        assert!(out.is_empty());
        assert_clean(&system);
    }

    #[test]
    fn button_change_rejects() {
        let (mut system, tap, drag) = tap_and_drag();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        system.advance_time(ms(100));
        let mv = p
            .move_to(Offset::new(1.0, 0.0), ms(110))
            .with_buttons(PointerButtons::PRIMARY | PointerButtons::SECONDARY);
        let out = system.pointer_event(&mv);
        // The tap gives up (cancel after its down), and so does the drag,
        // whose buttons changed too.
        assert_eq!(names(&out), vec![(tap, "TapCancel"), (drag, "DragCancel")]);
        assert!(system.pointer_event(&p.up(ms(120))).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn cancel_after_winning_sends_one_cancel() {
        let (mut system, tap) = tap_system();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap]);
        let out = system.pointer_event(&p.cancel(ms(10)));
        assert_eq!(names(&out), vec![(tap, "TapCancel")]);
        assert_clean(&system);
    }

    #[test]
    fn cancel_while_contested() {
        let (mut system, tap, drag) = tap_and_drag();
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        // Before the press timeout: the tap says nothing.
        let out = system.pointer_event(&p.cancel(ms(50)));
        assert_eq!(names(&out), vec![(drag, "DragCancel")]);
        assert_clean(&system);

        let mut p = TestPointer::new(2);
        system.pointer_down(&p.down(Offset::ZERO, ms(100)), &[tap, drag]);
        assert_eq!(names(&system.advance_time(ms(200))), vec![(tap, "TapDown")]);
        let out = system.pointer_event(&p.cancel(ms(250)));
        assert_eq!(names(&out), vec![(tap, "TapCancel"), (drag, "DragCancel")]);
        assert_clean(&system);
    }

    #[test]
    fn nested_taps_deepest_wins_the_sweep() {
        let mut system = GestureSystem::new();
        let parent = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let child = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        assert!(
            system
                .pointer_down(&p.down(Offset::ZERO, ms(0)), &[child, parent])
                .is_empty()
        );
        let out = system.pointer_event(&p.up(ms(50)));
        assert_eq!(
            names(&out),
            vec![(child, "TapDown"), (child, "TapUp"), (child, "Tap")]
        );
        assert_clean(&system);

        // Held past the press timeout both report down (in the order their
        // timers started), and the parent is cancelled by the sweep.
        let mut p = TestPointer::new(2);
        system.pointer_down(&p.down(Offset::ZERO, ms(100)), &[child, parent]);
        let out = system.advance_time(ms(200));
        assert_eq!(names(&out), vec![(child, "TapDown"), (parent, "TapDown")]);
        let out = system.pointer_event(&p.up(ms(250)));
        assert_eq!(
            names(&out),
            vec![(child, "TapUp"), (child, "Tap"), (parent, "TapCancel")]
        );
        assert_clean(&system);
    }

    #[test]
    fn transformed_target_reports_local_positions() {
        let (mut system, tap) = tap_system();
        let mut p = TestPointer::new(1);
        let to_local = Some(Affine::translate(Offset::new(-50.0, -10.0)));
        let out =
            system.pointer_down_transformed(&p.down(Offset::new(60.0, 20.0), ms(0)), &[(tap, to_local)]);
        let GestureEvent::TapDown { details, .. } = out[0].1 else {
            panic!("expected tap down, got {out:?}");
        };
        assert_eq!(details.global_position, Offset::new(60.0, 20.0));
        assert_eq!(details.local_position, Offset::new(10.0, 10.0));
        let out = system.pointer_event(&p.up(ms(10)));
        let GestureEvent::TapUp { details, .. } = out[0].1 else {
            panic!("expected tap up, got {out:?}");
        };
        assert_eq!(details.local_position, Offset::new(10.0, 10.0));
    }

    #[test]
    fn second_pointer_on_a_busy_tap_is_tracked_but_not_primary() {
        let (mut system, tap) = tap_system();
        let mut p1 = TestPointer::new(1);
        let mut p2 = TestPointer::new(2);
        system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &[tap]);
        assert!(
            system
                .pointer_down(&p2.down(Offset::new(5.0, 5.0), ms(10)), &[tap])
                .is_empty()
        );
        assert!(system.pointer_event(&p2.up(ms(20))).is_empty());
        let out = system.pointer_event(&p1.up(ms(30)));
        assert_eq!(names(&out), vec![(tap, "TapUp"), (tap, "Tap")]);
        assert_clean(&system);
    }
}
