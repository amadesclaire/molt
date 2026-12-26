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

#[cfg(test)]
mod tests {
    use molt_core::Offset;

    use super::*;
    use crate::test_util::{ms, names};
    use crate::{GestureSystem, TapGestureRecognizer, TestPointer, VerticalDragGestureRecognizer};

    #[test]
    fn eager_wins_every_pointer_at_once() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let eager = system.add_recognizer(Box::new(EagerGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        // The drag reports down, then loses when the arena closes.
        let out = system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag, eager]);
        assert_eq!(names(&out), vec![(drag, "DragDown"), (drag, "DragCancel")]);
        assert!(system.arena().is_empty());
        assert!(
            system
                .pointer_event(&p.move_to(Offset::new(0.0, 50.0), ms(10)))
                .is_empty()
        );
        assert!(system.pointer_event(&p.up(ms(20))).is_empty());
        assert!(!system.has_routes());
        assert_eq!(system.next_deadline(), None);
    }
}
