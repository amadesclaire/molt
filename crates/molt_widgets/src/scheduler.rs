//! Frame callback scheduler: transient, persistent, and post-frame callbacks
//! in [`BuildOwner`], mirroring Flutter's `SchedulerBinding`.
//!
//! Each frame moves through [`SchedulerPhase`] in Flutter's order:
//!
//! 1. [`SchedulerPhase::TransientCallbacks`] inside [`BuildOwner::begin_frame`]:
//!    active tickers ([`State::on_tick`](crate::State::on_tick)) and one-shot
//!    transient callbacks registered with
//!    [`BuildOwner::schedule_frame_callback`] run in order with the frame
//!    timestamp. Callbacks scheduled during this phase wait for the next
//!    frame.
//! 2. [`SchedulerPhase::MidFrameMicrotasks`]: callbacks queued with
//!    [`BuildOwner::run_after_ticks`] and scroll notifications run before
//!    building.
//! 3. [`SchedulerPhase::PersistentCallbacks`] inside [`BuildOwner::pump`]:
//!    build, layout and paint run, followed by persistent callbacks registered
//!    with [`BuildOwner::add_persistent_frame_callback`] in registration
//!    order. Persistent callbacks do not schedule frames on their own.
//! 4. [`SchedulerPhase::PostFrameCallbacks`] at the end of [`BuildOwner::pump`]:
//!    one-shot callbacks registered with [`BuildOwner::add_post_frame_callback`]
//!    run in registration order with the frame timestamp. Callbacks registered
//!    during this phase are deferred to the next frame.
//! 5. [`SchedulerPhase::Idle`]: between frames.
//!
//! Existing post-build callbacks ([`BuildOwner::add_post_build_callback`]) and
//! after-layout hooks remain unchanged and continue to run inside the build
//! and layout loop.

use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

use crate::context::{BuildCx, EventCx, owner_of, owner_of_mut};
use crate::owner::BuildOwner;

/// The phase of the frame pipeline, like Flutter's `SchedulerPhase`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SchedulerPhase {
    /// No frame is running; idle between frames (or handling input events).
    #[default]
    Idle,
    /// Active tickers and transient frame callbacks are running inside
    /// [`BuildOwner::begin_frame`].
    TransientCallbacks,
    /// Post-tick callbacks queued during the transient phase are running
    /// before build.
    MidFrameMicrotasks,
    /// Build, layout, paint, and persistent frame callbacks are running
    /// inside [`BuildOwner::pump`].
    PersistentCallbacks,
    /// Post-frame callbacks are running at the end of [`BuildOwner::pump`].
    PostFrameCallbacks,
}

/// Identifies a scheduled transient frame callback, returned by
/// [`BuildOwner::schedule_frame_callback`] and passed to
/// [`BuildOwner::cancel_frame_callback`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FrameCallbackId(u64);

/// Identifies a registered persistent frame callback, returned by
/// [`BuildOwner::add_persistent_frame_callback`] and passed to
/// [`BuildOwner::remove_persistent_frame_callback`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PersistentFrameCallbackId(u64);

type OneShotFrameCallback = Box<dyn FnOnce(&mut EventCx<'_>, Duration)>;
type PersistentFrameCallback = Box<dyn FnMut(&mut EventCx<'_>, Duration)>;

pub(crate) struct TransientEntry {
    id: FrameCallbackId,
    callback: OneShotFrameCallback,
}

struct PersistentEntry {
    id: PersistentFrameCallbackId,
    /// `None` while the callback is currently executing, so re-entrant
    /// registration or removal never aliases it.
    callback: Option<PersistentFrameCallback>,
}

/// The owner's frame callback registries and current scheduler state.
pub(crate) struct FrameScheduler {
    next_transient_id: u64,
    next_persistent_id: u64,
    transient: Vec<TransientEntry>,
    /// IDs of callbacks already taken for the current `begin_frame` batch that
    /// have not yet started executing or been canceled.
    in_flight_transient: HashSet<FrameCallbackId>,
    persistent: Vec<PersistentEntry>,
    post_frame: Vec<OneShotFrameCallback>,
    phase: SchedulerPhase,
    current_frame_timestamp: Duration,
}

impl Default for FrameScheduler {
    fn default() -> Self {
        Self {
            next_transient_id: 1,
            next_persistent_id: 1,
            transient: Vec::new(),
            in_flight_transient: HashSet::new(),
            persistent: Vec::new(),
            post_frame: Vec::new(),
            phase: SchedulerPhase::Idle,
            current_frame_timestamp: Duration::ZERO,
        }
    }
}

impl fmt::Debug for FrameScheduler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameScheduler")
            .field("phase", &self.phase)
            .field("current_frame_timestamp", &self.current_frame_timestamp)
            .field("transient", &self.transient.len())
            .field("in_flight_transient", &self.in_flight_transient.len())
            .field("persistent", &self.persistent.len())
            .field("post_frame", &self.post_frame.len())
            .finish_non_exhaustive()
    }
}

impl BuildOwner {
    /// Schedules `f` to run once on the next [`begin_frame`](Self::begin_frame)
    /// with that frame's timestamp, in registration order, like Flutter's
    /// `SchedulerBinding.scheduleFrameCallback`.
    ///
    /// If called while `begin_frame` is already running, `f` is deferred to
    /// the following frame. Pending transient callbacks keep
    /// [`needs_frame`](Self::needs_frame) and
    /// [`has_scheduled_frame_callbacks`](Self::has_scheduled_frame_callbacks)
    /// true until they fire or are canceled with
    /// [`cancel_frame_callback`](Self::cancel_frame_callback).
    pub fn schedule_frame_callback(
        &mut self,
        f: impl FnOnce(&mut EventCx<'_>, Duration) + 'static,
    ) -> FrameCallbackId {
        let id = FrameCallbackId(self.scheduler.next_transient_id);
        self.scheduler.next_transient_id += 1;
        self.scheduler.transient.push(TransientEntry {
            id,
            callback: Box::new(f),
        });
        id
    }

    /// Cancels the transient frame callback identified by `id`, like Flutter's
    /// `SchedulerBinding.cancelFrameCallbackWithId`.
    ///
    /// Returns `true` if a pending callback was canceled (including one queued
    /// for the current `begin_frame` that has not run yet), and `false` if
    /// `id` is unknown, already ran, or was already canceled.
    pub fn cancel_frame_callback(&mut self, id: FrameCallbackId) -> bool {
        if let Some(pos) = self.scheduler.transient.iter().position(|e| e.id == id) {
            self.scheduler.transient.remove(pos);
            return true;
        }
        self.scheduler.in_flight_transient.remove(&id)
    }

    /// Whether any transient frame callbacks are waiting for the next
    /// [`begin_frame`](Self::begin_frame).
    pub fn has_scheduled_frame_callbacks(&self) -> bool {
        !self.scheduler.transient.is_empty()
    }

    /// Number of transient frame callbacks waiting for the next
    /// [`begin_frame`](Self::begin_frame).
    pub fn transient_frame_callback_count(&self) -> usize {
        self.scheduler.transient.len()
    }

    /// Registers `f` to run on every frame inside [`pump`](Self::pump), after
    /// build, layout and paint, in registration order, like Flutter's
    /// `SchedulerBinding.addPersistentFrameCallback`.
    ///
    /// Unlike Flutter, returns a [`PersistentFrameCallbackId`] so the callback
    /// can later be removed with
    /// [`remove_persistent_frame_callback`](Self::remove_persistent_frame_callback).
    /// Persistent callbacks do not schedule frames on their own. A callback
    /// added while persistent callbacks are running starts firing on the next
    /// frame.
    pub fn add_persistent_frame_callback(
        &mut self,
        f: impl FnMut(&mut EventCx<'_>, Duration) + 'static,
    ) -> PersistentFrameCallbackId {
        let id = PersistentFrameCallbackId(self.scheduler.next_persistent_id);
        self.scheduler.next_persistent_id += 1;
        self.scheduler.persistent.push(PersistentEntry {
            id,
            callback: Some(Box::new(f)),
        });
        id
    }

    /// Unregisters the persistent frame callback identified by `id`.
    ///
    /// Returns `true` if the callback was registered. Safe to call from inside
    /// a persistent callback for either itself or another callback; removing a
    /// later callback in the current frame prevents it from running in that
    /// frame too.
    pub fn remove_persistent_frame_callback(&mut self, id: PersistentFrameCallbackId) -> bool {
        if let Some(pos) = self.scheduler.persistent.iter().position(|e| e.id == id) {
            self.scheduler.persistent.remove(pos);
            true
        } else {
            false
        }
    }

    /// Number of registered persistent frame callbacks.
    pub fn persistent_frame_callback_count(&self) -> usize {
        self.scheduler.persistent.len()
    }

    /// Schedules `f` to run once at the end of the current (or next) frame
    /// inside [`pump`](Self::pump), after build, layout, paint and persistent
    /// frame callbacks, with the frame's timestamp, like Flutter's
    /// `SchedulerBinding.addPostFrameCallback`.
    ///
    /// Safe to call re-entrantly from inside a post-frame callback: callbacks
    /// added during [`SchedulerPhase::PostFrameCallbacks`] are deferred to the
    /// next frame.
    pub fn add_post_frame_callback(&mut self, f: impl FnOnce(&mut EventCx<'_>, Duration) + 'static) {
        self.scheduler.post_frame.push(Box::new(f));
    }

    /// Whether any post-frame callbacks are queued.
    pub fn has_post_frame_callbacks(&self) -> bool {
        !self.scheduler.post_frame.is_empty()
    }

    /// Number of queued post-frame callbacks.
    pub fn post_frame_callback_count(&self) -> usize {
        self.scheduler.post_frame.len()
    }

    /// The current [`SchedulerPhase`] of the frame pipeline.
    pub fn scheduler_phase(&self) -> SchedulerPhase {
        self.scheduler.phase
    }

    /// The timestamp passed to the most recent
    /// [`begin_frame`](Self::begin_frame), or [`Duration::ZERO`] before the
    /// first frame.
    pub fn current_frame_timestamp(&self) -> Duration {
        self.scheduler.current_frame_timestamp
    }

    /// Whether the owner needs another frame to run: an element is dirty
    /// ([`needs_build`](Self::needs_build)), a ticker is active
    /// ([`has_active_tickers`](Self::has_active_tickers)), a transient frame
    /// callback is scheduled
    /// ([`has_scheduled_frame_callbacks`](Self::has_scheduled_frame_callbacks)),
    /// or a post-frame callback is queued
    /// ([`has_post_frame_callbacks`](Self::has_post_frame_callbacks)).
    ///
    /// Persistent frame callbacks alone do not keep frames running.
    pub fn needs_frame(&self) -> bool {
        self.needs_build()
            || self.has_active_tickers()
            || self.has_scheduled_frame_callbacks()
            || self.has_post_frame_callbacks()
    }

    // -----------------------------------------------------------------------
    // Internal phase runners, called by `begin_frame` and `pump`.

    /// Records `timestamp`, enters [`SchedulerPhase::TransientCallbacks`], and
    /// snapshots the transient callbacks that will run in this frame.
    pub(crate) fn begin_transient_phase(&mut self, timestamp: Duration) -> Vec<TransientEntry> {
        self.scheduler.current_frame_timestamp = timestamp;
        self.scheduler.phase = SchedulerPhase::TransientCallbacks;
        let batch = std::mem::take(&mut self.scheduler.transient);
        self.scheduler.in_flight_transient.clear();
        self.scheduler
            .in_flight_transient
            .extend(batch.iter().map(|entry| entry.id));
        batch
    }

    /// Runs the snapshotted transient callbacks in registration order, skipping
    /// any canceled since the snapshot was taken.
    pub(crate) fn run_transient_frame_callbacks(&mut self, batch: Vec<TransientEntry>, timestamp: Duration) {
        for entry in batch {
            if !self.scheduler.in_flight_transient.remove(&entry.id) {
                continue;
            }
            (entry.callback)(&mut EventCx::new(self), timestamp);
        }
        self.scheduler.in_flight_transient.clear();
    }

    /// Sets the current [`SchedulerPhase`].
    pub(crate) fn set_scheduler_phase(&mut self, phase: SchedulerPhase) {
        self.scheduler.phase = phase;
    }

    /// Runs persistent frame callbacks (in
    /// [`SchedulerPhase::PersistentCallbacks`]) followed by post-frame
    /// callbacks (in [`SchedulerPhase::PostFrameCallbacks`]), then returns to
    /// [`SchedulerPhase::Idle`].
    pub(crate) fn finish_frame_callbacks(&mut self) {
        let timestamp = self.scheduler.current_frame_timestamp;
        self.scheduler.phase = SchedulerPhase::PersistentCallbacks;
        self.run_persistent_frame_callbacks(timestamp);
        self.scheduler.phase = SchedulerPhase::PostFrameCallbacks;
        self.run_post_frame_callbacks(timestamp);
        self.scheduler.phase = SchedulerPhase::Idle;
    }

    fn run_persistent_frame_callbacks(&mut self, timestamp: Duration) {
        if self.scheduler.persistent.is_empty() {
            return;
        }
        let ids: Vec<PersistentFrameCallbackId> = self.scheduler.persistent.iter().map(|e| e.id).collect();
        for id in ids {
            let Some(pos) = self.scheduler.persistent.iter().position(|e| e.id == id) else {
                continue;
            };
            let Some(mut callback) = self.scheduler.persistent[pos].callback.take() else {
                continue;
            };
            callback(&mut EventCx::new(self), timestamp);
            if let Some(entry) = self.scheduler.persistent.iter_mut().find(|e| e.id == id) {
                entry.callback = Some(callback);
            }
        }
    }

    fn run_post_frame_callbacks(&mut self, timestamp: Duration) {
        let callbacks = std::mem::take(&mut self.scheduler.post_frame);
        for callback in callbacks {
            callback(&mut EventCx::new(self), timestamp);
        }
    }
}

impl BuildCx<'_> {
    /// Schedules `f` to run once on the next [`BuildOwner::begin_frame`]. See
    /// [`BuildOwner::schedule_frame_callback`].
    pub fn schedule_frame_callback(
        &mut self,
        f: impl FnOnce(&mut EventCx<'_>, Duration) + 'static,
    ) -> FrameCallbackId {
        owner_of_mut(self).schedule_frame_callback(f)
    }

    /// Cancels a scheduled transient frame callback. See
    /// [`BuildOwner::cancel_frame_callback`].
    pub fn cancel_frame_callback(&mut self, id: FrameCallbackId) -> bool {
        owner_of_mut(self).cancel_frame_callback(id)
    }

    /// Registers a persistent frame callback. See
    /// [`BuildOwner::add_persistent_frame_callback`].
    pub fn add_persistent_frame_callback(
        &mut self,
        f: impl FnMut(&mut EventCx<'_>, Duration) + 'static,
    ) -> PersistentFrameCallbackId {
        owner_of_mut(self).add_persistent_frame_callback(f)
    }

    /// Unregisters a persistent frame callback. See
    /// [`BuildOwner::remove_persistent_frame_callback`].
    pub fn remove_persistent_frame_callback(&mut self, id: PersistentFrameCallbackId) -> bool {
        owner_of_mut(self).remove_persistent_frame_callback(id)
    }

    /// Schedules `f` to run once at the end of the current (or next) frame.
    /// See [`BuildOwner::add_post_frame_callback`].
    pub fn add_post_frame_callback(&mut self, f: impl FnOnce(&mut EventCx<'_>, Duration) + 'static) {
        owner_of_mut(self).add_post_frame_callback(f);
    }

    /// The current [`SchedulerPhase`]. See [`BuildOwner::scheduler_phase`].
    pub fn scheduler_phase(&self) -> SchedulerPhase {
        owner_of(self).scheduler_phase()
    }

    /// The current frame timestamp. See
    /// [`BuildOwner::current_frame_timestamp`].
    pub fn current_frame_timestamp(&self) -> Duration {
        owner_of(self).current_frame_timestamp()
    }
}

impl EventCx<'_> {
    /// Schedules `f` to run once on the next [`BuildOwner::begin_frame`]. See
    /// [`BuildOwner::schedule_frame_callback`].
    pub fn schedule_frame_callback(
        &mut self,
        f: impl FnOnce(&mut EventCx<'_>, Duration) + 'static,
    ) -> FrameCallbackId {
        self.owner_mut().schedule_frame_callback(f)
    }

    /// Cancels a scheduled transient frame callback. See
    /// [`BuildOwner::cancel_frame_callback`].
    pub fn cancel_frame_callback(&mut self, id: FrameCallbackId) -> bool {
        self.owner_mut().cancel_frame_callback(id)
    }

    /// Registers a persistent frame callback. See
    /// [`BuildOwner::add_persistent_frame_callback`].
    pub fn add_persistent_frame_callback(
        &mut self,
        f: impl FnMut(&mut EventCx<'_>, Duration) + 'static,
    ) -> PersistentFrameCallbackId {
        self.owner_mut().add_persistent_frame_callback(f)
    }

    /// Unregisters a persistent frame callback. See
    /// [`BuildOwner::remove_persistent_frame_callback`].
    pub fn remove_persistent_frame_callback(&mut self, id: PersistentFrameCallbackId) -> bool {
        self.owner_mut().remove_persistent_frame_callback(id)
    }

    /// Schedules `f` to run once at the end of the current (or next) frame.
    /// See [`BuildOwner::add_post_frame_callback`].
    pub fn add_post_frame_callback(&mut self, f: impl FnOnce(&mut EventCx<'_>, Duration) + 'static) {
        self.owner_mut().add_post_frame_callback(f);
    }

    /// The current [`SchedulerPhase`]. See [`BuildOwner::scheduler_phase`].
    pub fn scheduler_phase(&self) -> SchedulerPhase {
        self.owner().scheduler_phase()
    }

    /// The current frame timestamp. See
    /// [`BuildOwner::current_frame_timestamp`].
    pub fn current_frame_timestamp(&self) -> Duration {
        self.owner().current_frame_timestamp()
    }
}
