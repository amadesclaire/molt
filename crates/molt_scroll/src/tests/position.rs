use std::time::Duration;

use molt_animation::{FrictionSimulation, Simulation, curves};

use crate::*;

use ScrollNotificationKind as K;

const FRAME: Duration = Duration::from_millis(10);

/// A drag event time stamp, `n` ms after the start of the event clock.
#[allow(clippy::unnecessary_wraps)] // Always `Some`: it fills `Option` parameters.
fn ms(n: u64) -> Option<Duration> {
    Some(Duration::from_millis(n))
}

/// A vertical position with viewport 500 and range `0..=max`, settled, with
/// the layout notifications drained.
fn laid_out<P: ScrollPhysics + 'static>(physics: P, max: f64) -> ScrollPosition {
    laid_out_boxed(Box::new(physics), max)
}

fn laid_out_boxed(physics: Box<dyn ScrollPhysics>, max: f64) -> ScrollPosition {
    let mut p = ScrollPosition::with_boxed_physics(physics, 0.0, AxisDirection::Down);
    assert!(p.apply_viewport_dimension(500.0));
    assert!(p.apply_content_dimensions(0.0, max));
    p.take_notifications();
    p
}

fn kinds(n: &[ScrollNotification]) -> Vec<K> {
    n.iter().map(ScrollNotification::kind).collect()
}

/// Ticks until the motion stops, returning the pixels after each tick.
fn run(p: &mut ScrollPosition) -> Vec<f64> {
    let mut trace = Vec::new();
    for _ in 0..10_000 {
        let active = p.tick(FRAME);
        trace.push(p.pixels());
        if !active {
            return trace;
        }
    }
    panic!("motion never stopped");
}

#[test]
fn first_layout_reports_metrics_once() {
    let mut p = ScrollPosition::new(ClampingScrollPhysics::new(), 0.0, AxisDirection::Down);
    assert!(!p.have_dimensions());
    assert!(!p.can_drag());
    assert!(p.apply_viewport_dimension(500.0));
    assert!(p.has_viewport_dimension());
    assert!(p.apply_content_dimensions(0.0, 1000.0));
    assert!(p.have_dimensions());
    assert!(p.has_content_dimensions());
    assert!(p.can_drag());
    let n = p.take_notifications();
    assert_eq!(kinds(&n), [K::ScrollMetricsChanged]);
    assert_eq!(n[0].metrics(), &FixedScrollMetrics::new(0.0, 1000.0, 0.0, 500.0));
    // The same dimensions again: nothing new.
    assert!(p.apply_viewport_dimension(500.0));
    assert!(p.apply_content_dimensions(0.0, 1000.0));
    assert!(p.take_notifications().is_empty());
    // A new viewport changes what is inside.
    assert!(p.apply_viewport_dimension(400.0));
    assert!(p.apply_content_dimensions(0.0, 1000.0));
    assert_eq!(kinds(&p.take_notifications()), [K::ScrollMetricsChanged]);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
    assert!(!p.tick(FRAME));
}

#[test]
fn drag_then_fling_notification_sequence() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.hold();
    assert_eq!(p.activity().kind(), ScrollActivityKind::Hold);
    assert!(p.take_notifications().is_empty());

    p.drag_start(ms(0));
    assert_eq!(
        p.take_notifications(),
        [ScrollNotification::ScrollStart {
            metrics: FixedScrollMetrics::new(0.0, 1000.0, 0.0, 500.0),
            drag_details: Some(DragStartDetails {
                source_time_stamp: ms(0)
            }),
        }]
    );
    assert!(p.should_ignore_pointer());

    // Finger moves up 10: content scrolls forward by 10.
    p.drag_update(-10.0, ms(10));
    let metrics = FixedScrollMetrics::new(0.0, 1000.0, 10.0, 500.0);
    let details = DragUpdateDetails {
        primary_delta: -10.0,
        source_time_stamp: ms(10),
    };
    assert_eq!(
        p.take_notifications(),
        [
            ScrollNotification::UserScroll {
                metrics: FixedScrollMetrics::new(0.0, 1000.0, 0.0, 500.0),
                direction: ScrollDirection::Reverse,
            },
            ScrollNotification::ScrollUpdate {
                metrics,
                scroll_delta: 10.0,
                drag_details: Some(details),
            },
        ]
    );
    p.drag_update(-20.0, ms(20));
    assert_eq!(kinds(&p.take_notifications()), [K::ScrollUpdate]);
    assert_eq!(p.pixels(), 30.0);
    assert_eq!(p.user_scroll_direction(), ScrollDirection::Reverse);

    // Release moving up at 1000 px/s: a clamping fling forward.
    p.drag_end(-1000.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Ballistic);
    assert_eq!(p.activity_velocity(), 1000.0);
    assert!(p.take_notifications().is_empty());

    let trace = run(&mut p);
    // The fling lasts 0.4582 s, so it finishes on the 46th 10 ms tick.
    assert_eq!(trace.len(), 46);
    assert!(trace.windows(2).all(|w| w[1] > w[0]), "not monotonic");
    let expected_end = ClampingScrollSimulation::new(30.0, 1000.0).final_position();
    assert_eq!(p.pixels(), expected_end);
    assert!((p.pixels() - 224.313_621_279_895_8).abs() < 1e-9);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);

    let n = p.take_notifications();
    let mut expected = vec![K::ScrollUpdate; 46];
    expected.extend([K::ScrollEnd, K::UserScroll]);
    assert_eq!(kinds(&n), expected);
    assert!(n[..46].iter().all(|n| matches!(
        n,
        ScrollNotification::ScrollUpdate {
            drag_details: None,
            ..
        }
    )));
    assert!(matches!(
        n[46],
        ScrollNotification::ScrollEnd {
            drag_details: None,
            ..
        }
    ));
    assert!(matches!(
        n[47],
        ScrollNotification::UserScroll {
            direction: ScrollDirection::Idle,
            ..
        }
    ));
}

#[test]
fn drag_end_without_fling_reports_end_details() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.drag_start(None);
    p.drag_update(-40.0, None);
    p.take_notifications();
    // Under the 20 px/s tolerance: no fling.
    p.drag_end(-10.0);
    let n = p.take_notifications();
    assert_eq!(kinds(&n), [K::ScrollEnd, K::UserScroll]);
    assert!(matches!(
        n[0],
        ScrollNotification::ScrollEnd {
            drag_details: Some(DragEndDetails {
                primary_velocity: -10.0
            }),
            ..
        }
    ));
    assert_eq!(p.pixels(), 40.0);
}

#[test]
fn drag_cancel_ends_without_details() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.drag_start(None);
    p.drag_update(-5.0, None);
    p.take_notifications();
    p.drag_cancel();
    let n = p.take_notifications();
    assert_eq!(kinds(&n), [K::ScrollEnd, K::UserScroll]);
    assert!(matches!(
        n[0],
        ScrollNotification::ScrollEnd {
            drag_details: None,
            ..
        }
    ));
    // Calls without a drag are ignored.
    p.drag_update(-5.0, None);
    p.drag_end(-3000.0);
    p.drag_cancel();
    assert!(p.take_notifications().is_empty());
    assert_eq!(p.pixels(), 5.0);
}

#[test]
fn clamping_drag_overscroll_at_edge() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.drag_start(None);
    p.take_notifications();
    // Finger moves down 10 at the top: all of it is refused.
    p.drag_update(10.0, None);
    let n = p.take_notifications();
    assert_eq!(kinds(&n), [K::UserScroll, K::Overscroll]);
    assert_eq!(
        n[1],
        ScrollNotification::Overscroll {
            metrics: FixedScrollMetrics::new(0.0, 1000.0, 0.0, 500.0),
            overscroll: -10.0,
            velocity: 0.0,
            drag_details: Some(DragUpdateDetails {
                primary_delta: 10.0,
                source_time_stamp: None
            }),
        }
    );
    assert_eq!(p.pixels(), 0.0);
    assert_eq!(p.user_scroll_direction(), ScrollDirection::Forward);
}

#[test]
fn clamping_fling_into_edge_stops_with_overscroll() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.jump_to(900.0);
    p.take_notifications();
    p.go_ballistic(3000.0);
    let trace = run(&mut p);
    assert_eq!(p.pixels(), 1000.0);
    assert!(trace.iter().all(|&x| x <= 1000.0));
    let n = p.take_notifications();
    let k = kinds(&n);
    assert_eq!(k[0], K::ScrollStart);
    assert_eq!(&k[k.len() - 3..], [K::ScrollUpdate, K::Overscroll, K::ScrollEnd]);
    let ScrollNotification::Overscroll {
        overscroll, velocity, ..
    } = n[k.len() - 2]
    else {
        unreachable!()
    };
    assert!(overscroll > 0.0);
    // The overscroll carries the fling's speed at that frame.
    assert!(velocity > 0.0 && velocity < 3000.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
}

#[test]
fn bouncing_fling_past_edge_springs_back() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1000.0);
    p.jump_to(900.0);
    p.take_notifications();
    p.go_ballistic(2000.0);
    let trace = run(&mut p);
    let max = trace.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(max > 1000.0, "never overshot: {max}");
    assert_eq!(p.pixels(), 1000.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
    // Bouncing physics never refuses a move, so there is no overscroll.
    let n = p.take_notifications();
    assert!(!kinds(&n).contains(&K::Overscroll));
    assert_eq!(kinds(&n).last(), Some(&K::ScrollEnd));
}

#[test]
fn ballistic_stops_at_velocity_tolerance() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1e6);
    p.go_ballistic(1000.0);
    // Friction 0.135: speed 1000 * 0.135^t falls under the 20 px/s tolerance
    // between t = 1.95 (20.14) and t = 1.96 (19.74).
    for _ in 0..195 {
        assert!(p.tick(FRAME));
    }
    assert!(p.activity_velocity() >= 20.0);
    assert!(!p.tick(FRAME));
    let friction = FrictionSimulation::new(0.135, 0.0, 1000.0);
    assert_eq!(p.pixels(), friction.x(1.96));
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
}

#[test]
fn animate_to_linear_hits_midpoints_and_target() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.animate_to(100.0, Duration::from_secs(1), curves::LINEAR);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Driven);
    assert!(p.should_ignore_pointer());
    assert!(p.tick(Duration::from_millis(250)));
    assert_eq!(p.pixels(), 25.0);
    assert!(p.tick(Duration::from_millis(250)));
    assert_eq!(p.pixels(), 50.0);
    // Velocity is the central difference: 100 px/s.
    assert!((p.activity_velocity() - 100.0).abs() < 1e-9);
    assert!(p.tick(Duration::from_millis(500)));
    assert_eq!(p.pixels(), 100.0);
    // Flutter's interpolation is done only strictly after the duration.
    assert!(!p.tick(Duration::from_millis(1)));
    assert_eq!(p.pixels(), 100.0);
    let n = p.take_notifications();
    assert_eq!(
        kinds(&n),
        [
            K::ScrollStart,
            K::ScrollUpdate,
            K::ScrollUpdate,
            K::ScrollUpdate,
            K::ScrollEnd
        ]
    );
    let deltas: Vec<f64> = n
        .iter()
        .filter_map(|n| match n {
            ScrollNotification::ScrollUpdate { scroll_delta, .. } => Some(*scroll_delta),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, [25.0, 25.0, 50.0]);
}

#[test]
fn animate_to_near_target_or_zero_duration_jumps() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.animate_to(0.5, Duration::from_secs(1), curves::EASE);
    assert_eq!(p.pixels(), 0.5);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
    assert_eq!(
        kinds(&p.take_notifications()),
        [K::ScrollStart, K::ScrollUpdate, K::ScrollEnd]
    );
    p.animate_to(300.0, Duration::ZERO, curves::EASE);
    assert_eq!(p.pixels(), 300.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
}

#[test]
fn jump_to_out_of_range_springs_back() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.jump_to(1200.0);
    assert_eq!(p.pixels(), 1200.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Ballistic);
    assert_eq!(
        kinds(&p.take_notifications()),
        [K::ScrollStart, K::ScrollUpdate, K::ScrollEnd, K::ScrollStart]
    );
    run(&mut p);
    assert_eq!(p.pixels(), 1000.0);
}

#[test]
fn shrinking_content_clamps_pixels_and_asks_for_relayout() {
    let mut p = laid_out_boxed(platform_default_physics(false), 1000.0);
    p.jump_to(800.0);
    // The viewport lays out again after every change of pixels, which
    // records the metrics the next resize is compared with.
    assert!(p.apply_viewport_dimension(500.0));
    assert!(p.apply_content_dimensions(0.0, 1000.0));
    p.take_notifications();
    // Range maintaining clamps an in-range position into the new range and
    // returns false: the viewport must lay out again.
    assert!(!p.apply_content_dimensions(0.0, 300.0));
    assert_eq!(p.pixels(), 300.0);
    assert!(p.take_notifications().is_empty());
    // The second pass accepts and reports the new metrics.
    assert!(p.apply_viewport_dimension(500.0));
    assert!(p.apply_content_dimensions(0.0, 300.0));
    assert_eq!(
        p.take_notifications(),
        [ScrollNotification::ScrollMetricsChanged {
            metrics: FixedScrollMetrics::new(0.0, 300.0, 300.0, 500.0)
        }]
    );
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
}

#[test]
fn shrinking_content_without_range_maintaining_springs_back() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    p.jump_to(800.0);
    assert!(p.apply_content_dimensions(0.0, 1000.0));
    p.take_notifications();
    // Plain clamping keeps the pixels, and the idle activity settles them.
    assert!(p.apply_content_dimensions(0.0, 300.0));
    assert_eq!(p.pixels(), 800.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Ballistic);
    assert_eq!(
        kinds(&p.take_notifications()),
        [K::ScrollStart, K::ScrollMetricsChanged]
    );
    run(&mut p);
    assert_eq!(p.pixels(), 300.0);
}

#[test]
fn correct_by_forces_dimension_recheck() {
    let mut p = laid_out_boxed(platform_default_physics(false), 1000.0);
    p.correct_by(10.0);
    assert_eq!(p.pixels(), 10.0);
    assert!(p.notifications().is_empty());
    assert!(p.apply_content_dimensions(0.0, 1000.0));
    assert_eq!(kinds(&p.take_notifications()), [K::ScrollMetricsChanged]);
    p.correct_pixels(20.0);
    assert_eq!(p.pixels(), 20.0);
}

#[test]
fn hold_then_cancel() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1e5);
    p.go_ballistic(2000.0);
    for _ in 0..5 {
        p.tick(FRAME);
    }
    let velocity = p.activity_velocity();
    assert!(velocity > 1000.0);
    p.take_notifications();
    p.hold();
    assert_eq!(p.activity().kind(), ScrollActivityKind::Hold);
    assert_eq!(kinds(&p.take_notifications()), [K::ScrollEnd]);
    assert!(!p.should_ignore_pointer());
    let held_at = p.pixels();
    assert!(!p.tick(FRAME));
    assert_eq!(p.pixels(), held_at);
    p.cancel_hold();
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
    assert!(p.take_notifications().is_empty());
    // Cancelling again does nothing.
    p.cancel_hold();
    assert!(p.take_notifications().is_empty());
}

#[test]
fn hold_out_of_range_then_cancel_springs_back() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1000.0);
    p.jump_to(-60.0);
    run(&mut p);
    p.jump_to(-60.0);
    p.hold();
    p.take_notifications();
    p.cancel_hold();
    assert_eq!(p.activity().kind(), ScrollActivityKind::Ballistic);
    assert_eq!(kinds(&p.take_notifications()), [K::ScrollStart]);
    run(&mut p);
    assert_eq!(p.pixels(), 0.0);
}

#[test]
fn momentum_carries_into_next_fling() {
    let physics = BouncingScrollPhysics::new();
    let mut p = laid_out(physics.clone(), 1e5);
    p.go_ballistic(2000.0);
    for _ in 0..5 {
        p.tick(FRAME);
    }
    let velocity = p.activity_velocity();
    p.hold();
    p.drag_start(ms(0));
    let ScrollActivity::Drag(controller) = p.activity() else {
        panic!("not dragging");
    };
    let carried = physics.carried_momentum(velocity);
    assert_eq!(controller.carried_velocity(), carried);
    assert!(controller.retains_momentum());
    p.drag_update(-30.0, ms(5));
    p.drag_end(-1500.0);
    assert_eq!(p.activity_velocity(), 1500.0 + carried);
}

#[test]
fn momentum_is_lost_after_holding_still() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1e5);
    p.go_ballistic(2000.0);
    p.tick(FRAME);
    p.hold();
    p.drag_start(ms(0));
    p.drag_update(-30.0, ms(5));
    // Still for 21 ms: the carried momentum is dropped.
    p.drag_update(0.0, ms(26));
    let ScrollActivity::Drag(controller) = p.activity() else {
        panic!("not dragging");
    };
    assert!(!controller.retains_momentum());
    p.drag_end(-1500.0);
    assert_eq!(p.activity_velocity(), 1500.0);
}

#[test]
fn opposite_or_weak_release_does_not_add_momentum() {
    let physics = BouncingScrollPhysics::new();
    let mut p = laid_out(physics, 1e5);
    p.jump_to(5e4);
    p.go_ballistic(2000.0);
    p.tick(FRAME);
    p.hold();
    p.drag_start(ms(0));
    // Release in the other direction.
    p.drag_end(1500.0);
    assert_eq!(p.activity_velocity(), -1500.0);
}

#[test]
fn bouncing_motion_start_threshold() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1000.0);
    p.drag_start(ms(0));
    // The first move must pass 3.5 px; when it does it is shortened to
    // min(3.5 / 3, |delta|).
    p.drag_update(-2.0, ms(10));
    assert_eq!(p.pixels(), 0.0);
    p.drag_update(-2.0, ms(20));
    assert!((p.pixels() - 3.5 / 3.0).abs() < 1e-12);
    // After that, moves pass through.
    p.drag_update(-10.0, ms(30));
    assert!((p.pixels() - (3.5 / 3.0 + 10.0)).abs() < 1e-12);
    // A pause over 50 ms re-arms the threshold.
    p.drag_update(0.0, ms(90));
    let before = p.pixels();
    p.drag_update(-3.0, ms(100));
    assert_eq!(p.pixels(), before);
    // A big move (over 24 px) breaks it unshortened.
    p.drag_update(-30.0, ms(110));
    assert!((p.pixels() - (before + 30.0)).abs() < 1e-12);
    // Without timestamps there is no threshold.
    let mut q = laid_out(BouncingScrollPhysics::new(), 1000.0);
    q.drag_start(None);
    q.drag_update(-2.0, None);
    assert_eq!(q.pixels(), 2.0);
}

#[test]
fn bouncing_drag_overscroll_and_rubber_band() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1000.0);
    p.drag_start(None);
    p.drag_update(10.0, None);
    assert_eq!(p.pixels(), -10.0);
    // Now 10 past the start: friction 0.52 * (1 - 10/500)^2 = 0.499408.
    p.drag_update(10.0, None);
    assert!((p.pixels() - (-10.0 - 4.994_08)).abs() < 1e-9);
    p.take_notifications();
    p.drag_end(0.0);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Ballistic);
    run(&mut p);
    assert_eq!(p.pixels(), 0.0);
}

#[test]
fn reversed_axis_flips_input() {
    let mut p = ScrollPosition::new(ClampingScrollPhysics::new(), 0.0, AxisDirection::Up);
    p.apply_viewport_dimension(500.0);
    p.apply_content_dimensions(0.0, 1000.0);
    p.drag_start(None);
    // In an upward list, a finger moving down reveals later content.
    p.drag_update(10.0, None);
    assert_eq!(p.pixels(), 10.0);
    // Releasing downward flings forward too.
    p.drag_end(1000.0);
    assert!(p.activity_velocity() > 0.0);
    p.go_idle();
    p.pointer_scroll(-100.0);
    assert_eq!(p.pixels(), 110.0);
}

#[test]
fn wheel_scroll_clamps() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    // Up at the top: nothing to do.
    p.pointer_scroll(-50.0);
    assert_eq!(p.pixels(), 0.0);
    assert!(p.take_notifications().is_empty());
    p.pointer_scroll(120.0);
    assert_eq!(p.pixels(), 120.0);
    assert_eq!(
        kinds(&p.take_notifications()),
        [
            K::UserScroll,
            K::ScrollStart,
            K::ScrollUpdate,
            K::ScrollEnd,
            K::UserScroll
        ]
    );
    // Past the end: clamped to 1000.
    p.pointer_scroll(5000.0);
    assert_eq!(p.pixels(), 1000.0);
    let n = p.take_notifications();
    assert!(matches!(
        n[0],
        ScrollNotification::UserScroll {
            direction: ScrollDirection::Reverse,
            ..
        }
    ));
    assert!(matches!(n[2], ScrollNotification::ScrollUpdate { scroll_delta, .. } if scroll_delta == 880.0));
    assert_eq!(p.user_scroll_direction(), ScrollDirection::Idle);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Idle);
}

#[test]
fn never_scrollable_refuses_user_input_but_jumps() {
    let mut p = laid_out(NeverScrollableScrollPhysics::new(), 1000.0);
    assert!(!p.can_drag());
    p.drag_start(None);
    p.drag_update(-50.0, None);
    p.pointer_scroll(50.0);
    assert_eq!(p.pixels(), 0.0);
    assert!(p.take_notifications().is_empty());
    p.jump_to(400.0);
    assert_eq!(p.pixels(), 400.0);
}

#[test]
fn content_that_fits_is_not_draggable_unless_always_scrollable() {
    let p = laid_out(ClampingScrollPhysics::new(), 0.0);
    assert!(!p.can_drag());
    let p = laid_out(
        AlwaysScrollableScrollPhysics::new().with_parent(ClampingScrollPhysics::new()),
        0.0,
    );
    assert!(p.can_drag());
}

#[test]
fn page_view_snaps_after_drag() {
    let physics = PageScrollPhysics::new().with_parent(ClampingScrollPhysics::new());
    let mut p = ScrollPosition::new(physics, 0.0, AxisDirection::Right);
    p.apply_viewport_dimension(400.0);
    p.apply_content_dimensions(0.0, 1600.0);
    p.drag_start(None);
    // Drag 150 px left: page 0.375. A slow release snaps back to page 0.
    p.drag_update(-150.0, None);
    p.drag_end(0.0);
    run(&mut p);
    assert_eq!(p.pixels(), 0.0);
    // Same drag with a leftward fling: page 1.
    p.drag_start(None);
    p.drag_update(-150.0, None);
    p.drag_end(-300.0);
    run(&mut p);
    assert_eq!(p.pixels(), 400.0);
    // A rightward fling from page 1.2 goes back to page 1, not forward.
    p.drag_start(None);
    p.drag_update(-80.0, None);
    p.drag_end(300.0);
    run(&mut p);
    assert_eq!(p.pixels(), 400.0);
}

#[test]
fn ensure_visible_policies() {
    let mut p = laid_out(ClampingScrollPhysics::new(), 1000.0);
    assert_eq!(offset_to_reveal(700.0, 100.0, 500.0, 0.5), 500.0);
    let linear = curves::LINEAR;
    let e = ScrollPositionAlignmentPolicy::Explicit;
    p.ensure_visible(700.0, 100.0, 0.0, e, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 700.0);
    p.ensure_visible(700.0, 100.0, 1.0, e, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 300.0);
    // Clamped into range.
    p.ensure_visible(1400.0, 100.0, 0.0, e, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 1000.0);
    // Keep visible at end: only scroll forward.
    let end = ScrollPositionAlignmentPolicy::KeepVisibleAtEnd;
    p.jump_to(0.0);
    p.ensure_visible(700.0, 100.0, 0.0, end, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 300.0);
    p.jump_to(600.0);
    p.ensure_visible(700.0, 100.0, 0.0, end, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 600.0);
    // Keep visible at start: only scroll back.
    let start = ScrollPositionAlignmentPolicy::KeepVisibleAtStart;
    p.jump_to(900.0);
    p.ensure_visible(700.0, 100.0, 0.0, start, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 700.0);
    p.jump_to(0.0);
    p.ensure_visible(700.0, 100.0, 0.0, start, Duration::ZERO, linear);
    assert_eq!(p.pixels(), 0.0);
    // With a duration it animates.
    p.ensure_visible(700.0, 100.0, 0.0, e, Duration::from_millis(300), linear);
    assert_eq!(p.activity().kind(), ScrollActivityKind::Driven);
    run(&mut p);
    assert_eq!(p.pixels(), 700.0);
    // Reversed axis swaps the keep-visible policies.
    let mut q = ScrollPosition::new(ClampingScrollPhysics::new(), 900.0, AxisDirection::Up);
    q.apply_viewport_dimension(500.0);
    q.apply_content_dimensions(0.0, 1000.0);
    q.ensure_visible(700.0, 100.0, 0.0, end, Duration::ZERO, linear);
    assert_eq!(q.pixels(), 700.0);
}

#[test]
fn set_physics_restarts_ballistic() {
    let mut p = laid_out(BouncingScrollPhysics::new(), 1e5);
    p.go_ballistic(2000.0);
    p.tick(FRAME);
    let velocity = p.activity_velocity();
    p.set_physics(ClampingScrollPhysics::new());
    let ScrollActivity::Ballistic(b) = p.activity() else {
        panic!("not ballistic");
    };
    assert_eq!(b.elapsed(), Duration::ZERO);
    assert_eq!(b.simulation().dx(0.0), velocity);
    assert_eq!(p.physics().apply_boundary_conditions(&p.metrics(), -1.0), -1.0);
}

#[test]
fn deterministic_replay() {
    let script = |p: &mut ScrollPosition| {
        p.drag_start(ms(0));
        p.drag_update(-7.25, ms(8));
        p.drag_update(-13.5, ms(16));
        p.drag_end(-2345.0);
        run(p);
        p.take_notifications()
    };
    let mut a = laid_out(BouncingScrollPhysics::new(), 3000.0);
    let mut b = laid_out(BouncingScrollPhysics::new(), 3000.0);
    assert_eq!(script(&mut a), script(&mut b));
    assert_eq!(a.pixels().to_bits(), b.pixels().to_bits());
}

#[test]
fn bad_input_never_panics_or_stores_nan() {
    let mut p = ScrollPosition::new(BouncingScrollPhysics::new(), f64::NAN, AxisDirection::Down);
    assert_eq!(p.pixels(), 0.0);
    // Input before any layout is harmless.
    p.go_ballistic(1000.0);
    p.pointer_scroll(10.0);
    p.drag_start(None);
    assert!(!p.tick(FRAME));
    assert!(p.apply_viewport_dimension(f64::NAN));
    assert!(!p.has_viewport_dimension());
    assert!(p.apply_viewport_dimension(-5.0));
    assert_eq!(p.viewport_dimension(), 0.0);
    assert!(p.apply_content_dimensions(f64::NAN, f64::NAN));
    assert_eq!((p.min_scroll_extent(), p.max_scroll_extent()), (0.0, 0.0));
    p.apply_content_dimensions(10.0, 5.0);
    assert_eq!((p.min_scroll_extent(), p.max_scroll_extent()), (10.0, 10.0));
    p.apply_content_dimensions(0.0, f64::INFINITY);
    assert_eq!(p.max_scroll_extent(), f64::INFINITY);
    p.apply_viewport_dimension(f64::INFINITY);
    p.apply_content_dimensions(0.0, 1000.0);
    run(&mut p);
    p.set_device_pixel_ratio(f64::NAN);
    assert_eq!(p.device_pixel_ratio(), 1.0);
    p.set_device_pixel_ratio(2.0);
    assert_eq!(p.device_pixel_ratio(), 2.0);

    p.jump_to(f64::NAN);
    p.jump_to(f64::INFINITY);
    p.correct_pixels(f64::NAN);
    p.correct_by(f64::NEG_INFINITY);
    p.animate_to(f64::NAN, Duration::from_secs(1), curves::EASE);
    p.animate_to(f64::INFINITY, Duration::from_secs(1), curves::EASE);
    p.pointer_scroll(f64::NAN);
    p.pointer_scroll(f64::INFINITY);
    p.ensure_visible(
        f64::NAN,
        10.0,
        0.0,
        ScrollPositionAlignmentPolicy::Explicit,
        Duration::ZERO,
        curves::EASE,
    );
    assert!(p.pixels().is_finite());

    p.drag_start(None);
    p.drag_update(f64::NAN, None);
    p.drag_update(f64::INFINITY, None);
    p.drag_update(f64::NEG_INFINITY, None);
    assert!(p.pixels().is_finite());
    p.drag_end(f64::NAN);
    run(&mut p);
    assert!(p.pixels().is_finite());

    // Infinite velocity is clamped to the maximum fling velocity.
    p.go_ballistic(f64::INFINITY);
    assert_eq!(p.activity_velocity(), 8000.0);
    run(&mut p);
    assert!(p.pixels().is_finite());
    p.go_ballistic(f64::NAN);
    run(&mut p);
    p.drag_start(None);
    p.drag_update(-10.0, None);
    p.drag_end(f64::NEG_INFINITY);
    run(&mut p);
    assert!(p.pixels().is_finite());
    assert!(p.pixels() <= 1000.0 && p.pixels() >= 0.0);

    // Bouncing with a zero viewport: the resistance divides by zero.
    let mut q = laid_out(BouncingScrollPhysics::new(), 1000.0);
    q.apply_viewport_dimension(0.0);
    q.apply_content_dimensions(0.0, 1000.0);
    q.drag_start(None);
    q.drag_update(10.0, None);
    q.drag_update(10.0, None);
    q.drag_update(-10.0, None);
    q.drag_update(-20.0, None);
    assert!(q.pixels().is_finite());
    for n in q.take_notifications() {
        let m = n.metrics();
        assert!(m.pixels.is_finite());
    }
    q.drag_end(f64::NAN);
    run(&mut q);
    assert!(q.pixels().is_finite());

    // Huge but finite velocities that overflow the simulation go idle.
    let mut r = laid_out(ClampingScrollPhysics::new(), 1000.0);
    r.go_ballistic(1e300);
    run(&mut r);
    assert!(r.pixels().is_finite());
}
