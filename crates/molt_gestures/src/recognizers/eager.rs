//! The eager recognizer, ported from `EagerGestureRecognizer` in Flutter's
//! `gestures/eager.dart`.

use crate::arena::GestureDisposition;
use crate::events::{PointerEvent, PointerId};
use crate::recognizer::{
    GestureRecognizer, OneSequence, OneSequenceState, RecognizerCx, RecognizerSettings, dispose_one_sequence,
    start_tracking_pointer, stop_tracking_pointer,
};

/// Claims every pointer it sees as soon as it goes down, and emits nothing.
/// Flutter's `EagerGestureRecognizer`. Used to keep other recognizers (for
/// example an enclosing scroll view) from winning, as platform views do.
#[derive(Debug, Default)]
pub struct EagerGestureRecognizer {
    /// Device and button filters.
    pub settings: RecognizerSettings,
    one_sequence: OneSequenceState,
}

impl EagerGestureRecognizer {
    /// An eager recognizer for every device and button.
    pub fn new() -> Self {
        Self::default()
    }
}

impl GestureRecognizer for EagerGestureRecognizer {
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        if self.settings.is_pointer_allowed(event) {
            start_tracking_pointer(self, event.pointer, event.transform, cx);
            OneSequence::resolve(self, GestureDisposition::Accepted, cx);
            stop_tracking_pointer(self, event.pointer, cx);
        } else {
            OneSequence::resolve(self, GestureDisposition::Rejected, cx);
        }
    }

    fn handle_event(&mut self, _event: &PointerEvent, _cx: &mut RecognizerCx<'_>) {}

    fn accept_gesture(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {}

    fn reject_gesture(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {}

    fn dispose(&mut self, cx: &mut RecognizerCx<'_>) {
        dispose_one_sequence(self, cx);
    }
}

impl OneSequence for EagerGestureRecognizer {
    fn one_sequence(&mut self) -> &mut OneSequenceState {
        &mut self.one_sequence
    }

    fn did_stop_tracking_last_pointer(&mut self, _pointer: PointerId, _cx: &mut RecognizerCx<'_>) {}
}
