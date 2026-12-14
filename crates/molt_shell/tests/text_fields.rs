//! The `text_field_demo` example, headless: its first frame as a golden,
//! and editing through the app runner the way the window drives it (mouse
//! clicks, key events with text, input method events, Tab, the clipboard
//! shortcuts and undo).

#[allow(dead_code)]
#[path = "../examples/text_field_demo.rs"]
mod text_field_demo;

use std::time::Duration;

use molt_core::{Offset, Rect};
use molt_shell::{
    AppEvent, AppRunner, HeadlessApp, PointerKind, TextInputEvent, TextInputType, ViewConfig, clipboard,
};
use molt_text::TextSelection;
use molt_widgets::{KeyEvent, LogicalKey, Modifiers, StateHandle, TargetPlatform};

use text_field_demo::{Fields, MIRROR_PREFIX, READ_ONLY_TEXT, TextFieldDemoState};

fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error:?}"),
    }
}

fn some<T>(value: Option<T>) -> T {
    match value {
        Some(value) => value,
        None => panic!("expected a value"),
    }
}

/// The demo in a view on Linux (control shortcuts), as the window runs it.
fn demo() -> AppRunner {
    let view = ViewConfig::new().with_target_platform(TargetPlatform::Linux);
    let mut app = ok(AppRunner::new_in_view(
        text_field_demo::app(),
        text_field_demo::window_config().app_config(1.0),
        view,
    ));
    ok(app.draw_frame());
    app
}

fn state<T>(app: &AppRunner, read: impl FnOnce(&TextFieldDemoState) -> T) -> T {
    let root = some(app.app_root());
    some(StateHandle::<TextFieldDemoState>::new(root).read(app.owner(), read))
}

fn fields(app: &AppRunner) -> Fields {
    some(state(app, |s| s.fields))
}

/// Clicks the primary mouse button at `at`, then lets the double click
/// timeout pass.
fn click(app: &mut AppRunner, at: Offset) {
    app.advance_time(Duration::from_millis(16));
    app.handle_event(AppEvent::PointerMove {
        pointer: molt_shell::MOUSE_POINTER,
        position: at,
        kind: PointerKind::Mouse,
    });
    app.handle_event(AppEvent::PointerDown {
        pointer: molt_shell::MOUSE_POINTER,
        position: at,
        kind: PointerKind::Mouse,
    });
    app.handle_event(AppEvent::PointerUp {
        pointer: molt_shell::MOUSE_POINTER,
        position: at,
        kind: PointerKind::Mouse,
    });
    app.advance_time(Duration::from_millis(500));
    ok(app.draw_frame());
}

/// Sends a down (with `text`) and an up for `key` with `modifiers` held,
/// as the window does with winit's events.
fn press(app: &mut AppRunner, key: LogicalKey, text: Option<&str>, modifiers: Modifiers) {
    app.advance_time(Duration::from_millis(16));
    app.handle_event(AppEvent::Key(
        KeyEvent::down(key.clone())
            .with_text(text.map(str::to_owned))
            .with_modifiers(modifiers),
    ));
    app.handle_event(AppEvent::Key(KeyEvent::up(key).with_modifiers(modifiers)));
}

/// Types `text` as key presses with their text.
fn type_text(app: &mut AppRunner, text: &str) {
    for c in text.chars() {
        let s = c.to_string();
        press(app, LogicalKey::character(s.as_str()), Some(&s), Modifiers::NONE);
    }
    ok(app.draw_frame());
}

/// Control + `letter`, with the control key going down and up around it.
fn control(app: &mut AppRunner, letter: &str) {
    app.handle_event(AppEvent::Key(
        KeyEvent::down(LogicalKey::ControlLeft).with_modifiers(Modifiers::CONTROL),
    ));
    // winit reports the control character as the text of a control chord.
    let control_char = letter
        .bytes()
        .next()
        .map(|b| char::from(b.to_ascii_lowercase() - b'a' + 1).to_string());
    press(
        app,
        LogicalKey::character(letter),
        control_char.as_deref(),
        Modifiers::CONTROL,
    );
    app.handle_event(AppEvent::Key(KeyEvent::up(LogicalKey::ControlLeft)));
    ok(app.draw_frame());
}

#[test]
fn text_field_demo_first_frame_golden() {
    let mut app = ok(HeadlessApp::new_in_view(
        text_field_demo::app(),
        text_field_demo::window_config().app_config(1.0),
        ViewConfig::default(),
    ));
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (480, 400));
    molt_harness::assert_golden!("text_field_demo_first_frame", rgba, width, height);
}

#[test]
fn editing_the_demo_through_the_runner() {
    let mut app = demo();
    let f = fields(&app);
    assert!(!app.text_input_state().active, "nothing is focused yet");
    assert_eq!(f.read_only.text(app.owner()), READ_ONLY_TEXT);

    // A click focuses the single line field and turns the input method on,
    // with its caret as the candidate window's place.
    let single: Rect = some(f.focus[0].rect(app.owner()));
    click(&mut app, single.center());
    assert!(f.focus[0].has_focus(app.owner()));
    let input = app.text_input_state();
    assert!(input.active);
    assert_eq!(input.input_type, TextInputType::Text);
    assert!(!input.obscure_text);
    let caret = some(input.cursor_area);
    assert!(single.contains(caret.center()), "caret {caret:?} in {single:?}");

    // Key presses type their text; the mirror label follows.
    type_text(&mut app, "Hello");
    assert_eq!(f.single.text(app.owner()), "Hello");
    assert_eq!(state(&app, |s| s.mirror.clone()), "Hello");

    // The shell sends both a key's text and an input method commit of the
    // same text; the widgets insert it once.
    press(&mut app, LogicalKey::Space, Some(" "), Modifiers::NONE);
    app.handle_event(AppEvent::Ime(TextInputEvent::Commit(" ".into())));
    ok(app.draw_frame());
    assert_eq!(f.single.text(app.owner()), "Hello ");

    // Input method composing, then the commit replaces the composing text.
    assert!(app.handle_event(AppEvent::Ime(TextInputEvent::Enabled)));
    assert!(app.handle_event(AppEvent::Ime(TextInputEvent::Preedit {
        text: "ni".into(),
        cursor: Some((2, 2)),
    })));
    ok(app.draw_frame());
    let composing = f.single.value(app.owner());
    assert_eq!(composing.text, "Hello ni");
    assert!(
        composing.composing.is_some_and(|r| !r.is_collapsed()),
        "{composing:?}"
    );
    // A key press while composing goes to the input method only.
    press(&mut app, LogicalKey::character("x"), Some("x"), Modifiers::NONE);
    assert!(app.handle_event(AppEvent::Ime(TextInputEvent::Preedit {
        text: String::new(),
        cursor: None,
    })));
    assert!(app.handle_event(AppEvent::Ime(TextInputEvent::Commit("你好".into()))));
    ok(app.draw_frame());
    assert_eq!(f.single.text(app.owner()), "Hello 你好");
    assert_eq!(state(&app, |s| s.mirror.clone()), "Hello 你好");
    let mirror_label = format!("{MIRROR_PREFIX}Hello 你好");
    assert!(!mirror_label.is_empty());

    // Select all and copy to the clipboard.
    control(&mut app, "a");
    let all = "Hello 你好".len();
    assert_eq!(f.single.selection(app.owner()), TextSelection::new(0, all));
    control(&mut app, "c");
    assert_eq!(
        some(clipboard(app.owner_mut())).get_text(),
        Ok(Some("Hello 你好".to_owned()))
    );

    // Tab moves focus (and the input method connection) to the multiline
    // field; paste there, then undo the paste.
    press(&mut app, LogicalKey::Tab, Some("\t"), Modifiers::NONE);
    ok(app.draw_frame());
    assert!(f.focus[1].has_focus(app.owner()));
    assert_eq!(app.text_input_state().input_type, TextInputType::Multiline);
    assert_eq!(f.single.text(app.owner()), "Hello 你好", "Tab typed nothing");
    control(&mut app, "v");
    assert_eq!(f.multiline.text(app.owner()), "Hello 你好");
    control(&mut app, "z");
    assert_eq!(f.multiline.text(app.owner()), "");
    // Undo is per field: the first field keeps its text.
    assert_eq!(f.single.text(app.owner()), "Hello 你好");

    // Enter types a newline in the multiline field.
    type_text(&mut app, "a");
    press(&mut app, LogicalKey::Enter, Some("\r"), Modifiers::NONE);
    type_text(&mut app, "b");
    assert_eq!(f.multiline.text(app.owner()), "a\nb");

    // The password field: obscured, the input method is told so.
    press(&mut app, LogicalKey::Tab, Some("\t"), Modifiers::NONE);
    ok(app.draw_frame());
    assert!(f.focus[2].has_focus(app.owner()));
    assert!(app.text_input_state().obscure_text);
    type_text(&mut app, "pw");
    assert_eq!(f.obscured.text(app.owner()), "pw");

    // The read only field refuses typing; Shift+Tab goes back.
    press(&mut app, LogicalKey::Tab, Some("\t"), Modifiers::NONE);
    ok(app.draw_frame());
    assert!(f.focus[3].has_focus(app.owner()));
    type_text(&mut app, "zz");
    assert_eq!(f.read_only.text(app.owner()), READ_ONLY_TEXT);
    app.handle_event(AppEvent::Key(
        KeyEvent::down(LogicalKey::ShiftLeft).with_modifiers(Modifiers::SHIFT),
    ));
    press(&mut app, LogicalKey::Tab, Some("\t"), Modifiers::SHIFT);
    app.handle_event(AppEvent::Key(KeyEvent::up(LogicalKey::ShiftLeft)));
    ok(app.draw_frame());
    assert!(f.focus[2].has_focus(app.owner()));
}

#[test]
fn a_focused_field_blinks_with_a_ticker() {
    let mut app = demo();
    let f = fields(&app);
    let single = some(f.focus[0].rect(app.owner()));
    click(&mut app, single.center());
    assert!(app.has_active_tickers(), "the caret blinks");
    assert!(!app.has_pending_changes(), "but nothing else is pending");
    assert!(app.needs_frame());
    // Between blinks a frame changes nothing on screen.
    app.advance_time(Duration::from_millis(16));
    let frame = ok(app.draw_frame());
    assert!(frame.unchanged);
}
