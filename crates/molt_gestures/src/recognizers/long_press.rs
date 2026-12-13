//! Long presses, ported from `LongPressGestureRecognizer` in Flutter's
//! `gestures/long_press.dart`.

use std::time::Duration;

use crate::arena::GestureDisposition;
use crate::constants::{LONG_PRESS_TIMEOUT, TOUCH_SLOP};
use crate::details::{
    GestureButton, GestureEvent, LongPressDownDetails, LongPressEndDetails, LongPressMoveUpdateDetails,
    LongPressStartDetails,
};
use crate::events::{OffsetPair, PointerButtons, PointerEvent, PointerEventKind, PointerId};
use crate::recognizer::{
    GestureRecognizer, OneSequence, OneSequenceState, PrimaryConfig, PrimaryPointer, PrimaryPointerState,
    PrimaryState, RecognizerCx, RecognizerSettings, dispose_one_sequence, primary_accept_gesture,
    primary_add_allowed_pointer, primary_did_stop_tracking_last_pointer, primary_handle_event,
    primary_handle_timeout, primary_reject_gesture, resolve_all, stop_tracking_pointer,
};
use crate::velocity_tracker::{Velocity, VelocityTracker};

/// Recognizes a pointer held down for [`LONG_PRESS_TIMEOUT`].
/// Flutter's `LongPressGestureRecognizer`.
///
/// Emits `LongPressDown` when the pointer goes down, then either
/// `LongPressCancel` (lifted early, moved past the slop, or lost the arena
/// while undecided) or, at the deadline, `LongPressStart` and `LongPress`
/// followed by `LongPressMoveUpdate`s and finally `LongPressEnd` and
/// `LongPressUp`. Reaching the deadline claims the arena.
#[derive(Debug)]
pub struct LongPressGestureRecognizer {
    /// Device and button filters.
    pub settings: RecognizerSettings,
    /// Which buttons to recognize long presses for. Default: primary only.
    pub enabled_buttons: PointerButtons,
    /// How long the pointer must stay down. Default [`LONG_PRESS_TIMEOUT`].
    pub duration: Duration,
    /// Movement allowed before the long press is accepted. Default [`TOUCH_SLOP`].
    pub pre_accept_slop_tolerance: Option<f64>,
    /// Movement allowed after it is accepted. Default `None` (unlimited).
    pub post_accept_slop_tolerance: Option<f64>,
    one_sequence: OneSequenceState,
    primary: PrimaryPointerState,
    long_press_accepted: bool,
    long_press_origin: Option<OffsetPair>,
    initial_buttons: Option<PointerButtons>,
    velocity_tracker: Option<VelocityTracker>,
}

impl Default for LongPressGestureRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

impl LongPressGestureRecognizer {
    /// A long press recognizer for the primary button.
    pub fn new() -> Self {
        Self {
            settings: RecognizerSettings::default(),
            enabled_buttons: PointerButtons::PRIMARY,
            duration: LONG_PRESS_TIMEOUT,
            pre_accept_slop_tolerance: Some(TOUCH_SLOP),
            post_accept_slop_tolerance: None,
            one_sequence: OneSequenceState::default(),
            primary: PrimaryPointerState::default(),
            long_press_accepted: false,
            long_press_origin: None,
            initial_buttons: None,
            velocity_tracker: None,
        }
    }

    /// The same recognizer, recognizing long presses for `buttons`.
    pub fn with_buttons(mut self, buttons: PointerButtons) -> Self {
        self.enabled_buttons = buttons;
        self
    }

    /// The same recognizer with another hold duration.
    pub fn with_duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    fn is_pointer_allowed(&self, event: &PointerEvent) -> bool {
        let enabled = GestureButton::from_buttons(event.buttons)
            .is_some_and(|button| self.enabled_buttons.contains(button.buttons()));
        enabled && self.settings.is_pointer_allowed(event)
    }

    fn button(&self) -> Option<GestureButton> {
        self.initial_buttons.and_then(GestureButton::from_buttons)
    }

    fn check_long_press_down(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if let Some(button) = self.button() {
            cx.emit(GestureEvent::LongPressDown {
                button,
                details: LongPressDownDetails {
                    global_position: event.position,
                    local_position: event.local_position,
                    kind: Some(event.device),
                },
            });
        }
    }

    fn check_long_press_cancel(&mut self, cx: &mut RecognizerCx<'_>) {
        if self.primary.state == PrimaryState::Possible
            && let Some(button) = self.button()
        {
            cx.emit(GestureEvent::LongPressCancel { button });
        }
    }

    fn check_long_press_start(&mut self, cx: &mut RecognizerCx<'_>) {
        let (Some(button), Some(origin)) = (self.button(), self.long_press_origin) else {
            return;
        };
        cx.emit(GestureEvent::LongPressStart {
            button,
            details: LongPressStartDetails {
                global_position: origin.global,
                local_position: origin.local,
            },
        });
        cx.emit(GestureEvent::LongPress { button });
    }

    fn check_long_press_move_update(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        let (Some(button), Some(origin)) = (self.button(), self.long_press_origin) else {
            return;
        };
        cx.emit(GestureEvent::LongPressMoveUpdate {
            button,
            details: LongPressMoveUpdateDetails {
                global_position: event.position,
                local_position: event.local_position,
                offset_from_origin: event.position - origin.global,
                local_offset_from_origin: event.local_position - origin.local,
            },
        });
    }

    fn check_long_press_end(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        let velocity = self
            .velocity_tracker
            .take()
            .and_then(|tracker| tracker.velocity_estimate_at(event.time_stamp))
            .map_or(Velocity::ZERO, |estimate| Velocity::new(estimate.pixels_per_second));
        let Some(button) = self.button() else {
            return;
        };
        cx.emit(GestureEvent::LongPressEnd {
            button,
            details: LongPressEndDetails {
                global_position: event.position,
                local_position: event.local_position,
                velocity,
            },
        });
        cx.emit(GestureEvent::LongPressUp { button });
    }

    fn reset(&mut self) {
        self.long_press_accepted = false;
        self.long_press_origin = None;
        self.initial_buttons = None;
        self.velocity_tracker = None;
    }
}

impl GestureRecognizer for LongPressGestureRecognizer {
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.is_pointer_allowed(event) {
            primary_add_allowed_pointer(self, event, cx);
        } else {
            OneSequence::resolve(self, GestureDisposition::Rejected, cx);
        }
    }

    fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        primary_handle_event(self, event, cx);
    }

    fn accept_gesture(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {
        // Winning the arena isn't important here since it may happen from a
        // sweep. Explicitly exceeding the deadline puts the gesture in the
        // accepted state.
    }

    fn reject_gesture(&mut self, pointer: PointerId, _cx: &mut RecognizerCx<'_>) {
        primary_reject_gesture(self, pointer);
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

impl OneSequence for LongPressGestureRecognizer {
    fn one_sequence(&mut self) -> &mut OneSequenceState {
        &mut self.one_sequence
    }

    fn did_stop_tracking_last_pointer(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {
        primary_did_stop_tracking_last_pointer(self);
    }

    /// `LongPressGestureRecognizer.resolve`.
    fn resolve(&mut self, disposition: GestureDisposition, cx: &mut RecognizerCx<'_>) {
        if disposition == GestureDisposition::Rejected {
            if self.long_press_accepted {
                // Cancelled after acceptance, for example because the buttons
                // changed.
                self.reset();
            } else {
                self.check_long_press_cancel(cx);
            }
        }
        resolve_all(self, disposition, cx);
    }
}

impl PrimaryPointer for LongPressGestureRecognizer {
    fn primary_config(&self) -> PrimaryConfig {
        PrimaryConfig {
            deadline: Some(self.duration),
            pre_accept_slop_tolerance: self.pre_accept_slop_tolerance,
            post_accept_slop_tolerance: self.post_accept_slop_tolerance,
        }
    }

    fn primary(&mut self) -> &mut PrimaryPointerState {
        &mut self.primary
    }

    fn handle_primary_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if !event.synthesized {
            match event.kind {
                PointerEventKind::Down => {
                    let mut tracker = VelocityTracker::new(event.device);
                    tracker.add_position(event.time_stamp, event.local_position);
                    self.velocity_tracker = Some(tracker);
                }
                PointerEventKind::Move => {
                    if let Some(tracker) = self.velocity_tracker.as_mut() {
                        tracker.add_position(event.time_stamp, event.local_position);
                    }
                }
                _ => {}
            }
        }
        match event.kind {
            PointerEventKind::Up => {
                if self.long_press_accepted {
                    self.check_long_press_end(event, cx);
                } else {
                    // Lifted before the deadline.
                    OneSequence::resolve(self, GestureDisposition::Rejected, cx);
                }
                self.reset();
            }
            PointerEventKind::Cancel => {
                self.check_long_press_cancel(cx);
                self.reset();
            }
            PointerEventKind::Down => {
                self.long_press_origin = Some(OffsetPair::from_event_position(event));
                self.initial_buttons = Some(event.buttons);
                self.check_long_press_down(event, cx);
            }
            PointerEventKind::Move => {
                if Some(event.buttons) != self.initial_buttons && !self.long_press_accepted {
                    OneSequence::resolve(self, GestureDisposition::Rejected, cx);
                    if let Some(primary) = self.primary.primary_pointer {
                        stop_tracking_pointer(self, primary, cx);
                    }
                } else if self.long_press_accepted {
                    self.check_long_press_move_update(event, cx);
                }
            }
            _ => {}
        }
    }

    /// `LongPressGestureRecognizer.didExceedDeadline`: accept.
    fn did_exceed_deadline(&mut self, _down: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        OneSequence::resolve(self, GestureDisposition::Accepted, cx);
        self.long_press_accepted = true;
        if let Some(primary) = self.primary.primary_pointer {
            primary_accept_gesture(self, primary);
        }
        self.check_long_press_start(cx);
    }
}
