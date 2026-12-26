//! Headless tests of the app core. No GPU needed.

#[allow(dead_code)]
#[path = "../examples/counter.rs"]
mod counter;

use std::sync::Arc;

use molt_core::{Alignment, Color, Offset, Size};
use molt_shell::{AppConfig, AppEvent, AppRunner, PointerKind, TAP_SLOP};
use molt_widgets::{Align, ColoredBox, SizedBox, StateHandle};

use counter::{Counter, CounterState};

fn config(width: f64, height: f64) -> AppConfig {
    AppConfig {
        logical_size: Size::new(width, height),
        scale_factor: 1.0,
        background: Color::WHITE,
    }
}

fn counter_app() -> AppRunner {
    match AppRunner::new(counter::app(), counter::window_config().app_config(1.0)) {
        Ok(app) => app,
        Err(error) => panic!("{error}"),
    }
}

/// The counter's tap count. Helpers avoid `unwrap`, which clippy only
/// allows inside `#[test]` functions.
fn count(app: &AppRunner) -> u32 {
    let owner = app.owner();
    let Some(root) = owner.root() else {
        panic!("no root");
    };
    let counter = owner
        .descendants(root)
        .into_iter()
        .find(|&e| owner.widget(e).is_some_and(molt_widgets::Widget::is::<Counter>));
    let Some(element) = counter else {
        panic!("no counter element");
    };
    let Some(count) = StateHandle::<CounterState>::new(element).read(owner, |s| s.count) else {
        panic!("no counter state");
    };
    count
}

fn down(app: &mut AppRunner, pointer: u64, position: Offset) -> bool {
    app.handle_event(AppEvent::PointerDown {
        pointer,
        position,
        kind: PointerKind::Touch,
    })
}

fn up(app: &mut AppRunner, pointer: u64, position: Offset) -> bool {
    app.handle_event(AppEvent::PointerUp {
        pointer,
        position,
        kind: PointerKind::Touch,
    })
}

fn tap(app: &mut AppRunner, position: Offset) -> bool {
    down(app, 0, position);
    up(app, 0, position)
}

const CENTER: Offset = Offset::new(200.0, 150.0);

#[test]
fn tapping_the_counter_changes_state_and_the_next_frame() {
    let mut app = counter_app();
    assert!(app.needs_frame(), "a fresh app has never been drawn");
    let first = app.draw_frame().unwrap();
    assert!(!first.unchanged);
    assert_eq!((first.physical_width, first.physical_height), (400, 300));
    let first_list = Arc::clone(app.display_list().unwrap());
    assert_eq!(count(&app), 0);

    assert!(tap(&mut app, CENTER), "the tap reached the detector");
    assert_eq!(count(&app), 1);
    assert!(app.needs_frame());

    let second = app.draw_frame().unwrap();
    assert!(!second.unchanged);
    assert!(!Arc::ptr_eq(&first_list, app.display_list().unwrap()));
    assert_ne!(*first_list, **app.display_list().unwrap());
    assert_eq!(app.frame_count(), 2);
}

#[test]
fn the_counter_box_grows_with_the_count() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    // The box is centered, so a point just inside its right edge at count 1
    // is outside it at count 0.
    let edge = Offset::new(200.0 + counter::box_side(1) / 2.0 - 2.0, 150.0);
    assert!(!tap(&mut app, edge), "outside the count-0 box");
    assert!(tap(&mut app, CENTER));
    app.draw_frame().unwrap();
    assert!(tap(&mut app, edge), "inside the count-1 box");
    assert_eq!(count(&app), 2);
}

#[test]
fn a_tap_outside_any_detector_does_nothing() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    assert!(!tap(&mut app, Offset::new(10.0, 10.0)));
    assert_eq!(count(&app), 0);
    assert!(!app.needs_frame());
    assert!(app.draw_frame().unwrap().unchanged);
}

#[test]
fn moving_beyond_the_slop_is_not_a_tap() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    down(&mut app, 3, CENTER);
    app.handle_event(AppEvent::PointerMove {
        pointer: 3,
        position: CENTER + Offset::new(TAP_SLOP + 1.0, 0.0),
        kind: PointerKind::Touch,
    });
    assert!(!up(&mut app, 3, CENTER));
    assert_eq!(count(&app), 0);
}

#[test]
fn cancel_and_other_pointers_do_not_tap() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    down(&mut app, 1, CENTER);
    app.handle_event(AppEvent::PointerCancel {
        pointer: 1,
        position: CENTER,
        kind: PointerKind::Touch,
    });
    assert!(!up(&mut app, 1, CENTER));
    down(&mut app, 2, CENTER);
    assert!(!up(&mut app, 5, CENTER), "a different pointer came up");
    assert!(up(&mut app, 2, CENTER));
    assert_eq!(count(&app), 1);
}

#[test]
fn losing_focus_forgets_pointers() {
    let mut app = counter_app();
    down(&mut app, 0, CENTER);
    app.handle_event(AppEvent::FocusChanged(false));
    assert!(!app.is_focused());
    assert!(!up(&mut app, 0, CENTER));
}

#[test]
fn nothing_changed_means_no_frame_and_an_unchanged_report() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    assert!(!app.needs_frame());
    let frame = app.draw_frame().unwrap();
    assert!(frame.unchanged);
    assert_eq!(app.frame_count(), 1);

    // Events that change nothing keep it that way.
    app.handle_event(AppEvent::Scroll {
        position: CENTER,
        delta: Offset::new(0.0, 10.0),
    });
    app.handle_event(AppEvent::Key(molt_shell::KeyEvent::down(
        molt_widgets::LogicalKey::character("a"),
    )));
    app.handle_event(AppEvent::Resized {
        logical_size: counter::SIZE,
        scale_factor: 1.0,
    });
    assert!(!app.needs_frame());
    assert!(app.draw_frame().unwrap().unchanged);
}

#[test]
fn a_platform_redraw_request_forces_a_changed_frame_once() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    assert!(app.handle_event(AppEvent::RedrawRequested));
    assert!(app.needs_frame());
    assert!(!app.draw_frame().unwrap().unchanged);
    assert!(app.draw_frame().unwrap().unchanged);
}

#[test]
fn resize_changes_layout_and_physical_size() {
    let root = Align::new(Alignment::BOTTOM_RIGHT)
        .child(SizedBox::new(10.0, 10.0).child(ColoredBox::new(Color::RED)));
    let mut app = AppRunner::new(root, config(100.0, 80.0)).unwrap();
    app.draw_frame().unwrap();
    let tree = app.owner().render_tree();
    let root_id = tree.root().unwrap();
    assert_eq!(tree.size(root_id), Some(Size::new(100.0, 80.0)));
    let child = tree.first_child(root_id).unwrap();
    assert_eq!(tree.offset(child), Some(Offset::new(90.0, 70.0)));

    assert!(app.handle_event(AppEvent::Resized {
        logical_size: Size::new(300.0, 200.0),
        scale_factor: 1.0,
    }));
    assert!(app.needs_frame());
    let frame = app.draw_frame().unwrap();
    assert!(!frame.unchanged);
    assert_eq!((frame.physical_width, frame.physical_height), (300, 200));
    let tree = app.owner().render_tree();
    assert_eq!(tree.size(root_id), Some(Size::new(300.0, 200.0)));
    assert_eq!(tree.offset(child), Some(Offset::new(290.0, 190.0)));
}

#[test]
fn scale_factor_two_doubles_the_physical_size_only() {
    let mut app = AppRunner::new(ColoredBox::new(Color::RED), config(120.0, 90.0)).unwrap();
    app.draw_frame().unwrap();
    app.handle_event(AppEvent::Resized {
        logical_size: Size::new(120.0, 90.0),
        scale_factor: 2.0,
    });
    let frame = app.draw_frame().unwrap();
    assert!(!frame.unchanged, "same display list, new scale");
    assert_eq!((frame.physical_width, frame.physical_height), (240, 180));
    assert_eq!(app.physical_size(), (240, 180));
    let tree = app.owner().render_tree();
    assert_eq!(tree.size(tree.root().unwrap()), Some(Size::new(120.0, 90.0)));
}

#[test]
fn set_root_swaps_the_tree() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    let before = Arc::clone(app.display_list().unwrap());
    app.set_root(ColoredBox::new(Color::GREEN)).unwrap();
    assert!(app.needs_frame());
    assert!(!app.draw_frame().unwrap().unchanged);
    let owner = app.owner();
    let root = owner.root().unwrap();
    assert!(owner.widget(root).unwrap().is::<ColoredBox>());
    assert!(
        owner
            .descendants(root)
            .iter()
            .all(|&e| !owner.widget(e).unwrap().is::<Counter>())
    );
    assert_ne!(*before, **app.display_list().unwrap());
    assert!(!tap(&mut app, CENTER), "the old detector is gone");
}

#[test]
fn set_root_with_the_same_type_keeps_state() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    tap(&mut app, CENTER);
    app.draw_frame().unwrap();
    assert_eq!(count(&app), 1);
    app.set_root(counter::app()).unwrap();
    assert_eq!(count(&app), 1);
}

#[test]
fn services_are_installed_on_the_render_tree() {
    struct Fonts(u32);
    let mut app = counter_app();
    assert!(app.insert_service(Fonts(7)).is_none());
    assert_eq!(app.owner().render_tree().service::<Fonts>().map(|f| f.0), Some(7));
    assert_eq!(app.insert_service(Fonts(8)).map(|f| f.0), Some(7));
}

#[test]
fn close_and_background() {
    let mut app = counter_app();
    app.draw_frame().unwrap();
    assert!(!app.close_requested());
    assert!(app.handle_event(AppEvent::CloseRequested));
    assert!(app.close_requested());
    app.set_background(Color::BLACK);
    assert!(app.needs_frame());
    let frame = app.draw_frame().unwrap();
    assert!(!frame.unchanged);
    assert_eq!(frame.base_color, molt_vello::to_peniko_color(Color::BLACK));
}

#[test]
fn frame_callbacks_drive_needs_frame() {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    let mut app = counter_app();
    app.draw_frame().unwrap();
    assert!(!app.needs_frame());

    // A persistent callback runs on every frame without requesting frames on its own.
    let persistent_hits = Rc::new(Cell::new(0u32));
    let ph = persistent_hits.clone();
    let pid = app.owner_mut().add_persistent_frame_callback(move |_, _| {
        ph.set(ph.get() + 1);
    });
    app.draw_frame().unwrap();
    assert_eq!(persistent_hits.get(), 1);
    assert!(
        !app.needs_frame(),
        "persistent callback alone must not keep needs_frame true"
    );

    // Schedule a transient callback that schedules a second transient callback
    // (which in turn schedules a re-entrant post-frame callback).
    let stage = Rc::new(Cell::new(0u32));
    let s1 = stage.clone();
    app.owner_mut().schedule_frame_callback(move |cx, _| {
        s1.set(1);
        let s2 = s1.clone();
        cx.schedule_frame_callback(move |cx2, _| {
            s2.set(2);
            let s3 = s2.clone();
            cx2.add_post_frame_callback(move |cx3, _| {
                s3.set(3);
                let s4 = s3.clone();
                cx3.add_post_frame_callback(move |_, _| {
                    s4.set(4);
                });
            });
        });
    });

    app.advance_time(Duration::from_millis(16));
    app.draw_frame().unwrap();
    assert_eq!(stage.get(), 1);
    assert!(
        app.needs_frame(),
        "second transient callback keeps needs_frame true while pending is Idle"
    );

    app.advance_time(Duration::from_millis(16));
    app.draw_frame().unwrap();
    assert_eq!(stage.get(), 3);
    assert!(
        app.needs_frame(),
        "re-entrant post-frame callback keeps needs_frame true"
    );

    app.advance_time(Duration::from_millis(16));
    app.draw_frame().unwrap();
    assert_eq!(stage.get(), 4);
    assert!(!app.needs_frame());

    assert!(app.owner_mut().remove_persistent_frame_callback(pid));
}
