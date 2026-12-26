//! `InteractiveViewer`: pan within boundaries, pinch zoom about the focal
//! point, scale limits, wheel zoom, the controller, the pan glide.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{Affine, Alignment, EdgeInsets, Offset};

use crate::testing::WidgetTester;
use crate::{Align, InteractiveViewer, IntoWidget, Key, PanAxis, SizedBox, TransformationController, Widget};

const MS50: Duration = Duration::from_millis(50);

fn place(viewer: InteractiveViewer) -> Widget {
    Align::new(Alignment::TOP_LEFT)
        .child(SizedBox::new(200.0, 100.0).child(viewer))
        .into_widget()
}

fn content() -> Widget {
    SizedBox::new(200.0, 100.0)
        .into_widget()
        .with_key(Key::value("content"))
}

fn setup(f: impl FnOnce(InteractiveViewer) -> InteractiveViewer) -> (WidgetTester, TransformationController) {
    let mut t = WidgetTester::new();
    let controller = TransformationController::new(t.owner_mut());
    let viewer = f(InteractiveViewer::new(content()).transformation_controller(controller));
    t.pump_widget(place(viewer)).unwrap();
    (t, controller)
}

fn translation(t: &WidgetTester, c: TransformationController) -> Offset {
    let [_, _, _, _, x, y] = c.value(t.owner()).coeffs();
    Offset::new(x, y)
}

fn near(a: Offset, b: Offset) -> bool {
    (a - b).distance() < 1e-6
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn pan_moves_with_the_pointer_inside_the_boundary() {
    let (mut t, c) = setup(|v| v);
    // At scale 1 the child fills the viewport: nothing to pan.
    let mut g = t.start_gesture(Offset::new(100.0, 50.0));
    for _ in 0..4 {
        t.pump_duration(MS50).unwrap();
        g.move_by(&mut t, Offset::new(-15.0, -10.0));
    }
    t.pump_duration(Duration::from_millis(300)).unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert!(near(translation(&t, c), Offset::ZERO));

    c.set_value(t.owner_mut(), Affine::scale(2.0, 2.0));
    t.pump().unwrap();
    let mut g = t.start_gesture(Offset::new(100.0, 50.0));
    t.pump_duration(MS50).unwrap();
    g.move_by(&mut t, Offset::new(-30.0, 0.0));
    t.pump_duration(MS50).unwrap();
    let before = translation(&t, c);
    g.move_by(&mut t, Offset::new(-40.0, -20.0));
    t.pump().unwrap();
    assert!(
        near(translation(&t, c) - before, Offset::new(-40.0, -20.0)),
        "{:?}",
        translation(&t, c)
    );
    // The child is painted (and hit) through the transform.
    let rect = t.global_rect(t.find_by_key(&Key::value("content"))[0]).unwrap();
    assert!(close(rect.left, translation(&t, c).dx));
    assert!(close(rect.width(), 400.0));
    // Far past the edge: the viewport stops at the child's far corner.
    t.pump_duration(MS50).unwrap();
    g.move_by(&mut t, Offset::new(-500.0, -500.0));
    t.pump().unwrap();
    assert!(near(translation(&t, c), Offset::new(-200.0, -100.0)));
    t.pump_duration(MS50).unwrap();
    g.move_by(&mut t, Offset::new(900.0, 900.0));
    t.pump().unwrap();
    assert!(near(translation(&t, c), Offset::ZERO));
    t.pump_duration(Duration::from_millis(300)).unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert!(near(translation(&t, c), Offset::ZERO));
}

#[test]
fn pan_axis_and_margin() {
    let (mut t, c) = setup(|v| {
        v.pan_axis(PanAxis::Horizontal)
            .boundary_margin(EdgeInsets::all(20.0))
    });
    let mut g = t.start_gesture(Offset::new(100.0, 50.0));
    t.pump_duration(MS50).unwrap();
    g.move_by(&mut t, Offset::new(30.0, 0.0));
    t.pump_duration(MS50).unwrap();
    g.move_by(&mut t, Offset::new(50.0, 50.0));
    t.pump().unwrap();
    // Only horizontal, and at most the 20 px margin.
    assert!(
        near(translation(&t, c), Offset::new(20.0, 0.0)),
        "{:?}",
        translation(&t, c)
    );
    t.pump_duration(Duration::from_millis(300)).unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
}

#[test]
fn pinch_zooms_about_the_focal_point_within_limits() {
    // Unbounded, so the intermediate focal points (one pointer moves at a
    // time) never meet an edge.
    let (mut t, c) = setup(|v| v.max_scale(3.0).boundary_margin(EdgeInsets::all(f64::INFINITY)));
    let mut a = t.start_gesture(Offset::new(60.0, 50.0));
    let mut b = t.start_gesture(Offset::new(140.0, 50.0));
    // Spread symmetrically: the focal point stays at (100, 50).
    let mut spread = |t: &mut WidgetTester, half: f64| {
        t.pump_duration(MS50).unwrap();
        a.move_to(t, Offset::new(100.0 - half, 50.0));
        b.move_to(t, Offset::new(100.0 + half, 50.0));
        t.pump().unwrap();
    };
    spread(&mut t, 60.0);
    let s1 = c.scale(t.owner());
    assert!(s1 > 1.0, "{s1}");
    // The scene point under the focal point at the gesture's start (the
    // recognizer starts once both pointers are down) stays under it.
    let pinned = c.to_scene(t.owner(), Offset::new(100.0, 50.0));
    spread(&mut t, 90.0);
    let s2 = c.scale(t.owner());
    assert!(close(s2 / s1, 1.5), "{s1} {s2}");
    assert!(near(c.to_scene(t.owner(), Offset::new(100.0, 50.0)), pinned));
    spread(&mut t, 400.0);
    assert!(close(c.scale(t.owner()), 3.0));
    spread(&mut t, 2.0);
    assert!(close(c.scale(t.owner()), 0.8));
    assert!(near(c.to_scene(t.owner(), Offset::new(100.0, 50.0)), pinned));
    a.up(&mut t);
    b.up(&mut t);
    t.pump_and_settle().unwrap();
}

#[test]
fn wheel_zooms_about_the_pointer_and_reports() {
    let starts = Rc::new(Cell::new(0));
    let ends = Rc::new(Cell::new(0));
    let (s, e) = (starts.clone(), ends.clone());
    let (mut t, c) = setup(move |v| {
        v.on_interaction_start(move |_, _| s.set(s.get() + 1))
            .on_interaction_end(move |_, _| e.set(e.get() + 1))
    });
    t.scroll_wheel_at(Offset::new(50.0, 50.0), Offset::new(0.0, -100.0));
    t.pump().unwrap();
    let s = 0.5_f64.exp();
    assert!(close(c.scale(t.owner()), s));
    assert!(near(
        translation(&t, c),
        Offset::new(50.0 - 50.0 * s, 50.0 - 50.0 * s)
    ));
    assert!(near(
        c.to_scene(t.owner(), Offset::new(50.0, 50.0)),
        Offset::new(50.0, 50.0)
    ));
    assert_eq!((starts.get(), ends.get()), (1, 1));
    // Zooming out stops at 1, where the child covers the viewport.
    t.scroll_wheel_at(Offset::new(50.0, 50.0), Offset::new(0.0, 300.0));
    t.pump().unwrap();
    assert!(close(c.scale(t.owner()), 1.0));
    assert!(near(translation(&t, c), Offset::ZERO));
}

#[test]
fn scale_disabled_ignores_the_wheel_and_controller_rebuilds() {
    let (mut t, c) = setup(|v| v.scale_enabled(false));
    t.scroll_wheel_at(Offset::new(50.0, 50.0), Offset::new(0.0, -100.0));
    t.pump().unwrap();
    assert!(close(c.scale(t.owner()), 1.0));

    c.set_value(
        t.owner_mut(),
        Affine::translate(Offset::new(-30.0, -10.0)) * Affine::scale(2.0, 2.0),
    );
    t.pump().unwrap();
    let rect = t.global_rect(t.find_by_key(&Key::value("content"))[0]).unwrap();
    assert!(close(rect.left, -30.0) && close(rect.top, -10.0) && close(rect.width(), 400.0));
    assert!(near(
        c.to_scene(t.owner(), Offset::new(10.0, 10.0)),
        Offset::new(20.0, 10.0)
    ));
}

#[test]
fn released_pan_glides_and_stays_in_bounds() {
    let (mut t, c) = setup(|v| v);
    c.set_value(
        t.owner_mut(),
        Affine::translate(Offset::new(-100.0, -50.0)) * Affine::scale(2.0, 2.0),
    );
    t.pump().unwrap();
    t.fling_from(Offset::new(150.0, 50.0), Offset::new(-60.0, 0.0), 300.0);
    t.pump().unwrap();
    let released = translation(&t, c).dx;
    assert!(released < -100.0, "{released}");
    t.pump_and_settle().unwrap();
    let rest = translation(&t, c).dx;
    // FrictionSimulation: v / -ln(0.0000135), about 27 px at 300 px/s.
    assert!(
        rest < released - 15.0 && rest > released - 40.0,
        "{released} {rest}"
    );

    // A fast fling stops at the boundary.
    t.fling_from(Offset::new(150.0, 50.0), Offset::new(-80.0, 0.0), 5000.0);
    t.pump_and_settle().unwrap();
    assert!(close(translation(&t, c).dx, -200.0));
}

#[test]
fn trackpad_pan_zoom_scales_through_the_scale_recognizer() {
    let (mut t, c) = setup(|v| v);
    let mut p = molt_gestures::TestPointer::new(77);
    let now = t.now();
    t.send_pointer_event(p.pan_zoom_start(Offset::new(100.0, 50.0), now));
    for step in 1..=4 {
        t.pump_duration(MS50).unwrap();
        let now = t.now();
        let scale = 1.0 + 0.25 * f64::from(step);
        t.send_pointer_event(p.pan_zoom_update(Offset::ZERO, Offset::ZERO, scale, 0.0, now));
    }
    let now = t.now();
    t.send_pointer_event(p.pan_zoom_end(now));
    t.pump_and_settle().unwrap();
    let [a, ..] = c.value(t.owner()).coeffs();
    assert!(a > 1.5, "zoomed in by the trackpad pinch, got scale {a}");
}
