//! `Draggable`, `LongPressDraggable` and `DragTarget`: feedback in the
//! overlay, typed acceptance, will-accept, leave, move and drop callbacks.

use std::time::Duration;

use molt_core::{Color, Offset, Rect};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    ColoredBox, DragAnchor, DragTarget, DragTargetState, Draggable, DraggableState, IntoWidget, Key,
    LongPressDraggable, Overlay, OverlayEntry, Positioned, SizedBox, Stack, Text, Widget,
};

fn square(color: Color) -> Widget {
    SizedBox::new(50.0, 50.0)
        .child(ColoredBox::new(color))
        .into_widget()
}

fn feedback() -> Widget {
    SizedBox::new(40.0, 40.0)
        .into_widget()
        .with_key(Key::value("feedback"))
}

/// The draggable at (0, 0) and the target at (200, 200), both 50 x 50,
/// in an overlay that fills the window.
fn app(draggable: Widget, target: Widget) -> Widget {
    let content = Stack::new([
        Positioned::new(draggable).left(0.0).top(0.0).into_widget(),
        Positioned::new(target).left(200.0).top(200.0).into_widget(),
    ])
    .into_widget();
    Overlay::new(vec![OverlayEntry::new(move |_| content.clone())]).into_widget()
}

fn logging_target<T: Clone + std::fmt::Debug + 'static>(log: &Log) -> DragTarget<T> {
    let (built, accepted, left, moved) = (log.clone(), log.clone(), log.clone(), log.clone());
    DragTarget::<T>::new(move |_cx, candidates, rejected| {
        push(
            &built,
            format!("build {candidates:?} rejected {}", rejected.len()),
        );
        square(Color::BLACK)
    })
    .on_accept_with_details(move |_cx, d| {
        push(
            &accepted,
            format!("accept {:?} at {:.0},{:.0}", d.data, d.offset.dx, d.offset.dy),
        );
    })
    .on_leave(move |_cx, d| push(&left, format!("leave {d:?}")))
    .on_move(move |_cx, d| push(&moved, format!("move {:?}", d.data)))
}

fn logging_draggable(log: &Log, data: i32) -> Draggable<i32> {
    let (started, ended, completed, canceled) = (log.clone(), log.clone(), log.clone(), log.clone());
    Draggable::new(data, square(Color::WHITE), feedback())
        .on_drag_started(move |_cx| push(&started, "started"))
        .on_drag_end(move |_cx, d| push(&ended, format!("end accepted={}", d.was_accepted)))
        .on_drag_completed(move |_cx| push(&completed, "completed"))
        .on_draggable_canceled(move |_cx, _v, _o| push(&canceled, "canceled"))
}

fn feedback_rect(t: &WidgetTester) -> Option<Rect> {
    let found = t.find_by_key(&Key::value("feedback"));
    found.first().and_then(|&e| t.global_rect(e))
}

/// Drags from `from` to `to` in a few moves, pumping after each.
fn drag(t: &mut WidgetTester, from: Offset, to: Offset, log_moves: bool) -> crate::testing::TestGesture {
    let mut g = t.start_gesture(from);
    let steps = 5;
    let step = (to - from) * (1.0 / f64::from(steps));
    for _ in 0..steps {
        g.move_by(t, step);
        if log_moves {
            t.pump().unwrap();
        }
    }
    t.pump().unwrap();
    g
}

#[test]
fn dropping_on_a_target_of_the_same_type_delivers_the_data() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        logging_draggable(&log, 7).into_widget(),
        logging_target::<i32>(&log).into_widget(),
    ))
    .unwrap();
    assert_eq!(take(&log), ["build [] rejected 0"]);
    assert!(feedback_rect(&t).is_none(), "no feedback before a drag");
    let g = drag(&mut t, Offset::new(25.0, 25.0), Offset::new(225.0, 225.0), false);
    // The feedback started at the child's origin and followed the pointer.
    assert_eq!(feedback_rect(&t), Some(Rect::from_ltwh(200.0, 200.0, 40.0, 40.0)));
    let entries = take(&log);
    assert_eq!(entries[0], "started");
    assert!(entries.contains(&"move 7".to_owned()), "{entries:?}");
    assert_eq!(entries.last().map(String::as_str), Some("build [7] rejected 0"));
    let draggable = super::find_one::<Draggable<i32>>(&t);
    assert!(
        t.state::<DraggableState<i32>, _>(draggable, DraggableState::is_dragging)
            .unwrap()
    );
    let mut g = g;
    g.up(&mut t);
    t.pump().unwrap();
    assert_eq!(
        take(&log),
        [
            "accept 7 at 200,200",
            "end accepted=true",
            "completed",
            "build [] rejected 0"
        ]
    );
    assert!(feedback_rect(&t).is_none(), "the feedback entry is gone");
    assert!(!crate::drag_target::has_drag_overlay(&t, draggable));
}

#[test]
fn a_target_of_another_type_rejects_the_data() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        logging_draggable(&log, 7).into_widget(),
        logging_target::<String>(&log).into_widget(),
    ))
    .unwrap();
    take(&log);
    let mut g = drag(&mut t, Offset::new(25.0, 25.0), Offset::new(225.0, 225.0), false);
    let target = super::find_one::<DragTarget<String>>(&t);
    assert_eq!(
        t.state::<DragTargetState<String>, _>(target, DragTargetState::rejected_count),
        Some(1)
    );
    g.up(&mut t);
    t.pump().unwrap();
    let entries = take(&log);
    assert!(entries.contains(&"leave None".to_owned()), "{entries:?}");
    assert!(entries.contains(&"canceled".to_owned()), "{entries:?}");
    assert!(!entries.iter().any(|e| e.starts_with("accept")), "{entries:?}");
}

#[test]
fn on_will_accept_can_refuse_and_leaving_reports_the_data() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let target = logging_target::<i32>(&log).on_will_accept(|_cx, v| *v > 10);
    t.pump_widget(app(
        logging_draggable(&log, 7).into_widget(),
        target.into_widget(),
    ))
    .unwrap();
    take(&log);
    let mut g = drag(&mut t, Offset::new(25.0, 25.0), Offset::new(225.0, 225.0), false);
    assert!(take(&log).contains(&"build [] rejected 1".to_owned()));
    // Move off the target: it is left with the data.
    g.move_by(&mut t, Offset::new(200.0, 0.0));
    t.pump().unwrap();
    assert_eq!(take(&log), ["leave Some(7)", "build [] rejected 0"]);
    g.up(&mut t);
    t.pump().unwrap();
    assert_eq!(take(&log), ["end accepted=false", "canceled"]);
}

#[test]
fn child_when_dragging_replaces_the_child_during_a_drag() {
    let mut t = WidgetTester::new();
    let draggable = Draggable::new(1, Text::new("idle"), feedback()).child_when_dragging(Text::new("away"));
    t.pump_widget(app(
        draggable.into_widget(),
        DragTarget::<i32>::new(|_, _, _| SizedBox::new(50.0, 50.0).into_widget()).into_widget(),
    ))
    .unwrap();
    assert_eq!(t.find_text("idle").len(), 1);
    let mut g = drag(&mut t, Offset::new(5.0, 5.0), Offset::new(100.0, 5.0), false);
    assert_eq!(t.find_text("idle").len(), 0);
    assert_eq!(t.find_text("away").len(), 1);
    g.up(&mut t);
    t.pump().unwrap();
    assert_eq!(t.find_text("idle").len(), 1);
}

#[test]
fn pointer_anchor_and_axis_restrict_the_feedback() {
    let mut t = WidgetTester::new();
    let draggable = Draggable::new(1, square(Color::WHITE), feedback())
        .drag_anchor(DragAnchor::Pointer)
        .axis(molt_core::Axis::Horizontal);
    t.pump_widget(app(
        draggable.into_widget(),
        DragTarget::<i32>::new(|_, _, _| SizedBox::new(50.0, 50.0).into_widget()).into_widget(),
    ))
    .unwrap();
    let mut g = drag(&mut t, Offset::new(10.0, 20.0), Offset::new(110.0, 120.0), false);
    // Anchored at the pointer, moved only horizontally.
    assert_eq!(feedback_rect(&t), Some(Rect::from_ltwh(110.0, 20.0, 40.0, 40.0)));
    g.up(&mut t);
    t.pump().unwrap();
}

#[test]
fn a_long_press_draggable_starts_only_after_the_long_press() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let started = log.clone();
    let accepted = log.clone();
    let draggable = LongPressDraggable::new(3, square(Color::WHITE), feedback())
        .map(|d| d.on_drag_started(move |_cx| push(&started, "started")));
    let target = DragTarget::<i32>::new(|_, _, _| square(Color::BLACK))
        .on_accept(move |_cx, v| push(&accepted, format!("accept {v}")));
    t.pump_widget(app(draggable.into_widget(), target.into_widget()))
        .unwrap();
    // A quick drag does nothing.
    let mut g = drag(&mut t, Offset::new(25.0, 25.0), Offset::new(225.0, 225.0), false);
    g.up(&mut t);
    t.pump().unwrap();
    assert!(take(&log).is_empty());
    // Hold, then move and drop.
    let mut g = t.start_gesture(Offset::new(25.0, 25.0));
    t.pump_duration(Duration::from_millis(600)).unwrap();
    assert_eq!(take(&log), ["started"]);
    assert!(feedback_rect(&t).is_some());
    for _ in 0..4 {
        g.move_by(&mut t, Offset::new(50.0, 50.0));
        t.pump().unwrap();
    }
    g.up(&mut t);
    t.pump().unwrap();
    assert_eq!(take(&log), ["accept 3"]);
}

#[test]
fn zero_max_simultaneous_drags_disables_dragging() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        logging_draggable(&log, 7).max_simultaneous_drags(0).into_widget(),
        logging_target::<i32>(&log).into_widget(),
    ))
    .unwrap();
    take(&log);
    let mut g = drag(&mut t, Offset::new(25.0, 25.0), Offset::new(225.0, 225.0), false);
    g.up(&mut t);
    t.pump().unwrap();
    assert!(take(&log).is_empty());
}
