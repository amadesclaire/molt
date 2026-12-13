//! Headless tests of input through the app core: gestures, the clock,
//! tickers, keys and focus. No GPU needed.

#[allow(dead_code)]
#[path = "../examples/counter.rs"]
mod counter;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{Alignment, Color, Offset, Size};
use molt_shell::{
    AppConfig, AppEvent, AppRunner, KeyEvent, MOUSE_POINTER, MouseCursor, PointerButtons, PointerKind,
};
use molt_widgets::gestures::constants::LONG_PRESS_TIMEOUT;
use molt_widgets::{
    Align, AnimatedOpacity, ColoredBox, DefaultKeyboardActions, Focus, GestureDetector, IntoWidget,
    KeyEventResult, LogicalKey, MouseRegion, Positioned, SizedBox, Stack, StateHandle, StatefulBuilder,
    StatefulBuilderState, Widget,
};

fn config() -> AppConfig {
    AppConfig {
        logical_size: Size::new(400.0, 300.0),
        scale_factor: 1.0,
        background: Color::WHITE,
    }
}

fn app<M>(root: impl IntoWidget<M>) -> AppRunner {
    match AppRunner::new(root, config()) {
        Ok(app) => app,
        Err(error) => panic!("{error}"),
    }
}

/// The value of the only `StatefulBuilder<T>` in the app.
fn value<T: Clone + 'static>(app: &AppRunner) -> T {
    let owner = app.owner();
    let Some(root) = owner.root() else {
        panic!("no root");
    };
    let found = std::iter::once(root)
        .chain(owner.descendants(root))
        .find(|&e| owner.widget(e).is_some_and(Widget::is::<StatefulBuilder<T>>));
    let Some(element) = found else {
        panic!("no builder");
    };
    let Some(value) = StateHandle::<StatefulBuilderState<T>>::new(element).read(owner, |s| s.value.clone())
    else {
        panic!("no state");
    };
    value
}

/// A 100 x 100 box at the top left counting taps and long presses.
fn press_counter() -> Widget {
    StatefulBuilder::new((0_u32, 0_u32), |_cx, _value, handle| {
        Align::new(Alignment::TOP_LEFT)
            .child(
                SizedBox::new(100.0, 100.0).child(
                    GestureDetector::new()
                        .on_tap(move |cx| {
                            handle.set_state(cx, |s| s.value.0 += 1);
                        })
                        .on_long_press(move |cx| {
                            handle.set_state(cx, |s| s.value.1 += 1);
                        })
                        .child(ColoredBox::new(Color::RED)),
                ),
            )
            .into_widget()
    })
    .into_widget()
}

const INSIDE: Offset = Offset::new(50.0, 50.0);

#[test]
fn mouse_buttons_and_touches_tap_the_counter() {
    let mut app = app(counter::app());
    app.draw_frame().unwrap();
    let center = Offset::new(200.0, 150.0);
    // The mouse hovers in, presses and releases the primary button.
    assert!(!app.handle_event(AppEvent::PointerMove {
        pointer: MOUSE_POINTER,
        position: center,
        kind: PointerKind::Mouse,
    }));
    assert!(!app.needs_frame(), "hovering over a detector changes nothing");
    for buttons in [PointerButtons::PRIMARY, PointerButtons::NONE] {
        app.handle_event(AppEvent::MouseButtons {
            pointer: MOUSE_POINTER,
            position: center,
            buttons,
        });
    }
    assert!(app.needs_frame(), "the tap set state");
    app.draw_frame().unwrap();
    // A secondary click is not a primary tap.
    for buttons in [PointerButtons::SECONDARY, PointerButtons::NONE] {
        app.handle_event(AppEvent::MouseButtons {
            pointer: MOUSE_POINTER,
            position: center,
            buttons,
        });
    }
    assert!(!app.needs_frame());
    // Two fingers, one after the other.
    for pointer in [5, 6] {
        app.handle_event(AppEvent::PointerDown {
            pointer,
            position: center,
            kind: PointerKind::Touch,
        });
        app.handle_event(AppEvent::PointerUp {
            pointer,
            position: center,
            kind: PointerKind::Touch,
        });
    }
    app.draw_frame().unwrap();
    let owner = app.owner();
    let root = owner.root().unwrap();
    let count = StateHandle::<counter::CounterState>::new(root).read(owner, |s| s.count);
    assert_eq!(count, Some(3));
}

#[test]
fn a_long_press_fires_when_the_clock_advances() {
    let mut app = app(press_counter());
    app.draw_frame().unwrap();
    app.handle_event(AppEvent::PointerDown {
        pointer: 1,
        position: INSIDE,
        kind: PointerKind::Touch,
    });
    let wake = app.next_wakeup().unwrap();
    assert!(
        wake <= LONG_PRESS_TIMEOUT,
        "the binding must wake up for the timers"
    );
    assert_eq!(app.advance_time(Duration::from_millis(200)), 0);
    assert!(!app.needs_frame());
    assert!(app.advance_time(LONG_PRESS_TIMEOUT) > 0);
    assert_eq!(value::<(u32, u32)>(&app), (0, 1));
    assert!(app.needs_frame());
    app.handle_event(AppEvent::PointerUp {
        pointer: 1,
        position: INSIDE,
        kind: PointerKind::Touch,
    });
    assert_eq!(value::<(u32, u32)>(&app), (0, 1), "no tap after a long press");
    assert_eq!(app.next_wakeup(), None);
    // A quick press is a tap.
    app.handle_event(AppEvent::PointerDown {
        pointer: 1,
        position: INSIDE,
        kind: PointerKind::Touch,
    });
    app.advance_time(Duration::from_millis(50));
    app.handle_event(AppEvent::PointerUp {
        pointer: 1,
        position: INSIDE,
        kind: PointerKind::Touch,
    });
    assert_eq!(value::<(u32, u32)>(&app), (1, 1));
}

#[test]
fn a_running_animation_asks_for_frames_until_it_settles() {
    let root = StatefulBuilder::new(false, |_cx, faded, handle| {
        GestureDetector::new()
            .on_tap(move |cx| {
                handle.set_state(cx, |s| s.value = !s.value);
            })
            .child(
                AnimatedOpacity::new(if *faded { 0.2 } else { 1.0 }, Duration::from_millis(200))
                    .child(ColoredBox::new(Color::BLUE)),
            )
            .into_widget()
    });
    let mut app = app(root);
    app.draw_frame().unwrap();
    assert!(!app.needs_frame());
    app.handle_event(AppEvent::PointerDown {
        pointer: 1,
        position: INSIDE,
        kind: PointerKind::Touch,
    });
    app.handle_event(AppEvent::PointerUp {
        pointer: 1,
        position: INSIDE,
        kind: PointerKind::Touch,
    });
    let mut frames = 0;
    let mut changed = 0;
    while app.needs_frame() {
        let frame = app.draw_frame().unwrap();
        if !frame.unchanged {
            changed += 1;
        }
        frames += 1;
        assert!(frames < 100, "the animation never settled");
        app.advance_time(Duration::from_millis(16));
    }
    assert!((12..=16).contains(&frames), "{frames} frames for 200 ms at 16 ms");
    assert!(changed >= 10, "only {changed} frames showed a new opacity");
    assert!(!app.owner().has_active_tickers());
}

#[test]
fn keys_reach_the_focused_widget_and_tab_moves_focus() {
    let seen = Rc::new(Cell::new(0_u32));
    let make = |label: &'static str, left: f64, seen: &Rc<Cell<u32>>| {
        let seen = Rc::clone(seen);
        Positioned::new(
            Focus::new(SizedBox::new(40.0, 40.0))
                .debug_label(label)
                .on_key_event(move |_, _, event| {
                    if event.logical == LogicalKey::character("k")
                        && event.kind == molt_widgets::KeyEventKind::Down
                    {
                        seen.set(seen.get() + 1);
                        return KeyEventResult::Handled;
                    }
                    KeyEventResult::Ignored
                }),
        )
        .left(left)
        .top(0.0)
        .into_widget()
    };
    let mut app = app(DefaultKeyboardActions::new(Stack::new([
        make("first", 0.0, &seen),
        make("second", 100.0, &seen),
    ])));
    app.draw_frame().unwrap();
    let primary = |app: &AppRunner| {
        app.owner()
            .primary_focus()
            .and_then(|h| h.debug_label(app.owner()))
    };
    assert_eq!(primary(&app).as_deref(), Some("App Scope"));
    assert!(!app.handle_event(AppEvent::Key(KeyEvent::down(LogicalKey::character("k")))));
    app.handle_event(AppEvent::Key(KeyEvent::up(LogicalKey::character("k"))));
    assert!(app.handle_event(AppEvent::Key(KeyEvent::down(LogicalKey::Tab))));
    app.handle_event(AppEvent::Key(KeyEvent::up(LogicalKey::Tab)));
    assert_eq!(primary(&app).as_deref(), Some("first"));
    assert!(app.handle_event(AppEvent::Key(KeyEvent::down(LogicalKey::character("k")))));
    assert_eq!(seen.get(), 1);
    app.handle_event(AppEvent::Key(KeyEvent::up(LogicalKey::character("k"))));

    // Losing window focus parks focus on the root scope; regaining it
    // restores it.
    app.handle_event(AppEvent::FocusChanged(false));
    assert_eq!(primary(&app).as_deref(), Some("Root Focus Scope"));
    app.handle_event(AppEvent::FocusChanged(true));
    assert_eq!(primary(&app).as_deref(), Some("first"));
}

#[test]
fn the_cursor_follows_the_region_under_the_mouse() {
    let entered = Rc::new(Cell::new(0_u32));
    let e = Rc::clone(&entered);
    let mut app = app(Align::new(Alignment::TOP_LEFT).child(
        MouseRegion::new()
            .cursor(MouseCursor::Click)
            .on_enter(move |_, _| e.set(e.get() + 1))
            .child(SizedBox::new(100.0, 100.0)),
    ));
    app.draw_frame().unwrap();
    assert_eq!(app.mouse_cursor(), MouseCursor::Basic);
    app.handle_event(AppEvent::PointerMove {
        pointer: MOUSE_POINTER,
        position: INSIDE,
        kind: PointerKind::Mouse,
    });
    assert_eq!(app.mouse_cursor(), MouseCursor::Click);
    assert_eq!(entered.get(), 1);
    app.handle_event(AppEvent::PointerLeft {
        pointer: MOUSE_POINTER,
    });
    assert_eq!(app.mouse_cursor(), MouseCursor::Basic);
}

#[allow(dead_code)]
#[path = "../examples/gestures_demo.rs"]
mod gestures_demo;

/// The demo's box offset and hover state.
fn demo_state(app: &AppRunner) -> (Offset, bool) {
    let owner = app.owner();
    let Some(root) = owner.root() else {
        panic!("no root");
    };
    let Some(state) =
        StateHandle::<gestures_demo::GesturesDemoState>::new(root).read(owner, |s| (s.offset, s.hovered))
    else {
        panic!("no demo state");
    };
    state
}

#[test]
fn gestures_demo_drags_resets_hovers_and_moves_with_keys() {
    let mut app = match AppRunner::new(
        gestures_demo::app(),
        gestures_demo::window_config().app_config(1.0),
    ) {
        Ok(app) => app,
        Err(error) => panic!("{error}"),
    };
    app.draw_frame().unwrap();
    let center =
        gestures_demo::home() + Offset::new(gestures_demo::BOX_SIDE / 2.0, gestures_demo::BOX_SIDE / 2.0);
    // Hover.
    app.handle_event(AppEvent::PointerMove {
        pointer: MOUSE_POINTER,
        position: center,
        kind: PointerKind::Mouse,
    });
    assert_eq!(demo_state(&app), (Offset::ZERO, true));
    assert_eq!(app.mouse_cursor(), MouseCursor::Grab);
    // Drag 60 px right in steps; the pan is the only drag recognizer, but
    // it competes with the double tap, so the slop is crossed first.
    app.handle_event(AppEvent::MouseButtons {
        pointer: MOUSE_POINTER,
        position: center,
        buttons: PointerButtons::PRIMARY,
    });
    for step in 1..=6 {
        app.advance_time(Duration::from_millis(16));
        app.handle_event(AppEvent::PointerMove {
            pointer: MOUSE_POINTER,
            position: center + Offset::new(10.0 * f64::from(step), 0.0),
            kind: PointerKind::Mouse,
        });
    }
    app.handle_event(AppEvent::MouseButtons {
        pointer: MOUSE_POINTER,
        position: center + Offset::new(60.0, 0.0),
        buttons: PointerButtons::NONE,
    });
    let (offset, _) = demo_state(&app);
    assert!(
        offset.dx > 30.0 && offset.dx <= 60.0 && offset.dy == 0.0,
        "{offset:?}"
    );
    app.draw_frame().unwrap();
    // Arrow keys move it.
    app.handle_event(AppEvent::Key(KeyEvent::down(LogicalKey::ArrowDown)));
    app.handle_event(AppEvent::Key(KeyEvent::up(LogicalKey::ArrowDown)));
    assert_eq!(demo_state(&app).0.dy, gestures_demo::KEY_STEP);
    app.draw_frame().unwrap();
    // A double tap sends it home.
    let moved = gestures_demo::home() + demo_state(&app).0 + Offset::new(20.0, 20.0);
    app.advance_time(Duration::from_secs(1));
    for _ in 0..2 {
        for buttons in [PointerButtons::PRIMARY, PointerButtons::NONE] {
            app.handle_event(AppEvent::MouseButtons {
                pointer: MOUSE_POINTER,
                position: moved,
                buttons,
            });
        }
        app.advance_time(Duration::from_millis(50));
    }
    assert_eq!(demo_state(&app).0, Offset::ZERO);
}
