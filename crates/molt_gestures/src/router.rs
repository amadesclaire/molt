//! The driver: Flutter's `GestureBinding`, `PointerRouter` and arena owner
//! as one plain struct, [`GestureSystem`].
//!
//! The widget layer feeds it pointer events with the hit-test targets of each
//! down event, and the clock. It returns the recognized gestures in the order
//! Flutter would invoke the callbacks.

use std::collections::HashMap;
use std::time::Duration;

use molt_core::Affine;
use molt_core::slotmap::{SlotMap, new_key_type};

use crate::arena::{ArenaOutcome, ArenaOutcomeKind, GestureArenaManager};
use crate::details::GestureEvent;
use crate::events::{PointerEvent, PointerEventKind, PointerId};
use crate::recognizer::{GestureRecognizer, RecognizerCx, member_for, recognizer_for};

new_key_type! {
    /// Identifies a recognizer registered with a [`GestureSystem`].
    pub struct RecognizerId;
}

/// The gestures produced by one call, each tagged with its recognizer.
pub type GestureEvents = Vec<(RecognizerId, GestureEvent)>;

#[derive(Debug)]
pub(crate) struct Slot {
    /// `None` while the recognizer is being called.
    recognizer: Option<Box<dyn GestureRecognizer>>,
    /// The deadline last reported, and when it was set (for tie-breaking).
    deadline: Option<Duration>,
    deadline_seq: u64,
}

/// The state recognizers reach through [`RecognizerCx`].
#[derive(Debug, Default)]
pub(crate) struct Core {
    pub(crate) arena: GestureArenaManager,
    pub(crate) slots: SlotMap<RecognizerId, Slot>,
    /// Routes per pointer in the order they were added, with the transform
    /// each route applies. Flutter's `PointerRouter._routeMap`.
    pub(crate) routes: HashMap<PointerId, Vec<(RecognizerId, Option<Affine>)>>,
    pub(crate) output: GestureEvents,
    /// Outcomes for recognizers that were busy when they were delivered.
    parked: Vec<ArenaOutcome>,
    seq: u64,
}

impl Core {
    /// Calls `f` with the recognizer taken out of its slot and a context for
    /// it. Returns false when the recognizer is unknown or already busy.
    pub(crate) fn with_recognizer(
        &mut self,
        id: RecognizerId,
        f: impl FnOnce(&mut dyn GestureRecognizer, &mut RecognizerCx<'_>),
    ) -> bool {
        let Some(mut recognizer) = self.slots.get_mut(id).and_then(|slot| slot.recognizer.take()) else {
            return false;
        };
        f(recognizer.as_mut(), &mut RecognizerCx { core: self, id });
        let deadline = recognizer.next_deadline();
        let next_seq = self.seq + 1;
        if let Some(slot) = self.slots.get_mut(id) {
            if slot.deadline != deadline {
                slot.deadline = deadline;
                slot.deadline_seq = next_seq;
                self.seq = next_seq;
            }
            slot.recognizer = Some(recognizer);
        }
        self.deliver_parked(id);
        true
    }

    /// Delivers an arena outcome to its recognizer now, or parks it until
    /// the recognizer's current call returns.
    pub(crate) fn deliver(&mut self, outcome: ArenaOutcome) {
        let id = recognizer_for(outcome.member);
        match self.slots.get(id) {
            None => {}
            Some(slot) if slot.recognizer.is_none() => self.parked.push(outcome),
            Some(_) => {
                self.with_recognizer(id, |recognizer, cx| match outcome.kind {
                    ArenaOutcomeKind::Accepted => recognizer.accept_gesture(outcome.pointer, cx),
                    ArenaOutcomeKind::Rejected => recognizer.reject_gesture(outcome.pointer, cx),
                });
            }
        }
    }

    fn deliver_parked(&mut self, id: RecognizerId) {
        let member = member_for(id);
        while let Some(index) = self.parked.iter().position(|o| o.member == member) {
            let outcome = self.parked.remove(index);
            self.deliver(outcome);
        }
    }

    fn deliver_all(&mut self, outcomes: Vec<ArenaOutcome>) {
        for outcome in outcomes {
            self.deliver(outcome);
        }
    }

    /// Runs the queued default wins (Flutter's microtasks), one at a time.
    fn flush(&mut self) {
        while let Some(outcomes) = self.arena.flush_next() {
            self.deliver_all(outcomes);
        }
    }

    /// Routes `event` to every recognizer tracking its pointer, in the order
    /// the routes were added. Routes removed meanwhile are skipped and routes
    /// added meanwhile wait for the next event, as in Flutter.
    fn route(&mut self, event: &PointerEvent) {
        let Some(snapshot) = self.routes.get(&event.pointer).cloned() else {
            return;
        };
        for (id, transform) in snapshot {
            let still_routed = self
                .routes
                .get(&event.pointer)
                .is_some_and(|routes| routes.iter().any(|(r, _)| *r == id));
            if still_routed {
                let local = event.transformed(transform);
                self.with_recognizer(id, |recognizer, cx| recognizer.handle_event(&local, cx));
            }
        }
    }

    fn remove_routes_of(&mut self, id: RecognizerId) {
        self.routes.retain(|_, routes| {
            routes.retain(|(r, _)| *r != id);
            !routes.is_empty()
        });
    }
}

/// Owns the gesture arena, the recognizers and the pointer routes.
/// Flutter's `GestureBinding` with its `PointerRouter` and
/// `GestureArenaManager`, as a plain value.
///
/// Every public call returns the gestures it produced. Each call ends by
/// running the arena's deferred default wins (Flutter's microtasks), so the
/// returned list is complete.
///
/// # Time
///
/// The system never reads a clock. Time comes from event time stamps and
/// from [`advance_time`](Self::advance_time). Before handling an event, the
/// system fires every timer due at or before the event's time stamp, as if
/// the clock had run up to the event. The clock never goes back: an earlier
/// time does nothing.
#[derive(Debug, Default)]
pub struct GestureSystem {
    core: Core,
    now: Duration,
}

impl GestureSystem {
    /// An empty system at time zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a recognizer.
    pub fn add_recognizer(&mut self, recognizer: Box<dyn GestureRecognizer>) -> RecognizerId {
        let deadline = recognizer.next_deadline();
        self.core.seq += 1;
        let deadline_seq = self.core.seq;
        self.core.slots.insert(Slot {
            recognizer: Some(recognizer),
            deadline,
            deadline_seq,
        })
    }

    /// Disposes and removes a recognizer, even in the middle of a gesture.
    /// Flutter's `dispose`.
    ///
    /// The recognizer leaves every arena (the others may win as a result)
    /// and every route. Gestures emitted while disposing are returned; the
    /// ones tagged with `id` come from the removed recognizer.
    pub fn remove_recognizer(&mut self, id: RecognizerId) -> GestureEvents {
        self.core.with_recognizer(id, GestureRecognizer::dispose);
        self.core.slots.remove(id);
        self.core.remove_routes_of(id);
        // Leave arenas the recognizer did not resolve itself.
        let outcomes = self.core.arena.remove_member(member_for(id));
        self.core.deliver_all(outcomes);
        self.core.parked.retain(|o| recognizer_for(o.member) != id);
        self.finish()
    }

    /// Whether `id` is registered.
    pub fn contains(&self, id: RecognizerId) -> bool {
        self.core.slots.contains_key(id)
    }

    /// The recognizer `id`, if it is a `T`.
    pub fn recognizer<T: GestureRecognizer>(&self, id: RecognizerId) -> Option<&T> {
        let recognizer: &dyn GestureRecognizer = self.core.slots.get(id)?.recognizer.as_deref()?;
        (recognizer as &dyn std::any::Any).downcast_ref::<T>()
    }

    /// The recognizer `id`, if it is a `T`, for changing its settings.
    pub fn recognizer_mut<T: GestureRecognizer>(&mut self, id: RecognizerId) -> Option<&mut T> {
        let recognizer: &mut dyn GestureRecognizer =
            self.core.slots.get_mut(id)?.recognizer.as_deref_mut()?;
        (recognizer as &mut dyn std::any::Any).downcast_mut::<T>()
    }

    /// A pointer went down (or a trackpad pan/zoom started) on `targets`:
    /// the recognizers found along the hit-test path, deepest first.
    ///
    /// As in Flutter's hit-test dispatch, each target's `add_pointer` runs in
    /// order, then the event is routed to every recognizer that started
    /// tracking the pointer, then the pointer's arena closes.
    ///
    /// Any other event kind is handled by [`pointer_event`](Self::pointer_event)
    /// and `targets` is ignored.
    pub fn pointer_down(&mut self, event: &PointerEvent, targets: &[RecognizerId]) -> GestureEvents {
        let targets: Vec<(RecognizerId, Option<Affine>)> = targets.iter().map(|&id| (id, None)).collect();
        self.pointer_down_transformed(event, &targets)
    }

    /// [`pointer_down`](Self::pointer_down) with a global-to-local transform
    /// per target, as hit-test entries carry in Flutter. Each recognizer gets
    /// the event in its target's coordinates, now and for the rest of the
    /// pointer's events.
    pub fn pointer_down_transformed(
        &mut self,
        event: &PointerEvent,
        targets: &[(RecognizerId, Option<Affine>)],
    ) -> GestureEvents {
        let pan_zoom = match event.kind {
            PointerEventKind::Down => false,
            PointerEventKind::PanZoomStart => true,
            _ => return self.pointer_event(event),
        };
        self.fire_due(event.time_stamp);
        for &(id, transform) in targets {
            let local = event.transformed(transform);
            self.core.with_recognizer(id, |recognizer, cx| {
                if pan_zoom {
                    recognizer.add_pointer_pan_zoom(&local, cx);
                } else {
                    recognizer.add_pointer(&local, cx);
                }
            });
        }
        self.core.route(event);
        let outcomes = self.core.arena.close(event.pointer);
        self.core.deliver_all(outcomes);
        self.finish()
    }

    /// Any pointer event other than a down: routed to the recognizers
    /// tracking the pointer. On up (and pan/zoom end) the pointer's arena is
    /// then swept. Events for pointers nobody tracks are ignored.
    ///
    /// Down and pan/zoom start events are handled as
    /// [`pointer_down`](Self::pointer_down) with no targets.
    ///
    /// On cancel, Flutter leaves an arena that no recognizer resolved in
    /// place forever. molt drops it, without notifying anyone, once the
    /// pointer has no routes left.
    pub fn pointer_event(&mut self, event: &PointerEvent) -> GestureEvents {
        match event.kind {
            PointerEventKind::Down | PointerEventKind::PanZoomStart => return self.pointer_down(event, &[]),
            _ => {}
        }
        self.fire_due(event.time_stamp);
        self.core.route(event);
        match event.kind {
            PointerEventKind::Up | PointerEventKind::PanZoomEnd => {
                let outcomes = self.core.arena.sweep(event.pointer);
                self.core.deliver_all(outcomes);
            }
            PointerEventKind::Cancel => {
                self.core.flush();
                if !self.core.routes.contains_key(&event.pointer) {
                    self.core.arena.discard(event.pointer);
                }
            }
            _ => {}
        }
        self.finish()
    }

    /// Moves the clock to `now` and fires every timer due at or before it,
    /// earliest first. An earlier time than the current one does nothing.
    pub fn advance_time(&mut self, now: Duration) -> GestureEvents {
        self.fire_due(now);
        self.finish()
    }

    /// The earliest pending timer of any recognizer.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.core
            .slots
            .values()
            .filter_map(|slot| slot.recognizer.as_ref().and_then(|r| r.next_deadline()))
            .min()
    }

    /// The current time: the latest time passed in.
    pub fn now(&self) -> Duration {
        self.now
    }

    /// The gesture arena, for inspection.
    pub fn arena(&self) -> &GestureArenaManager {
        &self.core.arena
    }

    /// The recognizers `pointer` is routed to, in routing order.
    pub fn routes(&self, pointer: PointerId) -> Vec<RecognizerId> {
        self.core
            .routes
            .get(&pointer)
            .map(|routes| routes.iter().map(|(id, _)| *id).collect())
            .unwrap_or_default()
    }

    /// Whether any pointer is routed to any recognizer.
    pub fn has_routes(&self) -> bool {
        !self.core.routes.is_empty()
    }

    /// Fires due timers up to `now`. Ties fire in the order the deadlines
    /// were set, like Dart timers of equal deadline.
    fn fire_due(&mut self, now: Duration) {
        if now < self.now {
            return;
        }
        self.now = now;
        let mut stuck: Vec<RecognizerId> = Vec::new();
        loop {
            let next = self
                .core
                .slots
                .iter()
                .filter(|(id, _)| !stuck.contains(id))
                .filter_map(|(id, slot)| {
                    let deadline = slot.recognizer.as_ref()?.next_deadline()?;
                    // A deadline changed outside a call (through
                    // `recognizer_mut`) sorts as the newest.
                    let seq = if slot.deadline == Some(deadline) {
                        slot.deadline_seq
                    } else {
                        u64::MAX
                    };
                    (deadline <= now).then_some((deadline, seq, id))
                })
                .min_by_key(|&(deadline, seq, _)| (deadline, seq));
            let Some((deadline, _, id)) = next else {
                break;
            };
            self.core
                .with_recognizer(id, |recognizer, cx| recognizer.handle_timeout(now, cx));
            let after = self
                .core
                .slots
                .get(id)
                .and_then(|s| s.recognizer.as_ref()?.next_deadline());
            if after == Some(deadline) {
                // The recognizer did not clear its deadline. Skip it rather
                // than loop forever.
                stuck.push(id);
            }
            self.core.flush();
        }
    }

    fn finish(&mut self) -> GestureEvents {
        self.core.flush();
        std::mem::take(&mut self.core.output)
    }
}

#[cfg(test)]
mod tests {
    use molt_core::Offset;

    use super::*;
    use crate::arena::GestureDisposition;
    use crate::details::GestureButton;
    use crate::recognizer::dispatch_outcomes;
    use crate::test_util::{ms, names};
    use crate::{
        ArenaEntry, DoubleTapGestureRecognizer, EagerGestureRecognizer, HorizontalDragGestureRecognizer,
        LongPressGestureRecognizer, PanGestureRecognizer, ScaleGestureRecognizer, TapGestureRecognizer,
        TestPointer, VerticalDragGestureRecognizer,
    };

    fn assert_clean(system: &GestureSystem) {
        assert!(system.arena().is_empty(), "arena leak: {:?}", system.arena());
        assert!(!system.has_routes());
        assert_eq!(system.next_deadline(), None);
    }

    #[test]
    fn events_for_unknown_pointers_and_recognizers_are_ignored() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let mut p = TestPointer::new(9);
        assert!(
            system
                .pointer_event(&p.move_to(Offset::new(1.0, 1.0), ms(0)))
                .is_empty()
        );
        assert!(system.pointer_event(&p.up(ms(1))).is_empty());
        assert!(system.pointer_event(&p.cancel(ms(2))).is_empty());
        let hover = PointerEvent::new(PointerEventKind::Hover, PointerId(3), Offset::ZERO, ms(3));
        assert!(system.pointer_event(&hover).is_empty());
        // A removed recognizer in the targets is skipped.
        system.remove_recognizer(tap);
        assert!(!system.contains(tap));
        assert!(
            system
                .pointer_down(&p.down(Offset::ZERO, ms(4)), &[tap])
                .is_empty()
        );
        assert!(system.pointer_event(&p.up(ms(5))).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn down_through_pointer_event_and_other_kinds_through_pointer_down() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        // A down with no targets reaches nobody.
        assert!(system.pointer_event(&p.down(Offset::ZERO, ms(0))).is_empty());
        assert!(system.pointer_down(&p.up(ms(1)), &[tap]).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn removing_a_competitor_mid_gesture_lets_the_other_win() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, drag]);
        let out = system.remove_recognizer(drag);
        assert_eq!(names(&out), vec![(drag, "DragCancel"), (tap, "TapDown")]);
        assert_eq!(system.routes(p.pointer), vec![tap]);
        let out = system.pointer_event(&p.up(ms(10)));
        assert_eq!(names(&out), vec![(tap, "TapUp"), (tap, "Tap")]);
        assert_clean(&system);
    }

    #[test]
    fn removing_a_winning_tap_cancels_it() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap]);
        let out = system.remove_recognizer(tap);
        assert_eq!(names(&out), vec![(tap, "TapCancel")]);
        assert!(system.pointer_event(&p.up(ms(10))).is_empty());
        assert_clean(&system);
    }

    #[test]
    fn removing_a_double_tap_releases_its_held_arena() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let double = system.add_recognizer(Box::new(DoubleTapGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[tap, double]);
        system.pointer_event(&p.up(ms(10)));
        assert!(system.arena().is_held(p.pointer));
        let out = system.remove_recognizer(double);
        assert_eq!(names(&out), vec![(tap, "TapDown"), (tap, "TapUp"), (tap, "Tap")]);
        assert_clean(&system);
    }

    #[test]
    fn removing_recognizers_mid_gesture_never_leaks() {
        for victim in 0..7 {
            let mut system = GestureSystem::new();
            let ids = all_recognizers(&mut system);
            let mut p1 = TestPointer::new(1);
            let mut p2 = TestPointer::new(2);
            system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &ids);
            system.pointer_down(&p2.down(Offset::new(30.0, 0.0), ms(5)), &ids);
            system.pointer_event(&p1.move_by(Offset::new(3.0, 3.0), ms(10)));
            system.remove_recognizer(ids[victim]);
            for &id in &ids {
                if id != ids[victim] {
                    system.remove_recognizer(id);
                }
            }
            system.pointer_event(&p1.up(ms(20)));
            system.pointer_event(&p2.up(ms(30)));
            system.advance_time(ms(10_000));
            assert_clean(&system);
        }
    }

    fn all_recognizers(system: &mut GestureSystem) -> Vec<RecognizerId> {
        vec![
            system.add_recognizer(Box::new(TapGestureRecognizer::new())),
            system.add_recognizer(Box::new(DoubleTapGestureRecognizer::new())),
            system.add_recognizer(Box::new(LongPressGestureRecognizer::new())),
            system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new())),
            system.add_recognizer(Box::new(HorizontalDragGestureRecognizer::new())),
            system.add_recognizer(Box::new(PanGestureRecognizer::new())),
            system.add_recognizer(Box::new(ScaleGestureRecognizer::new())),
        ]
    }

    fn single(index: usize) -> Box<dyn GestureRecognizer> {
        match index {
            0 => Box::new(TapGestureRecognizer::new()),
            1 => Box::new(DoubleTapGestureRecognizer::new()),
            2 => Box::new(LongPressGestureRecognizer::new()),
            3 => Box::new(VerticalDragGestureRecognizer::new()),
            4 => Box::new(HorizontalDragGestureRecognizer::new()),
            5 => Box::new(PanGestureRecognizer::new()),
            6 => Box::new(ScaleGestureRecognizer::new()),
            _ => Box::new(EagerGestureRecognizer::new()),
        }
    }

    #[test]
    fn cancel_mid_gesture_cleans_up_every_recognizer() {
        // Each recognizer alone, at several points of a gesture.
        for index in 0..8 {
            for cancel_at in [5_u64, 50, 150, 600] {
                let mut system = GestureSystem::new();
                let id = system.add_recognizer(single(index));
                let mut p = TestPointer::new(1);
                system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[id]);
                system.pointer_event(&p.move_by(Offset::new(0.0, 4.0), ms(1)));
                if cancel_at > 100 {
                    system.pointer_event(&p.move_by(Offset::new(0.0, 40.0), ms(100)));
                }
                system.pointer_event(&p.cancel(ms(cancel_at)));
                system.advance_time(ms(5_000));
                assert_clean(&system);
            }
        }
        // All of them competing, with a second pointer.
        for cancel_at in [5_u64, 50, 150, 600] {
            let mut system = GestureSystem::new();
            let ids = all_recognizers(&mut system);
            let mut p1 = TestPointer::new(1);
            let mut p2 = TestPointer::new(2);
            system.pointer_down(&p1.down(Offset::ZERO, ms(0)), &ids);
            system.pointer_down(&p2.down(Offset::new(10.0, 0.0), ms(1)), &ids);
            system.pointer_event(&p1.move_by(Offset::new(0.0, 4.0), ms(2)));
            system.pointer_event(&p1.cancel(ms(cancel_at)));
            system.pointer_event(&p2.cancel(ms(cancel_at + 1)));
            system.advance_time(ms(5_000));
            assert_clean(&system);
        }
    }

    #[test]
    fn complete_gestures_leave_nothing_behind() {
        for index in 0..8 {
            let mut system = GestureSystem::new();
            let id = system.add_recognizer(single(index));
            let mut p = TestPointer::new(1);
            system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[id]);
            for i in 1..=10_u64 {
                system.pointer_event(&p.move_by(Offset::new(5.0, 5.0), ms(i * 70)));
            }
            system.pointer_event(&p.up(ms(800)));
            system.advance_time(ms(5_000));
            assert_clean(&system);
        }
    }

    #[test]
    fn deadlines_fire_in_order_and_time_never_goes_back() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let long = system.add_recognizer(Box::new(LongPressGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.pointer_down(&p.down(Offset::ZERO, ms(1000)), &[tap, long]);
        assert_eq!(system.next_deadline(), Some(ms(1100)));
        assert!(system.advance_time(ms(1050)).is_empty());
        assert_eq!(system.now(), ms(1050));
        assert_eq!(system.next_deadline(), Some(ms(1100)));
        // Both deadlines at once: they fire earliest first.
        let out = system.advance_time(ms(2000));
        assert_eq!(
            names(&out),
            vec![
                (tap, "TapDown"),
                (tap, "TapCancel"),
                (long, "LongPressStart"),
                (long, "LongPress")
            ]
        );
        assert_eq!(system.next_deadline(), None);
        // Going back in time does nothing.
        assert!(system.advance_time(ms(10)).is_empty());
        assert_eq!(system.now(), ms(2000));
    }

    #[test]
    fn earlier_advance_does_not_fire_a_pending_deadline() {
        let mut system = GestureSystem::new();
        let tap = system.add_recognizer(Box::new(TapGestureRecognizer::new()));
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        let mut p = TestPointer::new(1);
        system.advance_time(ms(500));
        system.pointer_down(&p.down(Offset::ZERO, ms(500)), &[tap, drag]);
        assert!(system.advance_time(ms(100)).is_empty());
        assert!(system.advance_time(ms(599)).is_empty());
        assert_eq!(names(&system.advance_time(ms(600))), vec![(tap, "TapDown")]);
    }

    #[test]
    fn downcast_and_configure() {
        let mut system = GestureSystem::new();
        let drag = system.add_recognizer(Box::new(VerticalDragGestureRecognizer::new()));
        assert!(system.recognizer::<TapGestureRecognizer>(drag).is_none());
        let r = system
            .recognizer_mut::<VerticalDragGestureRecognizer>(drag)
            .unwrap();
        r.drag_start_behavior = crate::DragStartBehavior::Down;
        assert_eq!(
            system
                .recognizer::<VerticalDragGestureRecognizer>(drag)
                .unwrap()
                .drag_start_behavior,
            crate::DragStartBehavior::Down
        );
    }

    /// Never clears its deadline.
    #[derive(Debug)]
    struct Stuck;

    impl GestureRecognizer for Stuck {
        fn add_pointer(&mut self, _: &PointerEvent, _: &mut RecognizerCx<'_>) {}
        fn handle_event(&mut self, _: &PointerEvent, _: &mut RecognizerCx<'_>) {}
        fn accept_gesture(&mut self, _: PointerId, _: &mut RecognizerCx<'_>) {}
        fn reject_gesture(&mut self, _: PointerId, _: &mut RecognizerCx<'_>) {}
        fn next_deadline(&self) -> Option<Duration> {
            Some(ms(10))
        }
        fn dispose(&mut self, _: &mut RecognizerCx<'_>) {}
    }

    #[test]
    fn a_recognizer_that_keeps_its_deadline_does_not_hang() {
        let mut system = GestureSystem::new();
        system.add_recognizer(Box::new(Stuck));
        assert!(system.advance_time(ms(100)).is_empty());
        assert_eq!(system.next_deadline(), Some(ms(10)));
    }

    /// Joins arenas on down; on a move, accepts every entry when `accept_on_move` is
    /// set; on rejection, accepts every remaining entry. Emits `Tap` on
    /// acceptance and `TapCancel` on rejection.
    #[derive(Debug, Default)]
    struct Probe {
        accept_on_move: bool,
        entries: Vec<ArenaEntry>,
    }

    impl Probe {
        fn accept_all(&mut self, cx: &mut RecognizerCx<'_>) {
            for entry in std::mem::take(&mut self.entries) {
                let outcomes = cx.resolve(entry, GestureDisposition::Accepted);
                dispatch_outcomes(self, outcomes, cx);
            }
        }
    }

    impl GestureRecognizer for Probe {
        fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
            cx.add_route(event.pointer, event.transform);
            self.entries.push(cx.add_to_arena(event.pointer));
        }
        fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
            if event.kind == PointerEventKind::Move && self.accept_on_move {
                self.accept_all(cx);
            }
            if event.is_end() {
                cx.remove_route(event.pointer);
            }
        }
        fn accept_gesture(&mut self, _: PointerId, cx: &mut RecognizerCx<'_>) {
            cx.emit(GestureEvent::Tap {
                button: GestureButton::Primary,
            });
        }
        fn reject_gesture(&mut self, _: PointerId, cx: &mut RecognizerCx<'_>) {
            cx.emit(GestureEvent::TapCancel {
                button: GestureButton::Primary,
            });
            self.accept_all(cx);
        }
        fn dispose(&mut self, _: &mut RecognizerCx<'_>) {}
    }

    #[test]
    fn outcomes_for_a_busy_recognizer_are_delivered_when_it_returns() {
        let mut system = GestureSystem::new();
        let a = system.add_recognizer(Box::new(Probe {
            accept_on_move: true,
            entries: Vec::new(),
        }));
        let b = system.add_recognizer(Box::new(Probe::default()));
        let mut p = TestPointer::new(1);
        let mut q = TestPointer::new(2);
        system.pointer_down(&p.down(Offset::ZERO, ms(0)), &[b, a]);
        system.pointer_down(&q.down(Offset::ZERO, ms(1)), &[a, b]);
        let out = system.pointer_event(&p.move_by(Offset::new(1.0, 0.0), ms(2)));
        // A accepts p: B loses p and, in its rejection, accepts q, which
        // rejects A while A is still on the stack. Flutter would call A
        // re-entrantly between B's cancel and B's tap; molt delivers it once
        // A's call returns.
        assert_eq!(
            names(&out),
            vec![(b, "TapCancel"), (b, "Tap"), (a, "Tap"), (a, "TapCancel")]
        );
        assert!(system.arena().is_empty());
    }
}
