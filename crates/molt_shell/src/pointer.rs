//! Pointer plumbing: turns raw pointer events into taps.
//!
//! This is a stand-in until the gesture arena of `molt_gestures` is wired
//! in. It recognizes exactly one gesture, Flutter's basic tap: a pointer
//! goes down and comes up again without moving further than
//! [`TAP_SLOP`] from where it went down. Everything that decides what a
//! pointer sequence means lives here, so swapping in the gesture system
//! means replacing this module and the few lines in
//! [`AppRunner::handle_event`](crate::AppRunner::handle_event) that call it.

use std::collections::HashMap;

use molt_core::Offset;

/// How far, in logical pixels, a pointer may move between down and up and
/// still count as a tap. Flutter's `kTouchSlop`.
pub const TAP_SLOP: f64 = 18.0;

/// Tracks pointers that are down and reports taps.
#[derive(Clone, Debug, Default)]
pub(crate) struct TapTracker {
    /// Where each pointer that may still become a tap went down.
    down: HashMap<u64, Offset>,
}

impl TapTracker {
    /// A pointer went down at `position`.
    pub(crate) fn down(&mut self, pointer: u64, position: Offset) {
        self.down.insert(pointer, position);
    }

    /// A pointer moved. Moving beyond the slop rules out a tap.
    pub(crate) fn moved(&mut self, pointer: u64, position: Offset) {
        if let Some(&start) = self.down.get(&pointer)
            && (position - start).distance() > TAP_SLOP
        {
            self.down.remove(&pointer);
        }
    }

    /// A pointer came up. Returns the position the tap is delivered at,
    /// the down position, if the sequence was a tap. Hit testing at the
    /// down position matches Flutter, where the hit test happens on
    /// pointer down.
    pub(crate) fn up(&mut self, pointer: u64, position: Offset) -> Option<Offset> {
        let start = self.down.remove(&pointer)?;
        ((position - start).distance() <= TAP_SLOP).then_some(start)
    }

    /// The platform cancelled a pointer.
    pub(crate) fn cancel(&mut self, pointer: u64) {
        self.down.remove(&pointer);
    }

    /// Forgets every pointer, for example when the window loses focus.
    pub(crate) fn clear(&mut self) {
        self.down.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn down_up_in_place_is_a_tap_at_the_down_position() {
        let mut t = TapTracker::default();
        t.down(0, Offset::new(10.0, 10.0));
        assert_eq!(t.up(0, Offset::new(12.0, 11.0)), Some(Offset::new(10.0, 10.0)));
    }

    #[test]
    fn moving_beyond_the_slop_cancels_the_tap() {
        let mut t = TapTracker::default();
        t.down(0, Offset::ZERO);
        t.moved(0, Offset::new(TAP_SLOP + 1.0, 0.0));
        t.moved(0, Offset::ZERO);
        assert_eq!(t.up(0, Offset::ZERO), None);
    }

    #[test]
    fn up_beyond_the_slop_is_not_a_tap() {
        let mut t = TapTracker::default();
        t.down(0, Offset::ZERO);
        assert_eq!(t.up(0, Offset::new(0.0, TAP_SLOP + 0.5)), None);
    }

    #[test]
    fn pointers_are_independent_and_cancel_forgets_one() {
        let mut t = TapTracker::default();
        t.down(1, Offset::ZERO);
        t.down(2, Offset::new(50.0, 50.0));
        t.cancel(1);
        assert_eq!(t.up(1, Offset::ZERO), None);
        assert_eq!(t.up(2, Offset::new(50.0, 50.0)), Some(Offset::new(50.0, 50.0)));
    }

    #[test]
    fn up_without_down_is_ignored() {
        let mut t = TapTracker::default();
        assert_eq!(t.up(7, Offset::ZERO), None);
        t.down(7, Offset::ZERO);
        t.clear();
        assert_eq!(t.up(7, Offset::ZERO), None);
    }
}
