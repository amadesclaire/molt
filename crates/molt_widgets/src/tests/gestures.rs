//! Pointer input: gesture detectors, raw listeners, mouse regions.

use std::time::Duration;

use molt_core::{Affine, Alignment, Color, Offset, Size};
use molt_gestures::constants::{DOUBLE_TAP_TIMEOUT, LONG_PRESS_TIMEOUT, PRESS_TIMEOUT};
use molt_gestures::{PointerButtons, PointerDeviceKind};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    Align, ColoredBox, GestureDetector, HitTestBehavior, IntoWidget, Listener, MouseCursor, MouseRegion,
    Positioned, SizedBox, Stack, StatefulBuilder, Transform, Widget,
};

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// A 100 x 100 red box at the top left of an 800 x 600 surface.
fn boxed(detector: GestureDetector) -> Widget {
    Align::new(Alignment::TOP_LEFT)
        .child(SizedBox::new(100.0, 100.0).child(detector.child(ColoredBox::new(Color::RED))))
        .into_widget()
}

fn logging_tap(log: &Log) -> GestureDetector {
    let (a, b, c, d) = (log.clone(), log.clone(), log.clone(), log.clone());
    GestureDetector::new()
        .on_tap_down(move |_, details| {
            push(
                &a,
                format!("down {:?} {:?}", details.global_position, details.local_position),
            );
        })
        .on_tap_up(move |_, details| push(&b, format!("up {:?}", details.local_position)))
        .on_tap(move |_| push(&c, "tap"))
        .on_tap_cancel(move |_| push(&d, "cancel"))
}

#[test]
fn tap_reports_down_up_tap_in_order_with_positions() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(boxed(logging_tap(&log))).unwrap();
    assert_eq!(t.tap_at(Offset::new(30.0, 40.0)), 3);
    assert_eq!(
        take(&log),
        [
            "down Offset { dx: 30.0, dy: 40.0 } Offset { dx: 30.0, dy: 40.0 }",
            "up Offset { dx: 30.0, dy: 40.0 }",
            "tap"
        ]
    );
    // Outside the box nothing happens.
    assert_eq!(t.tap_at(Offset::new(300.0, 300.0)), 0);
    assert!(take(&log).is_empty());
    // A pointer that moves beyond the slop cancels the tap.
    let mut g = t.start_gesture(Offset::new(10.0, 10.0));
    t.pump_duration(PRESS_TIMEOUT).unwrap();
    assert_eq!(take(&log).len(), 1, "tap down after the press timeout");
    g.move_by(&mut t, Offset::new(40.0, 0.0));
    g.up(&mut t);
    assert_eq!(take(&log), ["cancel"]);
    assert!(t.owner().gesture_system().arena().is_empty());
}

#[test]
fn secondary_taps_use_their_own_callbacks() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b) = (log.clone(), log.clone());
    t.pump_widget(boxed(
        GestureDetector::new()
            .on_tap(move |_| push(&a, "primary"))
            .on_secondary_tap(move |_| push(&b, "secondary")),
    ))
    .unwrap();
    let mut g = t.start_gesture_with(
        Offset::new(5.0, 5.0),
        PointerDeviceKind::Mouse,
        PointerButtons::SECONDARY,
    );
    g.up(&mut t);
    t.tap_at(Offset::new(5.0, 5.0));
    assert_eq!(take(&log), ["secondary", "primary"]);
}

#[test]
fn double_tap_and_tap_are_told_apart_by_the_clock() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b) = (log.clone(), log.clone());
    t.pump_widget(boxed(
        GestureDetector::new()
            .on_tap(move |_| push(&a, "tap"))
            .on_double_tap(move |_| push(&b, "double")),
    ))
    .unwrap();
    let p = Offset::new(50.0, 50.0);

    // A single tap waits for the double tap timeout.
    t.tap_at(p);
    assert!(take(&log).is_empty(), "the tap waits for a possible second tap");
    t.pump_duration(ms(100)).unwrap();
    assert!(take(&log).is_empty());
    t.pump_duration(DOUBLE_TAP_TIMEOUT).unwrap();
    assert_eq!(take(&log), ["tap"]);

    // Two quick taps are a double tap and no tap.
    t.tap_at(p);
    t.pump_duration(ms(100)).unwrap();
    t.tap_at(p);
    assert_eq!(take(&log), ["double"]);
    t.pump_duration(ms(1000)).unwrap();
    assert!(take(&log).is_empty());

    // Too slow: two single taps.
    t.tap_at(p);
    t.pump_duration(ms(400)).unwrap();
    t.tap_at(p);
    t.pump_duration(ms(400)).unwrap();
    assert_eq!(take(&log), ["tap", "tap"]);
    assert!(t.owner().gesture_system().arena().is_empty());
    assert_eq!(t.owner().next_gesture_deadline(), None);
}

#[test]
fn long_press_fires_after_the_timeout_and_beats_the_tap() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b, c, d) = (log.clone(), log.clone(), log.clone(), log.clone());
    t.pump_widget(boxed(
        GestureDetector::new()
            .on_tap(move |_| push(&a, "tap"))
            .on_long_press_start(move |_, d| push(&b, format!("start {:?}", d.local_position)))
            .on_long_press(move |_| push(&c, "long"))
            .on_long_press_up(move |_| push(&d, "up")),
    ))
    .unwrap();
    let mut g = t.start_gesture(Offset::new(20.0, 20.0));
    assert_eq!(
        t.owner().next_gesture_deadline(),
        Some(PRESS_TIMEOUT),
        "the tap's press timeout comes first"
    );
    t.pump_duration(ms(400)).unwrap();
    assert!(take(&log).is_empty());
    t.pump_duration(LONG_PRESS_TIMEOUT.saturating_sub(ms(400)))
        .unwrap();
    assert_eq!(take(&log), ["start Offset { dx: 20.0, dy: 20.0 }", "long"]);
    g.up(&mut t);
    assert_eq!(take(&log), ["up"]);

    // The helper does the same.
    t.long_press_at(Offset::new(20.0, 20.0)).unwrap();
    assert_eq!(take(&log).len(), 3);
    // A quick tap is a tap.
    t.tap_at(Offset::new(20.0, 20.0));
    assert_eq!(take(&log), ["tap"]);
}

#[test]
fn nested_horizontal_and_vertical_drags_each_win_their_direction() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b, c, d) = (log.clone(), log.clone(), log.clone(), log.clone());
    let inner = GestureDetector::new()
        .on_vertical_drag_update(move |_, u| push(&a, format!("v {:?}", u.primary_delta)))
        .on_vertical_drag_end(move |_, _| push(&b, "v end"))
        .child(SizedBox::new(100.0, 100.0).child(ColoredBox::new(Color::BLUE)));
    let outer = GestureDetector::new()
        .on_horizontal_drag_update(move |_, u| push(&c, format!("h {:?}", u.primary_delta)))
        .on_horizontal_drag_end(move |_, _| push(&d, "h end"))
        .behavior(HitTestBehavior::Opaque)
        .child(Align::new(Alignment::CENTER).child(inner));
    t.pump_widget(SizedBox::new(300.0, 300.0).child(outer)).unwrap();
    // The inner box is centered in the 800 x 600 surface (the SizedBox is
    // forced to fill the tight root constraints).
    let center = Offset::new(400.0, 300.0);

    t.drag_from(center, Offset::new(0.0, 60.0));
    let entries = take(&log);
    assert!(entries.iter().all(|e| e.starts_with('v')), "{entries:?}");
    assert_eq!(entries.last().map(String::as_str), Some("v end"));
    let total: f64 = entries
        .iter()
        .filter_map(|e| e.strip_prefix("v Some(")?.strip_suffix(')')?.parse::<f64>().ok())
        .sum();
    // The two recognizers compete, so the vertical one wins once the
    // tester's first 20 px step crosses the slop; `DragStartBehavior::Start`
    // drops that step.
    assert!(
        (total - (60.0 - crate::testing::DRAG_SLOP)).abs() < 1e-9,
        "{entries:?}"
    );

    t.drag_from(center, Offset::new(-60.0, 0.0));
    let entries = take(&log);
    assert!(entries.iter().all(|e| e.starts_with('h')), "{entries:?}");
    assert_eq!(entries.last().map(String::as_str), Some("h end"));
    assert!(t.owner().gesture_system().arena().is_empty());
}

#[test]
fn pan_details_are_local_under_a_scaled_parent() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b, c) = (log.clone(), log.clone(), log.clone());
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            Transform::new(Affine::scale(2.0, 2.0)).child(
                GestureDetector::new()
                    .on_pan_start(move |_, s| {
                        push(
                            &a,
                            format!("start {:?} {:?}", s.local_position, s.global_position),
                        );
                    })
                    .on_pan_update(move |_, u| push(&b, format!("{:?} {:?}", u.delta, u.local_position)))
                    .on_pan_end(move |_, _| push(&c, "end"))
                    .child(SizedBox::new(100.0, 100.0).child(ColoredBox::new(Color::RED))),
            ),
        ),
    )
    .unwrap();
    // (20, 20) global is (10, 10) local. Move 40 px right in two steps.
    let mut g = t.start_gesture(Offset::new(20.0, 20.0));
    g.move_by(&mut t, Offset::new(24.0, 0.0));
    g.move_by(&mut t, Offset::new(16.0, 0.0));
    g.up(&mut t);
    let entries = take(&log);
    // The pan is the only recognizer, so it wins the arena at the down
    // (as in Flutter) and every movement is an update.
    assert_eq!(
        entries[0],
        "start Offset { dx: 10.0, dy: 10.0 } Offset { dx: 20.0, dy: 20.0 }"
    );
    let deltas: Vec<&str> = entries[1..entries.len() - 1].iter().map(String::as_str).collect();
    assert_eq!(
        deltas,
        [
            "Offset { dx: 12.0, dy: 0.0 } Offset { dx: 22.0, dy: 10.0 }",
            "Offset { dx: 8.0, dy: 0.0 } Offset { dx: 30.0, dy: 10.0 }"
        ],
        "local deltas are half the global ones"
    );
    assert_eq!(entries.last().map(String::as_str), Some("end"));
}

#[test]
fn scale_with_two_pointers() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b, c) = (log.clone(), log.clone(), log.clone());
    t.pump_widget(
        GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_scale_start(move |_, s| push(&a, format!("start {}", s.pointer_count)))
            .on_scale_update(move |_, u| {
                push(
                    &b,
                    format!("update {:.3} {} {:?}", u.scale, u.pointer_count, u.focal_point),
                );
            })
            .on_scale_end(move |_, e| push(&c, format!("end {}", e.pointer_count))),
    )
    .unwrap();
    let mut p1 = t.start_gesture(Offset::new(100.0, 100.0));
    let mut p2 = t.start_gesture(Offset::new(200.0, 100.0));
    p2.move_to(&mut t, Offset::new(300.0, 100.0));
    let entries = take(&log);
    assert!(entries.iter().any(|e| e.starts_with("start")), "{entries:?}");
    assert_eq!(
        entries.last().map(String::as_str),
        Some("update 2.000 2 Offset { dx: 200.0, dy: 100.0 }"),
        "{entries:?}"
    );
    p2.up(&mut t);
    p1.up(&mut t);
    let entries = take(&log);
    assert!(entries.iter().any(|e| e.starts_with("end")), "{entries:?}");
    assert!(t.owner().gesture_system().arena().is_empty());
}

/// A stack with a full-size listener behind a 100 x 100 listener with the
/// given behavior and an empty (not hittable) child.
fn behavior_stack(behavior: HitTestBehavior, log: &Log) -> Widget {
    let (a, b) = (log.clone(), log.clone());
    Stack::new([
        Positioned::fill(
            Listener::new()
                .behavior(HitTestBehavior::Opaque)
                .on_pointer_down(move |_, _| push(&a, "back")),
        )
        .into_widget(),
        Positioned::new(
            Listener::new()
                .behavior(behavior)
                .on_pointer_down(move |_, e| push(&b, format!("front {:?}", e.local_position)))
                .child(SizedBox::new(100.0, 100.0)),
        )
        .left(50.0)
        .top(50.0)
        .into_widget(),
    ])
    .into_widget()
}

#[test]
fn hit_test_behaviors() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let p = Offset::new(60.0, 70.0);

    t.pump_widget(behavior_stack(HitTestBehavior::DeferToChild, &log))
        .unwrap();
    t.tap_at(p);
    assert_eq!(
        take(&log),
        ["back"],
        "an empty child is not hit, so neither is the front"
    );

    t.pump_widget(behavior_stack(HitTestBehavior::Opaque, &log))
        .unwrap();
    t.tap_at(p);
    assert_eq!(
        take(&log),
        ["front Offset { dx: 10.0, dy: 20.0 }"],
        "opaque hides the back"
    );

    t.pump_widget(behavior_stack(HitTestBehavior::Translucent, &log))
        .unwrap();
    t.tap_at(p);
    assert_eq!(
        take(&log),
        ["front Offset { dx: 10.0, dy: 20.0 }", "back"],
        "translucent gets the event and lets the back get it too"
    );

    // The default detector behavior without a child is translucent.
    assert_eq!(
        GestureDetector::new().effective_behavior(),
        HitTestBehavior::Translucent
    );
}

#[test]
fn removing_a_detector_mid_gesture_cancels_and_does_not_crash() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let detector_log = log.clone();
    let widget = StatefulBuilder::new(true, move |_cx, show, _handle| {
        let (a, b, c) = (detector_log.clone(), detector_log.clone(), detector_log.clone());
        if *show {
            boxed(
                GestureDetector::new()
                    .on_tap_down(move |_, _| push(&a, "tap down"))
                    .on_tap_cancel(move |_| push(&b, "tap cancel"))
                    .on_pan_cancel(move |_| push(&c, "pan cancel")),
            )
        } else {
            SizedBox::shrink().into_widget()
        }
    });
    t.pump_widget(widget).unwrap();
    let builder = super::find_one::<StatefulBuilder<bool>>(&t);
    let mut g = t.start_gesture(Offset::new(10.0, 10.0));
    t.pump_duration(PRESS_TIMEOUT).unwrap();
    assert_eq!(take(&log), ["tap down"]);

    crate::StateHandle::<crate::StatefulBuilderState<bool>>::new(builder)
        .set_state(&mut t, |s| s.value = false);
    t.pump().unwrap();
    let entries = take(&log);
    assert!(entries.contains(&"tap cancel".to_owned()), "{entries:?}");
    // Like Flutter's `DragGestureRecognizer.dispose`, a disposed pan that
    // had not started reports nothing.
    assert!(!entries.contains(&"pan cancel".to_owned()), "{entries:?}");
    // The pointer carries on and leaves without trouble.
    assert_eq!(g.move_by(&mut t, Offset::new(50.0, 0.0)), 0);
    assert_eq!(g.up(&mut t), 0);
    t.pump().unwrap();
    assert!(t.owner().gesture_system().arena().is_empty());
    assert!(!t.owner().gesture_system().has_routes());
    assert!(take(&log).is_empty());
}

#[test]
fn removing_a_detector_during_an_accepted_drag_is_quiet() {
    // Flutter's `DragGestureRecognizer.dispose` reports nothing for a drag
    // in progress; neither does molt.
    let log = new_log();
    let mut t = WidgetTester::new();
    let detector_log = log.clone();
    let widget = StatefulBuilder::new(true, move |_cx, show, _handle| {
        let (a, b) = (detector_log.clone(), detector_log.clone());
        if *show {
            boxed(
                GestureDetector::new()
                    .on_pan_update(move |_, _| push(&a, "update"))
                    .on_pan_end(move |_, _| push(&b, "end")),
            )
        } else {
            SizedBox::shrink().into_widget()
        }
    });
    t.pump_widget(widget).unwrap();
    let builder = super::find_one::<StatefulBuilder<bool>>(&t);
    let mut g = t.start_gesture(Offset::new(10.0, 10.0));
    g.move_by(&mut t, Offset::new(30.0, 0.0));
    assert_eq!(take(&log), ["update"]);
    crate::StateHandle::<crate::StatefulBuilderState<bool>>::new(builder)
        .set_state(&mut t, |s| s.value = false);
    t.pump().unwrap();
    g.move_by(&mut t, Offset::new(30.0, 0.0));
    g.up(&mut t);
    assert!(take(&log).is_empty());
    assert!(t.owner().gesture_system().arena().is_empty());
    assert!(!t.owner().gesture_system().has_routes());
}

#[test]
fn set_state_from_a_drag_callback_rebuilds() {
    let mut t = WidgetTester::new();
    let widget = StatefulBuilder::new(Offset::ZERO, |_cx, offset, handle| {
        Stack::new([Positioned::new(
            GestureDetector::new()
                .on_pan_update(move |cx, u| {
                    handle.set_state(cx, |s| s.value += u.delta);
                })
                .child(SizedBox::new(50.0, 50.0).child(ColoredBox::new(Color::GREEN))),
        )
        .left(offset.dx)
        .top(offset.dy)
        .into_widget()])
        .into_widget()
    });
    t.pump_widget(widget).unwrap();
    let colored = super::find_one::<ColoredBox>(&t);
    t.drag_from(Offset::new(25.0, 25.0), Offset::new(100.0, 40.0));
    assert!(t.owner().needs_build());
    t.pump().unwrap();
    let rect = t.rect(colored).unwrap();
    // The 20 px slop box is crossed before the drag starts; with the
    // default start behavior the part beyond the slop is reported.
    assert!(rect.left > 50.0 && rect.top > 0.0, "{rect:?}");
    let builder = super::find_one::<StatefulBuilder<Offset>>(&t);
    let value = t
        .state::<crate::StatefulBuilderState<Offset>, _>(builder, |s| s.value)
        .unwrap();
    assert_eq!((rect.left, rect.top), (value.dx, value.dy));
}

#[test]
fn fling_reports_velocity() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let end_log = log.clone();
    t.pump_widget(
        GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_horizontal_drag_end(move |_, e| {
                push(&end_log, format!("{:.0}", e.velocity.pixels_per_second.dx));
            }),
    )
    .unwrap();
    let before = t.now();
    t.fling_from(Offset::new(100.0, 100.0), Offset::new(300.0, 0.0), 1000.0);
    assert!(t.now() > before, "the fling takes time");
    let entries = take(&log);
    let v: f64 = entries[0].parse().unwrap();
    assert!((v - 1000.0).abs() < 50.0, "{entries:?}");
}

#[test]
fn listener_gets_down_move_up_in_local_coordinates_even_outside() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b, c) = (log.clone(), log.clone(), log.clone());
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            Transform::new(Affine::translate(Offset::new(100.0, 0.0))).child(
                Listener::new()
                    .on_pointer_down(move |_, e| push(&a, format!("down {:?}", e.local_position)))
                    .on_pointer_move(move |_, e| push(&b, format!("move {:?}", e.local_delta)))
                    .on_pointer_up(move |_, e| push(&c, format!("up {:?}", e.local_position)))
                    .child(SizedBox::new(50.0, 50.0).child(ColoredBox::new(Color::RED))),
            ),
        ),
    )
    .unwrap();
    let mut g = t.start_gesture(Offset::new(110.0, 10.0));
    g.move_by(&mut t, Offset::new(200.0, 0.0));
    g.up(&mut t);
    assert_eq!(
        take(&log),
        [
            "down Offset { dx: 10.0, dy: 10.0 }",
            "move Offset { dx: 200.0, dy: 0.0 }",
            "up Offset { dx: 210.0, dy: 10.0 }"
        ]
    );
}

/// Two nested regions at `left`: outer 200 x 200, inner 100 x 100.
fn regions(left: f64, log: &Log) -> Widget {
    let region = |name: &'static str, size: f64, child: Option<Widget>| {
        let (a, b, c) = (log.clone(), log.clone(), log.clone());
        let mut region = MouseRegion::new()
            .on_enter(move |_, _| push(&a, format!("enter {name}")))
            .on_exit(move |_, _| push(&b, format!("exit {name}")))
            .on_hover(move |_, e| push(&c, format!("hover {name} {:?}", e.local_position)))
            .cursor(if name == "inner" {
                MouseCursor::Click
            } else {
                MouseCursor::Defer
            });
        let mut sized = SizedBox::new(size, size);
        if let Some(child) = child {
            sized = sized.child(Align::new(Alignment::TOP_LEFT).child(child));
        }
        region = region.child(sized);
        region.into_widget()
    };
    let inner = region("inner", 100.0, None);
    Stack::new([Positioned::new(region("outer", 200.0, Some(inner)))
        .left(left)
        .top(0.0)
        .into_widget()])
    .into_widget()
}

#[test]
fn mouse_regions_report_enter_exit_in_flutter_order() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(regions(0.0, &log)).unwrap();
    assert_eq!(t.owner().mouse_cursor(), MouseCursor::Basic);

    t.hover_at(Offset::new(50.0, 50.0));
    assert_eq!(
        take(&log),
        [
            "enter outer",
            "enter inner",
            "hover inner Offset { dx: 50.0, dy: 50.0 }",
            "hover outer Offset { dx: 50.0, dy: 50.0 }"
        ],
        "enters outermost first, then hover deepest first"
    );
    assert_eq!(t.owner().mouse_cursor(), MouseCursor::Click);

    t.hover_at(Offset::new(150.0, 50.0));
    assert_eq!(
        take(&log),
        ["exit inner", "hover outer Offset { dx: 150.0, dy: 50.0 }"]
    );
    assert_eq!(t.owner().mouse_cursor(), MouseCursor::Basic, "outer defers");

    t.hover_at(Offset::new(50.0, 50.0));
    take(&log);
    t.hover_at(Offset::new(500.0, 500.0));
    assert_eq!(take(&log), ["exit inner", "exit outer"], "exits deepest first");

    t.hover_at(Offset::new(50.0, 50.0));
    take(&log);
    t.mouse_exit();
    assert_eq!(take(&log), ["exit inner", "exit outer"]);
}

#[test]
fn regions_moving_under_a_still_mouse_get_enter_and_exit_after_the_frame() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(regions(0.0, &log)).unwrap();
    t.hover_at(Offset::new(150.0, 50.0));
    assert_eq!(
        take(&log),
        ["enter outer", "hover outer Offset { dx: 150.0, dy: 50.0 }"]
    );

    // Move the regions right by 100: the mouse is now over the inner one.
    t.pump_widget(regions(100.0, &log)).unwrap();
    assert_eq!(take(&log), ["enter inner"]);
    // Move them far away: both exit, deepest first.
    t.pump_widget(regions(400.0, &log)).unwrap();
    assert_eq!(take(&log), ["exit inner", "exit outer"]);
    // A frame with nothing changed reports nothing.
    t.pump().unwrap();
    assert!(take(&log).is_empty());
}

#[test]
fn a_removed_region_gets_no_exit() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(regions(0.0, &log)).unwrap();
    t.hover_at(Offset::new(50.0, 50.0));
    take(&log);
    t.pump_widget(SizedBox::new(10.0, 10.0)).unwrap();
    assert!(take(&log).is_empty());
    assert_eq!(t.owner().mouse_cursor(), MouseCursor::Basic);
    assert!(t.owner().is_mouse_tracked());
    assert_eq!(
        t.size(super::find_one::<SizedBox>(&t)),
        Some(Size::new(800.0, 600.0))
    );
}

/// `fling_from` sends Flutter's 50 evenly spaced moves. The velocity
/// tracker keeps the last 20 samples, so a fling only counts when those
/// cover more than the touch slop (18 px): about 47 px in all. A 40 px
/// fling ends with zero velocity, exactly as Flutter's `flingFrom` does
/// with `kHistorySize = 20` and `isFlingGesture`'s minimum distance.
#[test]
fn short_flings_end_without_velocity_like_flutter() {
    use std::cell::Cell;
    use std::rc::Rc;
    let velocity = Rc::new(Cell::new(None));
    let mut t = WidgetTester::new();
    let v = velocity.clone();
    t.pump_widget(
        crate::GestureDetector::new()
            .behavior(crate::HitTestBehavior::Opaque)
            .on_vertical_drag_end(move |_cx, d| v.set(Some(d.velocity.pixels_per_second.dy)))
            .child(crate::SizedBox::new(400.0, 400.0)),
    )
    .unwrap();
    t.fling_from(
        molt_core::Offset::new(100.0, 300.0),
        molt_core::Offset::new(0.0, -40.0),
        1000.0,
    );
    assert_eq!(velocity.get(), Some(0.0));
    t.fling_from(
        molt_core::Offset::new(100.0, 300.0),
        molt_core::Offset::new(0.0, -60.0),
        1000.0,
    );
    let dy = velocity.get().unwrap();
    assert!((dy + 1000.0).abs() < 50.0, "{dy}");
}
