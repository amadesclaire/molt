//! Platform services through the app runner, headless: clipboard, text
//! input, the window handle, lifecycle and frame stats.

use std::time::Duration;

use molt_core::{Color, Offset, Rect, Size};
use molt_shell::{
    AppConfig, AppEvent, AppLifecycleState, AppRunner, PointerKind, TextInputEvent, TextInputState,
    WindowRequest, clipboard, text_input, window_handle,
};
use molt_widgets::{
    BuildCx, ColoredBox, GestureDetector, IntoWidget, State, StateHandle, StatefulWidget, Widget,
};

/// A pretend text field: tapping it attaches a text input client, which
/// keeps the committed text and the composing text in the state. A long
/// press copies the text to the clipboard, a double tap pastes, and
/// tapping with the text "close" asks the window to close.
struct Field;

#[derive(Debug, Default)]
struct FieldState {
    text: String,
    composing: String,
    events: usize,
}

impl StatefulWidget for Field {
    type State = FieldState;

    fn create_state(&self) -> FieldState {
        FieldState::default()
    }
}

impl State<Field> for FieldState {
    fn build(&mut self, _widget: &Field, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        GestureDetector::new()
            .on_tap(move |ecx| {
                let text = handle.read(ecx, |s| s.text.clone()).unwrap_or_default();
                if text == "close" {
                    some(window_handle(ecx.owner_mut())).request_close();
                    return;
                }
                let input = some(text_input(ecx.owner_mut()));
                input.attach(move |cx, event| {
                    handle.set_state(cx, |s| {
                        s.events += 1;
                        match event {
                            TextInputEvent::Preedit { text, .. } => s.composing = text,
                            TextInputEvent::Commit(text) => {
                                s.composing.clear();
                                s.text.push_str(&text);
                            }
                            // Enabled, Disabled, and variants added later.
                            _ => {}
                        }
                    });
                });
                input.set_cursor_area(Some(Rect::from_ltwh(10.0, 20.0, 2.0, 16.0)));
                some(window_handle(ecx.owner_mut())).set_title(format!("editing {text}"));
            })
            .on_long_press(move |ecx| {
                let text = handle.read(ecx, |s| s.text.clone()).unwrap_or_default();
                ok(some(clipboard(ecx.owner_mut())).set_text(&text));
            })
            .child(ColoredBox::new(Color::BLUE))
            .into_widget()
    }
}

fn runner() -> AppRunner {
    let config = AppConfig {
        logical_size: Size::new(200.0, 100.0),
        scale_factor: 1.0,
        background: Color::WHITE,
    };
    ok(AppRunner::new(Field, config))
}

fn field_state<T>(app: &AppRunner, read: impl FnOnce(&FieldState) -> T) -> T {
    let owner = app.owner();
    let root = owner.root().unwrap_or_else(|| panic!("no root"));
    match StateHandle::<FieldState>::new(root).read(owner, read) {
        Some(value) => value,
        None => panic!("no field state"),
    }
}

fn tap(app: &mut AppRunner) {
    let position = Offset::new(50.0, 50.0);
    app.handle_event(AppEvent::PointerDown {
        pointer: 1,
        position,
        kind: PointerKind::Touch,
    });
    app.handle_event(AppEvent::PointerUp {
        pointer: 1,
        position,
        kind: PointerKind::Touch,
    });
    // Let a double tap time out, so the tap is delivered.
    app.advance_time(Duration::from_millis(400));
}

#[test]
fn ime_events_reach_the_attached_client() {
    let mut app = runner();
    app.draw_frame().unwrap();
    assert_eq!(app.text_input_state(), TextInputState::default());

    // Without a client, events wait in the queue.
    assert!(!app.handle_event(AppEvent::Ime(TextInputEvent::Enabled)));
    assert_eq!(
        text_input(app.owner_mut()).unwrap().take_events(),
        vec![TextInputEvent::Enabled]
    );

    tap(&mut app);
    let state = app.text_input_state();
    assert!(state.active);
    assert_eq!(state.cursor_area, Some(Rect::from_ltwh(10.0, 20.0, 2.0, 16.0)));

    assert!(app.handle_event(AppEvent::Ime(TextInputEvent::Preedit {
        text: "ni".into(),
        cursor: Some((2, 2)),
    })));
    assert!(app.needs_frame(), "the client set state");
    app.draw_frame().unwrap();
    assert_eq!(field_state(&app, |s| s.composing.clone()), "ni");
    app.handle_event(AppEvent::Ime(TextInputEvent::Commit("你".into())));
    app.handle_event(AppEvent::Ime(TextInputEvent::Commit("好".into())));
    app.draw_frame().unwrap();
    assert_eq!(
        field_state(&app, |s| (s.text.clone(), s.composing.clone(), s.events)),
        ("你好".to_owned(), String::new(), 3)
    );
    assert!(text_input(app.owner_mut()).unwrap().take_events().is_empty());
}

#[test]
fn clipboard_service_from_a_callback() {
    let mut app = runner();
    app.draw_frame().unwrap();
    tap(&mut app);
    app.handle_event(AppEvent::Ime(TextInputEvent::Commit("copy me".into())));
    app.draw_frame().unwrap();

    let position = Offset::new(50.0, 50.0);
    app.handle_event(AppEvent::PointerDown {
        pointer: 2,
        position,
        kind: PointerKind::Touch,
    });
    app.advance_time(Duration::from_secs(1));
    app.handle_event(AppEvent::PointerUp {
        pointer: 2,
        position,
        kind: PointerKind::Touch,
    });
    assert_eq!(
        clipboard(app.owner_mut()).unwrap().get_text(),
        Ok(Some("copy me".to_owned()))
    );
}

#[test]
fn window_requests_and_close() {
    let mut app = runner();
    app.draw_frame().unwrap();
    tap(&mut app);
    assert_eq!(
        app.take_window_requests(),
        vec![WindowRequest::SetTitle("editing ".into())]
    );
    assert_eq!(app.window_handle().unwrap().title(), "editing ");
    assert!(!app.close_requested());

    app.handle_event(AppEvent::Ime(TextInputEvent::Commit("close".into())));
    app.draw_frame().unwrap();
    tap(&mut app);
    assert_eq!(app.take_window_requests(), vec![WindowRequest::Close]);
    assert!(app.close_requested());

    app.window_handle_mut().unwrap().toggle_fullscreen();
    assert_eq!(
        app.take_window_requests(),
        vec![WindowRequest::SetFullscreen(true)]
    );
}

#[test]
fn metrics_focus_and_lifecycle_reach_the_handle() {
    let mut app = runner();
    app.draw_frame().unwrap();
    app.handle_event(AppEvent::Resized {
        logical_size: Size::new(300.0, 150.0),
        scale_factor: 2.0,
    });
    let handle = app.window_handle().unwrap();
    assert_eq!(handle.scale_factor(), 2.0);
    assert_eq!(handle.logical_size(), Size::new(300.0, 150.0));
    assert_eq!(handle.lifecycle(), AppLifecycleState::Resumed);

    app.handle_event(AppEvent::FocusChanged(false));
    assert_eq!(
        app.window_handle().unwrap().lifecycle(),
        AppLifecycleState::Inactive
    );
    assert!(!app.window_handle().unwrap().is_focused());
    assert!(app.handle_event(AppEvent::Lifecycle(AppLifecycleState::Hidden)));
    assert_eq!(
        app.window_handle().unwrap().lifecycle(),
        AppLifecycleState::Hidden
    );
    assert!(!app.handle_event(AppEvent::Lifecycle(AppLifecycleState::Hidden)));
    // Shown again without focus: inactive.
    app.handle_event(AppEvent::Lifecycle(AppLifecycleState::Resumed));
    assert_eq!(
        app.window_handle().unwrap().lifecycle(),
        AppLifecycleState::Inactive
    );
    app.handle_event(AppEvent::FocusChanged(true));
    assert_eq!(
        app.window_handle().unwrap().lifecycle(),
        AppLifecycleState::Resumed
    );
    app.handle_event(AppEvent::Lifecycle(AppLifecycleState::Paused));
    assert_eq!(
        app.window_handle().unwrap().lifecycle(),
        AppLifecycleState::Paused
    );
}

#[test]
fn frame_stats_are_recorded() {
    let mut app = runner();
    assert_eq!(app.frame_stats().frame, 0);
    app.draw_frame().unwrap();
    let stats = app.frame_stats();
    assert_eq!(stats.frame, 1);
    assert_eq!(stats.render, Duration::ZERO);
    app.record_render_time(Duration::from_millis(3));
    assert_eq!(app.frame_stats().render, Duration::from_millis(3));
    assert!(app.frame_stats().total() >= Duration::from_millis(3));
    // An unchanged frame keeps the frame number.
    app.draw_frame().unwrap();
    assert_eq!(app.frame_stats().frame, 1);
}

/// `Ok` value or a panic, for helpers outside `#[test]` functions where
/// clippy denies `unwrap`.
fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error:?}"),
    }
}

/// `Some` value or a panic.
fn some<T>(value: Option<T>) -> T {
    match value {
        Some(value) => value,
        None => panic!("expected a value"),
    }
}
