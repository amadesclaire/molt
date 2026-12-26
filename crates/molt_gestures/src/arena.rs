//! The gesture arena, ported from Flutter's `gestures/arena.dart`.
//!
//! Recognizers that want a pointer's gesture join that pointer's arena. The
//! arena decides which one wins. Flutter tells members the result by calling
//! `acceptGesture` and `rejectGesture` on them. molt has no callbacks: every
//! operation returns the [`ArenaOutcome`]s it produces, in exactly the order
//! Flutter would make those calls, and the owner delivers them.
//!
//! # Deferred resolution
//!
//! Flutter's `_tryToResolveArena` does not resolve a closed arena with a
//! single remaining member right away: it schedules `_resolveByDefault` as a
//! microtask, so the member wins after the current event has been fully
//! dispatched. molt queues that step instead. These are the only deferred
//! outcomes:
//!
//! - [`close`](GestureArenaManager::close) of an arena with exactly one member;
//! - a [`resolve`](GestureArenaManager::resolve) rejection, or a rejection
//!   through [`remove_member`](GestureArenaManager::remove_member), that
//!   leaves exactly one member in a closed arena.
//!
//! Each queues one default win, which the owner runs with
//! [`flush_next`](GestureArenaManager::flush_next) (one at a time, delivering
//! each result before the next, as microtasks run) or
//! [`flush`](GestureArenaManager::flush) after dispatching the event. A queued
//! default win does nothing if the arena was resolved in the meantime (by an
//! acceptance, a sweep or a release). Everything else (eager winners, sweeps,
//! acceptances in a closed arena, rejections) resolves immediately.
//!
//! Held arenas: as in Flutter, holding only defers a sweep. A default win or
//! an acceptance still resolves a held arena.

use std::collections::{HashMap, VecDeque};

use crate::events::PointerId;

/// Identifies an arena member. The owner chooses the numbers.
/// [`GestureSystem`](crate::GestureSystem) derives them from recognizer ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ArenaMemberId(pub u64);

/// Whether a member wants to win or leave. Flutter's `GestureDisposition`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GestureDisposition {
    /// The member claims the gesture.
    Accepted,
    /// The member gives up.
    Rejected,
}

/// Which notification a member gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArenaOutcomeKind {
    /// Flutter's `acceptGesture`: the member won the pointer.
    Accepted,
    /// Flutter's `rejectGesture`: the member lost the pointer.
    Rejected,
}

/// One `acceptGesture` or `rejectGesture` call that Flutter would make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArenaOutcome {
    /// The member to notify.
    pub member: ArenaMemberId,
    /// The arena's pointer.
    pub pointer: PointerId,
    /// Win or loss.
    pub kind: ArenaOutcomeKind,
}

impl ArenaOutcome {
    fn accepted(member: ArenaMemberId, pointer: PointerId) -> Self {
        Self {
            member,
            pointer,
            kind: ArenaOutcomeKind::Accepted,
        }
    }

    fn rejected(member: ArenaMemberId, pointer: PointerId) -> Self {
        Self {
            member,
            pointer,
            kind: ArenaOutcomeKind::Rejected,
        }
    }
}

/// A member's ticket for one arena. Flutter's `GestureArenaEntry`.
///
/// The entry remembers which arena instance it belongs to, so resolving an
/// entry after its arena is gone is a no-op even if a new arena for the same
/// pointer id exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArenaEntry {
    /// The arena's pointer.
    pub pointer: PointerId,
    /// The member that joined.
    pub member: ArenaMemberId,
    generation: u64,
}

#[derive(Clone, Debug)]
struct GestureArena {
    members: Vec<ArenaMemberId>,
    is_open: bool,
    is_held: bool,
    has_pending_sweep: bool,
    eager_winner: Option<ArenaMemberId>,
    generation: u64,
}

/// All arenas, one per pointer. Flutter's `GestureArenaManager`.
#[derive(Clone, Debug, Default)]
pub struct GestureArenaManager {
    arenas: HashMap<PointerId, GestureArena>,
    pending: VecDeque<(PointerId, u64)>,
    next_generation: u64,
}

impl GestureArenaManager {
    /// No arenas.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `member` to the arena for `pointer`, creating the arena if needed.
    ///
    /// Flutter asserts that the arena is still open. molt, like Flutter in
    /// release mode, adds the member anyway.
    pub fn add(&mut self, pointer: PointerId, member: ArenaMemberId) -> ArenaEntry {
        if !self.arenas.contains_key(&pointer) {
            self.next_generation += 1;
            self.arenas.insert(
                pointer,
                GestureArena {
                    members: Vec::new(),
                    is_open: true,
                    is_held: false,
                    has_pending_sweep: false,
                    eager_winner: None,
                    generation: self.next_generation,
                },
            );
        }
        let generation = self.arenas.get_mut(&pointer).map_or(0, |arena| {
            arena.members.push(member);
            arena.generation
        });
        ArenaEntry {
            pointer,
            member,
            generation,
        }
    }

    /// Prevents new members from joining and tries to resolve the arena.
    ///
    /// An eager winner wins now. A single member wins by default once the
    /// pending queue is flushed. An empty arena is removed.
    pub fn close(&mut self, pointer: PointerId) -> Vec<ArenaOutcome> {
        let Some(arena) = self.arenas.get_mut(&pointer) else {
            return Vec::new();
        };
        arena.is_open = false;
        self.try_to_resolve_arena(pointer)
    }

    /// Forces the arena to resolve: the first member wins, the others lose.
    /// Flutter calls this on pointer up.
    ///
    /// A held arena records the sweep and runs it on
    /// [`release`](Self::release) instead.
    pub fn sweep(&mut self, pointer: PointerId) -> Vec<ArenaOutcome> {
        let Some(arena) = self.arenas.get_mut(&pointer) else {
            return Vec::new();
        };
        if arena.is_held {
            arena.has_pending_sweep = true;
            return Vec::new();
        }
        let Some(arena) = self.arenas.remove(&pointer) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(arena.members.len());
        if let Some((&first, rest)) = arena.members.split_first() {
            out.push(ArenaOutcome::accepted(first, pointer));
            out.extend(rest.iter().map(|&m| ArenaOutcome::rejected(m, pointer)));
        }
        out
    }

    /// Defers sweeps of the arena until [`release`](Self::release). The double
    /// tap recognizer uses this to keep a first tap undecided.
    pub fn hold(&mut self, pointer: PointerId) {
        if let Some(arena) = self.arenas.get_mut(&pointer) {
            arena.is_held = true;
        }
    }

    /// Undoes [`hold`](Self::hold) and runs a sweep recorded meanwhile.
    pub fn release(&mut self, pointer: PointerId) -> Vec<ArenaOutcome> {
        let Some(arena) = self.arenas.get_mut(&pointer) else {
            return Vec::new();
        };
        arena.is_held = false;
        if arena.has_pending_sweep {
            self.sweep(pointer)
        } else {
            Vec::new()
        }
    }

    /// A member accepts or rejects the gesture. Flutter's `_resolve`.
    ///
    /// Rejection removes the member and notifies it (Flutter notifies even a
    /// member that was not in the arena), then retries resolving a closed
    /// arena. Acceptance in an open arena makes the member the eager winner
    /// (the first one to ask keeps it). Acceptance in a closed arena wins
    /// now: the other members lose, then the member wins.
    pub fn resolve(
        &mut self,
        pointer: PointerId,
        member: ArenaMemberId,
        disposition: GestureDisposition,
    ) -> Vec<ArenaOutcome> {
        let Some(arena) = self.arenas.get_mut(&pointer) else {
            // The arena has already resolved.
            return Vec::new();
        };
        match disposition {
            GestureDisposition::Rejected => {
                if let Some(index) = arena.members.iter().position(|&m| m == member) {
                    arena.members.remove(index);
                }
                let mut out = vec![ArenaOutcome::rejected(member, pointer)];
                if !arena.is_open {
                    out.extend(self.try_to_resolve_arena(pointer));
                }
                out
            }
            GestureDisposition::Accepted => {
                if arena.is_open {
                    arena.eager_winner.get_or_insert(member);
                    Vec::new()
                } else {
                    self.resolve_in_favor_of(pointer, member)
                }
            }
        }
    }

    /// [`resolve`](Self::resolve) through an entry. Does nothing when the
    /// entry's arena no longer exists. Flutter's `GestureArenaEntry.resolve`.
    pub fn resolve_entry(&mut self, entry: ArenaEntry, disposition: GestureDisposition) -> Vec<ArenaOutcome> {
        match self.arenas.get(&entry.pointer) {
            Some(arena) if arena.generation == entry.generation => {
                self.resolve(entry.pointer, entry.member, disposition)
            }
            _ => Vec::new(),
        }
    }

    /// Runs the oldest queued default win (Flutter's `_resolveByDefault`
    /// microtask). Returns `None` when nothing is queued.
    ///
    /// The owner must deliver the returned outcomes before running the next
    /// one, since delivery can change the arenas.
    pub fn flush_next(&mut self) -> Option<Vec<ArenaOutcome>> {
        let (pointer, generation) = self.pending.pop_front()?;
        let resolvable = self.arenas.get(&pointer).is_some_and(|arena| {
            arena.generation == generation && !arena.is_open && arena.members.len() == 1
        });
        if !resolvable {
            // Already resolved earlier.
            return Some(Vec::new());
        }
        let out = self
            .arenas
            .remove(&pointer)
            .and_then(|arena| arena.members.first().copied())
            .map(|member| vec![ArenaOutcome::accepted(member, pointer)])
            .unwrap_or_default();
        Some(out)
    }

    /// Runs every queued default win, including ones queued meanwhile.
    /// Use this when nothing reacts to the outcomes; otherwise use
    /// [`flush_next`](Self::flush_next).
    pub fn flush(&mut self) -> Vec<ArenaOutcome> {
        let mut out = Vec::new();
        while let Some(next) = self.flush_next() {
            out.extend(next);
        }
        out
    }

    /// Whether default wins are queued.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Rejects `member` in every arena it belongs to, in pointer order.
    /// Used when a member goes away mid-gesture.
    pub fn remove_member(&mut self, member: ArenaMemberId) -> Vec<ArenaOutcome> {
        let mut pointers: Vec<PointerId> = self
            .arenas
            .iter()
            .filter(|(_, arena)| arena.members.contains(&member))
            .map(|(&pointer, _)| pointer)
            .collect();
        pointers.sort_unstable();
        let mut out = Vec::new();
        for pointer in pointers {
            out.extend(self.resolve(pointer, member, GestureDisposition::Rejected));
        }
        out
    }

    /// Drops the arena for `pointer` without notifying anyone.
    pub fn discard(&mut self, pointer: PointerId) {
        self.arenas.remove(&pointer);
    }

    /// Whether an arena exists for `pointer`.
    pub fn contains(&self, pointer: PointerId) -> bool {
        self.arenas.contains_key(&pointer)
    }

    /// The members of the arena for `pointer`, in joining order.
    pub fn members(&self, pointer: PointerId) -> Option<&[ArenaMemberId]> {
        self.arenas.get(&pointer).map(|arena| arena.members.as_slice())
    }

    /// Whether the arena for `pointer` is still open.
    pub fn is_open(&self, pointer: PointerId) -> bool {
        self.arenas.get(&pointer).is_some_and(|arena| arena.is_open)
    }

    /// Whether the arena for `pointer` is held.
    pub fn is_held(&self, pointer: PointerId) -> bool {
        self.arenas.get(&pointer).is_some_and(|arena| arena.is_held)
    }

    /// The number of unresolved arenas.
    pub fn len(&self) -> usize {
        self.arenas.len()
    }

    /// Whether every arena has resolved.
    pub fn is_empty(&self) -> bool {
        self.arenas.is_empty()
    }

    fn try_to_resolve_arena(&mut self, pointer: PointerId) -> Vec<ArenaOutcome> {
        let Some(arena) = self.arenas.get(&pointer) else {
            return Vec::new();
        };
        match arena.members.len() {
            0 => {
                self.arenas.remove(&pointer);
                Vec::new()
            }
            1 => {
                self.pending.push_back((pointer, arena.generation));
                Vec::new()
            }
            _ => match arena.eager_winner {
                Some(winner) => self.resolve_in_favor_of(pointer, winner),
                None => Vec::new(),
            },
        }
    }

    fn resolve_in_favor_of(&mut self, pointer: PointerId, member: ArenaMemberId) -> Vec<ArenaOutcome> {
        let Some(arena) = self.arenas.remove(&pointer) else {
            return Vec::new();
        };
        let mut out: Vec<ArenaOutcome> = arena
            .members
            .iter()
            .filter(|&&m| m != member)
            .map(|&m| ArenaOutcome::rejected(m, pointer))
            .collect();
        out.push(ArenaOutcome::accepted(member, pointer));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: PointerId = PointerId(1);
    const A: ArenaMemberId = ArenaMemberId(10);
    const B: ArenaMemberId = ArenaMemberId(20);
    const C: ArenaMemberId = ArenaMemberId(30);

    fn acc(m: ArenaMemberId) -> ArenaOutcome {
        ArenaOutcome::accepted(m, P)
    }

    fn rej(m: ArenaMemberId) -> ArenaOutcome {
        ArenaOutcome::rejected(m, P)
    }

    #[test]
    fn sole_member_wins_by_default_after_flush() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        assert!(arena.close(P).is_empty());
        assert!(arena.has_pending());
        assert!(arena.contains(P));
        assert_eq!(arena.flush(), vec![acc(A)]);
        assert!(arena.is_empty());
        assert!(!arena.has_pending());
    }

    #[test]
    fn closing_an_empty_or_unknown_arena() {
        let mut arena = GestureArenaManager::new();
        assert!(arena.close(P).is_empty());
        let e = arena.add(P, A);
        arena.resolve_entry(e, GestureDisposition::Rejected);
        assert!(arena.contains(P));
        assert!(arena.close(P).is_empty());
        assert!(arena.is_empty());
        assert!(!arena.has_pending());
    }

    #[test]
    fn eager_winner_wins_on_close() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        let b = arena.add(P, B);
        arena.add(P, C);
        assert!(arena.resolve_entry(b, GestureDisposition::Accepted).is_empty());
        // A later eager acceptance does not replace the first.
        assert!(arena.resolve(P, C, GestureDisposition::Accepted).is_empty());
        assert!(arena.is_open(P));
        assert_eq!(arena.close(P), vec![rej(A), rej(C), acc(B)]);
        assert!(arena.is_empty());
    }

    #[test]
    fn acceptance_in_closed_arena_wins_now() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.add(P, C);
        assert!(arena.close(P).is_empty());
        assert_eq!(
            arena.resolve(P, B, GestureDisposition::Accepted),
            vec![rej(A), rej(C), acc(B)]
        );
        assert!(arena.resolve(P, A, GestureDisposition::Accepted).is_empty());
    }

    #[test]
    fn rejection_leaving_one_member_defers_the_win() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.close(P);
        assert_eq!(arena.resolve(P, A, GestureDisposition::Rejected), vec![rej(A)]);
        assert_eq!(arena.members(P), Some(&[B][..]));
        assert_eq!(arena.flush(), vec![acc(B)]);
    }

    #[test]
    fn rejection_in_open_arena_does_not_resolve() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        assert_eq!(arena.resolve(P, A, GestureDisposition::Rejected), vec![rej(A)]);
        assert!(!arena.has_pending());
        arena.close(P);
        assert_eq!(arena.flush(), vec![acc(B)]);
    }

    #[test]
    fn rejecting_the_last_member_removes_the_arena() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.close(P);
        assert_eq!(arena.resolve(P, A, GestureDisposition::Rejected), vec![rej(A)]);
        assert!(arena.is_empty());
        // The queued default win finds nothing.
        assert!(arena.flush().is_empty());
    }

    #[test]
    fn rejection_notifies_even_non_members() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        assert_eq!(arena.resolve(P, C, GestureDisposition::Rejected), vec![rej(C)]);
        assert_eq!(arena.members(P), Some(&[A][..]));
    }

    #[test]
    fn sweep_picks_the_first_member() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.add(P, C);
        arena.close(P);
        assert_eq!(arena.sweep(P), vec![acc(A), rej(B), rej(C)]);
        assert!(arena.sweep(P).is_empty());
    }

    #[test]
    fn sweep_after_default_win_is_a_no_op() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.close(P);
        // The sweep runs before the microtask: it resolves the arena itself.
        assert_eq!(arena.sweep(P), vec![acc(A)]);
        assert!(arena.flush().is_empty());
    }

    #[test]
    fn held_arena_defers_sweep_until_release() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.close(P);
        arena.hold(P);
        assert!(arena.is_held(P));
        assert!(arena.sweep(P).is_empty());
        assert!(arena.contains(P));
        assert_eq!(arena.release(P), vec![acc(A), rej(B)]);
        assert!(arena.is_empty());
    }

    #[test]
    fn release_without_pending_sweep_does_nothing() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.close(P);
        arena.hold(P);
        assert!(arena.release(P).is_empty());
        assert!(!arena.is_held(P));
        assert_eq!(arena.sweep(P), vec![acc(A), rej(B)]);
    }

    #[test]
    fn held_arena_still_resolves_by_acceptance_and_default() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.close(P);
        arena.hold(P);
        assert_eq!(
            arena.resolve(P, B, GestureDisposition::Accepted),
            vec![rej(A), acc(B)]
        );

        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.close(P);
        arena.hold(P);
        arena.sweep(P);
        // Rejection leaves one member: Flutter's default win ignores the hold.
        assert_eq!(arena.resolve(P, B, GestureDisposition::Rejected), vec![rej(B)]);
        assert_eq!(arena.flush(), vec![acc(A)]);
        assert!(arena.release(P).is_empty());
    }

    #[test]
    fn release_before_flush_wins_the_race() {
        // The double tap timeout case: reject, then release, then the
        // microtask runs and finds the arena gone.
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.add(P, B);
        arena.close(P);
        arena.hold(P);
        arena.sweep(P);
        assert_eq!(arena.resolve(P, B, GestureDisposition::Rejected), vec![rej(B)]);
        assert_eq!(arena.release(P), vec![acc(A)]);
        assert_eq!(arena.flush_next(), Some(vec![]));
        assert_eq!(arena.flush_next(), None);
    }

    #[test]
    fn stale_entries_do_not_touch_a_new_arena() {
        let mut arena = GestureArenaManager::new();
        let old = arena.add(P, A);
        arena.close(P);
        arena.flush();
        arena.add(P, B);
        arena.add(P, A);
        arena.close(P);
        assert!(arena.resolve_entry(old, GestureDisposition::Accepted).is_empty());
        assert_eq!(arena.members(P), Some(&[B, A][..]));
    }

    #[test]
    fn stale_default_win_does_not_resolve_a_new_arena() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        arena.close(P);
        // Resolved before the microtask, then the pointer id is reused.
        arena.sweep(P);
        arena.add(P, B);
        arena.close(P);
        assert_eq!(arena.flush_next(), Some(vec![]));
        assert_eq!(arena.flush_next(), Some(vec![acc(B)]));
    }

    #[test]
    fn default_wins_run_in_queue_order() {
        let q = PointerId(2);
        let mut arena = GestureArenaManager::new();
        arena.add(q, B);
        arena.add(P, A);
        arena.close(q);
        arena.close(P);
        assert_eq!(arena.flush(), vec![ArenaOutcome::accepted(B, q), acc(A)]);
    }

    #[test]
    fn remove_member_rejects_everywhere() {
        let q = PointerId(2);
        let mut arena = GestureArenaManager::new();
        arena.add(q, A);
        arena.add(q, B);
        arena.add(P, A);
        arena.add(P, C);
        arena.close(P);
        arena.close(q);
        let out = arena.remove_member(A);
        assert_eq!(out, vec![rej(A), ArenaOutcome::rejected(A, q)]);
        assert_eq!(arena.flush(), vec![acc(C), ArenaOutcome::accepted(B, q)]);
        assert!(arena.is_empty());
    }

    #[test]
    fn discard_and_inspection() {
        let mut arena = GestureArenaManager::new();
        arena.add(P, A);
        assert_eq!(arena.len(), 1);
        arena.discard(P);
        assert!(arena.is_empty());
        assert!(arena.members(P).is_none());
        assert!(!arena.is_open(P));
        arena.hold(P);
        assert!(arena.release(P).is_empty());
        assert!(arena.resolve(P, A, GestureDisposition::Rejected).is_empty());
    }
}
