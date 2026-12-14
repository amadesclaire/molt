//! `Dismissible`: drag past the threshold to slide out, shrink and
//! dismiss; snap back below it; confirm vetoes; direction limits;
//! background choice.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use molt_core::{Alignment, Offset};

use super::find_one;
use crate::testing::WidgetTester;
use crate::{Align, DismissDirection, Dismissible, DismissibleState, IntoWidget, Key, SizedBox, Widget};

#[derive(Default)]
struct Log {
    dismissed: RefCell<Vec<DismissDirection>>,
    resized: Cell<usize>,
    confirms: Cell<usize>,
}

fn place(d: Dismissible) -> Widget {
    Align::new(Alignment::TOP_LEFT).child(d).into_widget()
}

fn item() -> Dismissible {
    Dismissible::new(
        SizedBox::new(200.0, 50.0)
            .into_widget()
            .with_key(Key::value("item")),
    )
    .background(SizedBox::expand().into_widget().with_key(Key::value("bg")))
}

fn logged(d: Dismissible, log: &Rc<Log>) -> Dismissible {
    let a = log.clone();
    let b = log.clone();
    d.on_dismissed(move |_, dir| a.dismissed.borrow_mut().push(dir))
        .on_resize(move |_| b.resized.set(b.resized.get() + 1))
}

fn fraction(t: &WidgetTester) -> f64 {
    t.state(find_one::<Dismissible>(t), DismissibleState::slide_fraction)
        .unwrap()
}

fn resizing(t: &WidgetTester) -> bool {
    t.state(find_one::<Dismissible>(t), DismissibleState::is_resizing)
        .unwrap()
}

fn item_left(t: &WidgetTester) -> f64 {
    t.global_rect(t.find_by_key(&Key::value("item"))[0]).unwrap().left
}

fn height(t: &WidgetTester) -> f64 {
    t.size(find_one::<Dismissible>(t)).unwrap().height
}

/// Slowly drags by `dx` from the middle of the item: small timed moves so
/// the release velocity stays well under the fling speed.
fn slow_drag(t: &mut WidgetTester, dx: f64, dy: f64) {
    let mut g = t.start_gesture(Offset::new(100.0, 25.0));
    let steps = 20;
    for _ in 0..steps {
        t.pump_duration(Duration::from_millis(50)).unwrap();
        g.move_by(t, Offset::new(dx / 20.0, dy / 20.0));
    }
    t.pump_duration(Duration::from_millis(200)).unwrap();
    g.up(t);
}

#[test]
fn drag_past_threshold_slides_out_then_shrinks_and_dismisses() {
    let log = Rc::new(Log::default());
    let mut t = WidgetTester::new();
    t.pump_widget(place(logged(item(), &log))).unwrap();
    assert!((height(&t) - 50.0).abs() < 1e-9);

    let mut g = t.start_gesture(Offset::new(100.0, 25.0));
    for _ in 0..12 {
        t.pump_duration(Duration::from_millis(50)).unwrap();
        g.move_by(&mut t, Offset::new(10.0, 0.0));
    }
    t.pump().unwrap();
    // The child follows the pointer and the background shows behind it.
    let left = item_left(&t);
    assert!(left > 80.0 && left <= 120.0, "{left}");
    assert!((fraction(&t) - left / 200.0).abs() < 1e-9);
    assert_eq!(t.find_by_key(&Key::value("bg")).len(), 1);

    t.pump_duration(Duration::from_millis(200)).unwrap();
    g.up(&mut t);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(250)).unwrap();
    t.pump().unwrap();
    assert!(resizing(&t));
    assert!(log.dismissed.borrow().is_empty());

    // Halfway through the 300 ms shrink: Interval(0.4, 1, ease) at 0.5.
    t.pump_duration(Duration::from_millis(150)).unwrap();
    let h = height(&t);
    assert!(h > 0.0 && h < 50.0, "{h}");
    assert!(log.resized.get() > 0);

    t.pump_and_settle().unwrap();
    assert!(height(&t).abs() < 1e-9);
    assert_eq!(*log.dismissed.borrow(), vec![DismissDirection::StartToEnd]);
}

#[test]
fn below_threshold_snaps_back() {
    let log = Rc::new(Log::default());
    let mut t = WidgetTester::new();
    t.pump_widget(place(logged(item(), &log))).unwrap();
    slow_drag(&mut t, 60.0, 0.0);
    t.pump().unwrap();
    assert!(fraction(&t) > 0.0);
    t.pump_and_settle().unwrap();
    assert!(fraction(&t).abs() < 1e-9);
    assert!(item_left(&t).abs() < 1e-9);
    assert!(log.dismissed.borrow().is_empty());
    assert!(!resizing(&t));
}

#[test]
fn fling_dismisses_below_threshold() {
    let log = Rc::new(Log::default());
    let mut t = WidgetTester::new();
    t.pump_widget(place(logged(item(), &log))).unwrap();
    t.fling_from(Offset::new(100.0, 25.0), Offset::new(-60.0, 0.0), 1500.0);
    t.pump_and_settle().unwrap();
    assert_eq!(*log.dismissed.borrow(), vec![DismissDirection::EndToStart]);
}

#[test]
fn confirm_false_slides_back_and_threshold_is_per_direction() {
    let log = Rc::new(Log::default());
    let mut t = WidgetTester::new();
    let c = log.clone();
    let d = logged(item(), &log)
        .dismiss_threshold(DismissDirection::StartToEnd, 0.2)
        .confirm_dismiss(move |_, dir| {
            assert_eq!(dir, DismissDirection::StartToEnd);
            c.confirms.set(c.confirms.get() + 1);
            false
        });
    t.pump_widget(place(d)).unwrap();
    // 60 of 200 is past the 0.2 threshold set for this direction.
    slow_drag(&mut t, 60.0, 0.0);
    t.pump_and_settle().unwrap();
    assert_eq!(log.confirms.get(), 1);
    assert!(fraction(&t).abs() < 1e-9);
    assert!(log.dismissed.borrow().is_empty());
    assert!(!resizing(&t));
    assert!((height(&t) - 50.0).abs() < 1e-9);
}

#[test]
fn direction_limits_and_no_resize() {
    let log = Rc::new(Log::default());
    let mut t = WidgetTester::new();
    let d = logged(item(), &log)
        .direction(DismissDirection::EndToStart)
        .resize_duration(None);
    t.pump_widget(place(d.clone())).unwrap();
    // The wrong way does not move it.
    slow_drag(&mut t, 120.0, 0.0);
    t.pump().unwrap();
    assert!(fraction(&t).abs() < 1e-9);
    t.pump_and_settle().unwrap();
    assert!(log.dismissed.borrow().is_empty());

    slow_drag(&mut t, -120.0, 0.0);
    t.pump_and_settle().unwrap();
    assert_eq!(*log.dismissed.borrow(), vec![DismissDirection::EndToStart]);
    assert_eq!(log.resized.get(), 0);
    assert!(!resizing(&t));
}

#[test]
fn secondary_background_and_vertical() {
    let mut t = WidgetTester::new();
    let d = item().secondary_background(SizedBox::expand().into_widget().with_key(Key::value("bg2")));
    t.pump_widget(place(d)).unwrap();
    let mut g = t.start_gesture(Offset::new(100.0, 25.0));
    for _ in 0..4 {
        t.pump_duration(Duration::from_millis(50)).unwrap();
        g.move_by(&mut t, Offset::new(-10.0, 0.0));
    }
    t.pump().unwrap();
    assert_eq!(t.find_by_key(&Key::value("bg2")).len(), 1);
    assert!(t.find_by_key(&Key::value("bg")).is_empty());
    g.up(&mut t);
    t.pump_and_settle().unwrap();

    let log = Rc::new(Log::default());
    t.pump_widget(place(logged(item().direction(DismissDirection::Up), &log)))
        .unwrap();
    slow_drag(&mut t, 0.0, -40.0);
    t.pump_and_settle().unwrap();
    assert_eq!(*log.dismissed.borrow(), vec![DismissDirection::Up]);
    assert!(t.size(find_one::<Dismissible>(&t)).unwrap().width.abs() < 1e-9);
}
