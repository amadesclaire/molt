//! Frame callback scheduler tests: transient, persistent, and post-frame
//! callbacks, cancellation, ordering, timestamps, re-entrant scheduling,
//! `SchedulerPhase`, and `BuildOwner::needs_frame` / `WidgetTester`
//! integration.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{BoxConstraints, Size};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, BuildOwner, EventCx, IntoWidget, LayoutBuilder, PersistentFrameCallbackId, SchedulerPhase,
    SizedBox, State, StateHandle, StatefulBuilder, StatefulWidget, Widget,
};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn transient_callbacks_fire_once_in_order_with_timestamp_and_keep_needs_frame() {
    let log = new_log();
    let mut owner = BuildOwner::new();
    assert!(!owner.has_scheduled_frame_callbacks());
    assert!(!owner.needs_frame());
    assert_eq!(owner.scheduler_phase(), SchedulerPhase::Idle);

    let (l1, l2) = (log.clone(), log.clone());
    let id1 = owner.schedule_frame_callback(move |cx, ts| {
        assert_eq!(cx.scheduler_phase(), SchedulerPhase::TransientCallbacks);
        assert_eq!(cx.current_frame_timestamp(), ts);
        push(&l1, format!("first {}", ts.as_millis()));
    });
    let id2 = owner.schedule_frame_callback(move |cx, ts| {
        assert_eq!(cx.scheduler_phase(), SchedulerPhase::TransientCallbacks);
        push(&l2, format!("second {}", ts.as_millis()));
    });
    assert_ne!(id1, id2);
    assert!(owner.has_scheduled_frame_callbacks());
    assert_eq!(owner.transient_frame_callback_count(), 2);
    assert!(owner.needs_frame());

    owner.begin_frame(ms(16));
    assert_eq!(take(&log), ["first 16", "second 16"]);
    assert!(!owner.has_scheduled_frame_callbacks());
    assert_eq!(owner.transient_frame_callback_count(), 0);
    assert!(!owner.needs_frame());
    assert_eq!(owner.scheduler_phase(), SchedulerPhase::Idle);
    assert_eq!(owner.current_frame_timestamp(), ms(16));

    // One-shot: a second frame does not fire them again.
    owner.begin_frame(ms(32));
    assert_eq!(take(&log), Vec::<String>::new());
    assert_eq!(owner.current_frame_timestamp(), ms(32));
}

#[test]
fn transient_callback_cancellation_before_and_during_begin_frame() {
    let log = new_log();
    let mut owner = BuildOwner::new();

    let l_canceled = log.clone();
    let canceled_id = owner.schedule_frame_callback(move |_, _| push(&l_canceled, "canceled"));
    assert!(owner.cancel_frame_callback(canceled_id));
    assert!(
        !owner.cancel_frame_callback(canceled_id),
        "second cancel is false"
    );
    assert!(!owner.has_scheduled_frame_callbacks());

    // Schedule two callbacks for the same frame where the first cancels the
    // second in-flight, and also tries to cancel itself (already running).
    let l_first = log.clone();
    let l_second = log.clone();
    let l_third = log.clone();
    let second_slot = Rc::new(Cell::new(None));
    let first_slot = Rc::new(Cell::new(None));
    let second_for_first = second_slot.clone();
    let first_for_first = first_slot.clone();

    let id1 = owner.schedule_frame_callback(move |cx, ts| {
        push(&l_first, format!("first {}", ts.as_millis()));
        assert!(
            !cx.cancel_frame_callback(first_for_first.get().unwrap()),
            "cannot cancel a callback that is already executing"
        );
        assert!(
            cx.cancel_frame_callback(second_for_first.get().unwrap()),
            "can cancel a later in-flight callback"
        );
        assert!(
            !cx.cancel_frame_callback(second_for_first.get().unwrap()),
            "already canceled"
        );
    });
    let id2 = owner.schedule_frame_callback(move |_, _| push(&l_second, "second"));
    let id3 = owner.schedule_frame_callback(move |_, ts| push(&l_third, format!("third {}", ts.as_millis())));
    first_slot.set(Some(id1));
    second_slot.set(Some(id2));
    let _ = id3;

    owner.begin_frame(ms(50));
    assert_eq!(take(&log), ["first 50", "third 50"]);
    assert!(!owner.cancel_frame_callback(id3), "already fired");
}

#[test]
fn transient_callback_reentrant_scheduling_defers_to_next_frame() {
    let log = new_log();
    let mut owner = BuildOwner::new();

    let l1 = log.clone();
    let l2 = log.clone();
    owner.schedule_frame_callback(move |cx, ts| {
        push(&l1, format!("frame1 {}", ts.as_millis()));
        let nested_id = cx.schedule_frame_callback(move |_, ts2| {
            push(&l2, format!("frame2 {}", ts2.as_millis()));
        });
        // Scheduling and immediately canceling a next-frame callback works.
        let discarded = cx.schedule_frame_callback(|_, _| unreachable!("canceled immediately"));
        assert!(cx.cancel_frame_callback(discarded));
        let _ = nested_id;
    });

    owner.begin_frame(ms(10));
    assert_eq!(take(&log), ["frame1 10"]);
    assert!(owner.has_scheduled_frame_callbacks());
    assert!(owner.needs_frame());

    owner.begin_frame(ms(26));
    assert_eq!(take(&log), ["frame2 26"]);
    assert!(!owner.has_scheduled_frame_callbacks());
    assert!(!owner.needs_frame());
}

#[test]
fn persistent_callbacks_run_every_frame_without_forcing_needs_frame_and_support_removal() {
    let log = new_log();
    let mut owner = BuildOwner::new();
    let constraints = BoxConstraints::tight(Size::new(100.0, 100.0));

    let l1 = log.clone();
    let mut count = 0u32;
    let id1 = owner.add_persistent_frame_callback(move |cx, ts| {
        assert_eq!(cx.scheduler_phase(), SchedulerPhase::PersistentCallbacks);
        count += 1;
        push(&l1, format!("p1#{count}@{}", ts.as_millis()));
    });
    let l2 = log.clone();
    let id2 = owner.add_persistent_frame_callback(move |_, ts| {
        push(&l2, format!("p2@{}", ts.as_millis()));
    });
    assert_eq!(owner.persistent_frame_callback_count(), 2);
    assert!(
        !owner.needs_frame(),
        "persistent callbacks alone must not request frames"
    );

    owner.begin_frame(ms(16));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p1#1@16", "p2@16"]);
    assert_eq!(owner.scheduler_phase(), SchedulerPhase::Idle);

    owner.begin_frame(ms(32));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p1#2@32", "p2@32"]);

    assert!(owner.remove_persistent_frame_callback(id1));
    assert!(!owner.remove_persistent_frame_callback(id1));
    assert_eq!(owner.persistent_frame_callback_count(), 1);

    owner.begin_frame(ms(48));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p2@48"]);

    assert!(owner.remove_persistent_frame_callback(id2));
    assert_eq!(owner.persistent_frame_callback_count(), 0);
    owner.begin_frame(ms(64));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), Vec::<String>::new());
}

#[test]
fn persistent_callbacks_handle_reentrant_add_and_remove_safely() {
    let log = new_log();
    let mut owner = BuildOwner::new();
    let constraints = BoxConstraints::tight(Size::new(100.0, 100.0));

    let id1_slot: Rc<Cell<Option<PersistentFrameCallbackId>>> = Rc::new(Cell::new(None));
    let id2_slot: Rc<Cell<Option<PersistentFrameCallbackId>>> = Rc::new(Cell::new(None));
    let id1_ref = id1_slot.clone();
    let id2_ref = id2_slot.clone();
    let l1 = log.clone();
    let l_added = log.clone();
    let l2 = log.clone();
    let l3 = log.clone();

    let id1 = owner.add_persistent_frame_callback(move |cx, ts| {
        push(&l1, format!("p1@{}", ts.as_millis()));
        // Remove self and p2; add p_added (which should start next frame).
        assert!(cx.remove_persistent_frame_callback(id1_ref.get().unwrap()));
        assert!(cx.remove_persistent_frame_callback(id2_ref.get().unwrap()));
        let l_added = l_added.clone();
        cx.add_persistent_frame_callback(move |_, ts2| {
            push(&l_added, format!("added@{}", ts2.as_millis()));
        });
    });
    let id2 = owner.add_persistent_frame_callback(move |_, _| push(&l2, "p2-should-not-run"));
    let _id3 = owner.add_persistent_frame_callback(move |_, ts| push(&l3, format!("p3@{}", ts.as_millis())));
    id1_slot.set(Some(id1));
    id2_slot.set(Some(id2));

    owner.begin_frame(ms(10));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p1@10", "p3@10"]);

    owner.begin_frame(ms(20));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p3@20", "added@20"]);
}

#[test]
fn post_frame_callbacks_fire_after_layout_and_defer_reentrant_registrations() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(320.0, 240.0));

    let log_init = log.clone();
    let widget = StatefulBuilder::new(0u32, move |cx, count, handle| {
        if *count == 0 {
            let log_pf = log_init.clone();
            let log_nested = log_init.clone();
            let el = cx.element();
            cx.add_post_frame_callback(move |ecx, ts| {
                assert_eq!(ecx.scheduler_phase(), SchedulerPhase::PostFrameCallbacks);
                let size = ecx
                    .owner()
                    .render_object_of(el)
                    .and_then(|id| ecx.owner().render_tree().size(id));
                push(&log_pf, format!("pf1@{} size={size:?}", ts.as_millis()));
                // Re-entrant post-frame registration must wait for the NEXT frame.
                ecx.add_post_frame_callback(move |ecx2, ts2| {
                    assert_eq!(ecx2.scheduler_phase(), SchedulerPhase::PostFrameCallbacks);
                    push(&log_nested, format!("pf2@{}", ts2.as_millis()));
                });
                // Trigger a state change for the next frame too.
                handle.set_state(ecx, |s| s.value = 1);
            });
        }
        SizedBox::new(120.0, 80.0).into_widget()
    });

    t.pump_widget(widget).unwrap();
    assert_eq!(
        take(&log),
        ["pf1@0 size=Some(Size { width: 320.0, height: 240.0 })"]
    );
    assert!(t.owner().has_post_frame_callbacks());
    assert!(t.owner().needs_build());
    assert!(t.owner().needs_frame());

    t.pump_duration(ms(16)).unwrap();
    assert_eq!(take(&log), ["pf2@16"]);
    assert!(!t.owner().has_post_frame_callbacks());
    assert!(!t.owner().needs_frame());
}

#[test]
fn pump_and_settle_drains_transient_and_post_frame_chains_and_ignores_persistent() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(SizedBox::shrink()).unwrap();

    // Register a persistent callback: must not keep pump_and_settle spinning.
    let lp = log.clone();
    let _pid = t.owner_mut().add_persistent_frame_callback(move |_, ts| {
        push(&lp, format!("persist@{}", ts.as_millis()));
    });

    // Chain 2 transient callbacks -> post-frame -> re-entrant post-frame.
    let (lt1, lt2, lpf1, lpf2) = (log.clone(), log.clone(), log.clone(), log.clone());
    t.owner_mut().schedule_frame_callback(move |cx, _| {
        push(&lt1, "t1");
        cx.schedule_frame_callback(move |cx2, _| {
            push(&lt2, "t2");
            cx2.add_post_frame_callback(move |cx3, _| {
                push(&lpf1, "pf1");
                cx3.add_post_frame_callback(move |_, _| {
                    push(&lpf2, "pf2");
                });
            });
        });
    });

    // Frame 1: t1 runs, schedules t2 (needs_frame = true).
    // Frame 2: t2 runs, schedules pf1 -> pf1 runs at end of frame 2 and schedules pf2 (needs_frame = true).
    // Frame 3: pf2 runs at end of frame 3 -> needs_frame = false -> settled!
    let frames = t.pump_and_settle().unwrap();
    assert_eq!(frames, 3);
    assert_eq!(
        take(&log),
        ["t1", "persist@16", "t2", "persist@32", "pf1", "persist@48", "pf2",]
    );
    assert!(!t.owner().needs_frame());
}

/// Widget used to observe the exact ordering of every frame phase together:
/// ticker -> transient -> `after_ticks` -> build -> `post_build` -> layout ->
/// persistent -> `post_frame`.
#[derive(Clone)]
struct PhaseObserver {
    log: Log,
}

struct PhaseObserverState {
    ticked: bool,
}

impl StatefulWidget for PhaseObserver {
    type State = PhaseObserverState;

    fn create_state(&self) -> PhaseObserverState {
        PhaseObserverState { ticked: false }
    }
}

impl State<PhaseObserver> for PhaseObserverState {
    fn init_state(&mut self, w: &PhaseObserver, cx: &mut BuildCx<'_>) {
        cx.start_ticker();
        let lt = w.log.clone();
        cx.schedule_frame_callback(move |ecx, ts| {
            push(
                &lt,
                format!("transient {:?} {}", ecx.scheduler_phase(), ts.as_millis()),
            );
        });
        let lp = w.log.clone();
        let lpf_from_p = w.log.clone();
        let p_ran = Rc::new(Cell::new(false));
        cx.add_persistent_frame_callback(move |ecx, ts| {
            if !p_ran.replace(true) {
                return; // Skip initial mount frame before first tick.
            }
            push(
                &lp,
                format!("persistent {:?} {}", ecx.scheduler_phase(), ts.as_millis()),
            );
            let lpf_from_p = lpf_from_p.clone();
            ecx.add_post_frame_callback(move |ecx2, ts2| {
                push(
                    &lpf_from_p,
                    format!(
                        "post_frame_from_persistent {:?} {}",
                        ecx2.scheduler_phase(),
                        ts2.as_millis()
                    ),
                );
            });
        });
    }

    fn on_tick(&mut self, w: &PhaseObserver, cx: &mut BuildCx<'_>, _elapsed: Duration) {
        if self.ticked {
            return;
        }
        self.ticked = true;
        cx.stop_ticker();
        push(
            &w.log,
            format!(
                "tick {:?} {}",
                cx.scheduler_phase(),
                cx.current_frame_timestamp().as_millis()
            ),
        );
        let la = w.log.clone();
        let handle: StateHandle<Self> = cx.handle();
        cx.run_after_ticks(move |ecx: &mut EventCx<'_>| {
            push(&la, format!("after_ticks {:?}", ecx.scheduler_phase()));
            handle.set_state(ecx, |_| {});
        });
        let lpf = w.log.clone();
        cx.add_post_frame_callback(move |ecx, ts| {
            push(
                &lpf,
                format!(
                    "post_frame_from_tick {:?} {}",
                    ecx.scheduler_phase(),
                    ts.as_millis()
                ),
            );
        });
    }

    fn build(&mut self, w: &PhaseObserver, cx: &mut BuildCx<'_>) -> Widget {
        if self.ticked {
            push(&w.log, format!("build {:?}", cx.scheduler_phase()));
            let lpb = w.log.clone();
            cx.add_post_build_callback(move |ecx| {
                push(&lpb, format!("post_build {:?}", ecx.scheduler_phase()));
            });
        }
        let ll = w.log.clone();
        let ticked = self.ticked;
        LayoutBuilder::new(move |cx, _| {
            if ticked {
                push(&ll, format!("layout_builder {:?}", cx.scheduler_phase()));
            }
            SizedBox::new(10.0, 10.0).into_widget()
        })
        .into_widget()
    }
}

#[test]
fn full_frame_pipeline_phase_ordering_and_existing_hooks_preserved() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(PhaseObserver { log: log.clone() }).unwrap();
    take(&log);

    t.pump_duration(ms(16)).unwrap();
    assert_eq!(
        take(&log),
        [
            "tick TransientCallbacks 16",
            "transient TransientCallbacks 16",
            "after_ticks MidFrameMicrotasks",
            "build PersistentCallbacks",
            "layout_builder PersistentCallbacks",
            "post_build PersistentCallbacks",
            "persistent PersistentCallbacks 16",
            "post_frame_from_tick PostFrameCallbacks 16",
            "post_frame_from_persistent PostFrameCallbacks 16",
        ]
    );
    assert_eq!(t.owner().scheduler_phase(), SchedulerPhase::Idle);
}

#[test]
fn begin_frame_updates_timestamp_without_tickers_or_transient_callbacks() {
    let log = new_log();
    let mut owner = BuildOwner::new();
    let constraints = BoxConstraints::tight(Size::new(50.0, 50.0));

    let lp = log.clone();
    owner.add_persistent_frame_callback(move |_, ts| push(&lp, format!("p@{}", ts.as_millis())));
    let lpf = log.clone();
    owner.add_post_frame_callback(move |_, ts| push(&lpf, format!("pf@{}", ts.as_millis())));

    // Without begin_frame, timestamp starts at Duration::ZERO.
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p@0", "pf@0"]);

    // With no tickers and no transient callbacks, begin_frame still updates
    // the frame timestamp seen by persistent and post-frame callbacks.
    let lpf2 = log.clone();
    owner.add_post_frame_callback(move |_, ts| push(&lpf2, format!("pf2@{}", ts.as_millis())));
    owner.begin_frame(ms(125));
    owner.pump(constraints).unwrap();
    assert_eq!(take(&log), ["p@125", "pf2@125"]);
    assert_eq!(owner.scheduler_phase(), SchedulerPhase::Idle);
}

#[test]
fn ticker_on_tick_can_cancel_same_frame_transient_callback() {
    #[derive(Clone)]
    struct Canceler {
        target: Rc<Cell<Option<crate::FrameCallbackId>>>,
        log: Log,
    }
    struct CancelerState;
    impl StatefulWidget for Canceler {
        type State = CancelerState;
        fn create_state(&self) -> CancelerState {
            CancelerState
        }
    }
    impl State<Canceler> for CancelerState {
        fn init_state(&mut self, _w: &Canceler, cx: &mut BuildCx<'_>) {
            cx.start_ticker();
        }
        fn on_tick(&mut self, w: &Canceler, cx: &mut BuildCx<'_>, _elapsed: Duration) {
            cx.stop_ticker();
            if let Some(id) = w.target.get() {
                assert!(cx.cancel_frame_callback(id));
                push(&w.log, "canceled_by_tick");
            }
        }
        fn build(&mut self, _w: &Canceler, _cx: &mut BuildCx<'_>) -> Widget {
            SizedBox::shrink().into_widget()
        }
    }

    let log = new_log();
    let target = Rc::new(Cell::new(None));
    let mut t = WidgetTester::new();
    t.pump_widget(Canceler {
        target: target.clone(),
        log: log.clone(),
    })
    .unwrap();
    let l_skip = log.clone();
    let id = t
        .owner_mut()
        .schedule_frame_callback(move |_, _| push(&l_skip, "should_not_run"));
    target.set(Some(id));

    t.pump_duration(ms(16)).unwrap();
    assert_eq!(take(&log), ["canceled_by_tick"]);
    assert!(!t.owner().needs_frame());
}
