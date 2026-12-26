//! The clipboard and text input services, input method events, and the
//! rule that keeps key text and input method commits from typing twice.

use molt_core::Rect;
use molt_text::{TextEditingDelta, TextEditingValue, TextRange, TextSelection};

use super::editable::{Field, LINUX};
use crate::testing::WidgetTester;
use crate::text_input::InsertionSource;
use crate::{
    BuildOwner, Clipboard, ClipboardError, ClipboardService, KeyEvent, LogicalKey, MemoryClipboard,
    TextInput, TextInputAction, TextInputConfiguration, TextInputEvent, TextInputState, TextInputType,
};

/// A clipboard that always fails.
struct Broken;

impl Clipboard for Broken {
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Err(ClipboardError::NotText)
    }
    fn set_text(&mut self, _: &str) -> Result<(), ClipboardError> {
        Err(ClipboardError::Unavailable("test".into()))
    }
}

#[test]
fn the_clipboard_is_in_memory_by_default_and_swappable() {
    let mut owner = BuildOwner::new();
    assert_eq!(owner.clipboard().get_text(), Ok(None));
    owner.clipboard().set_text("one").unwrap();
    assert_eq!(owner.clipboard().get_text(), Ok(Some("one".into())));
    owner.clipboard().set_backend(Broken);
    assert_eq!(owner.clipboard().get_text(), Err(ClipboardError::NotText));
    assert!(owner.clipboard().set_text("x").is_err());
    owner.insert_service(ClipboardService::new(MemoryClipboard::new()));
    assert_eq!(owner.clipboard().get_text(), Ok(None));
    assert_eq!(
        ClipboardError::Unavailable("busy".into()).to_string(),
        "clipboard unavailable: busy"
    );
}

#[test]
fn attach_and_detach_drive_the_state() {
    let mut input = TextInput::new();
    assert!(!input.state().active);
    let first = input.attach(|_, _| {});
    assert!(input.state().active);
    assert_eq!(input.state().action, Some(TextInputAction::Done));
    input.set_cursor_area(Some(Rect::from_ltwh(1.0, 2.0, 3.0, 4.0)));
    let config = TextInputConfiguration {
        input_type: TextInputType::Number,
        obscure_text: true,
        ..TextInputConfiguration::default()
    };
    let second = input.attach_with(None, config, std::rc::Rc::new(|_, _| {}));
    assert_eq!(input.state().input_type, TextInputType::Number);
    assert!(input.state().obscure_text);
    assert_eq!(
        input.state().cursor_area,
        None,
        "a new client starts without an area"
    );
    assert!(!input.detach(first), "a replaced connection cannot detach");
    assert!(input.detach(second));
    assert_eq!(input.state(), TextInputState::default());
}

#[test]
fn events_queue_without_a_client() {
    let mut owner = BuildOwner::new();
    assert!(!owner.handle_text_input_event(TextInputEvent::Commit("a".into())));
    assert!(!owner.handle_text_input_event(TextInputEvent::Disabled));
    assert_eq!(
        owner.text_input().take_events(),
        vec![TextInputEvent::Commit("a".into()), TextInputEvent::Disabled]
    );
    assert!(owner.text_input().take_events().is_empty());
    assert_eq!(owner.text_input_state(), TextInputState::default());
}

#[test]
fn the_echo_rule_drops_one_repeat_from_the_other_source() {
    use InsertionSource::{InputMethod as Ime, Key};
    let mut input = TextInput::new();
    assert!(input.accept_insertion(Key, "a"));
    assert!(!input.accept_insertion(Ime, "a"), "the commit echoes the key");
    assert!(input.accept_insertion(Ime, "a"), "a second commit is real");
    assert!(!input.accept_insertion(Key, "a"), "the key echoes the commit");
    assert!(input.accept_insertion(Key, "a"));
    assert!(input.accept_insertion(Key, "a"), "repeated keys all type");
    assert!(input.accept_insertion(Ime, "b"), "different text is no echo");
    input.break_echo();
    assert!(
        input.accept_insertion(Key, "b"),
        "something in between ends the echo"
    );
}

#[test]
fn key_text_and_commits_type_once_whatever_the_platform_sends() {
    let mut f = Field::new(LINUX, 300.0, "", |e| e);
    // Key events only (no input method).
    f.type_keys("ab");
    assert_eq!(f.text(), "ab");
    // Commits only.
    f.t.send_text_input_event(TextInputEvent::Commit("c".into()));
    f.t.send_text_input_event(TextInputEvent::Commit("c".into()));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "abcc");
    // Both, key first then commit, for every character.
    for c in ["d", "d"] {
        f.t.send_key_event(KeyEvent::down(LogicalKey::Character(c.into())));
        f.t.send_text_input_event(TextInputEvent::Commit(c.into()));
        f.t.send_key_event(KeyEvent::up(LogicalKey::Character(c.into())));
    }
    // Both, commit first.
    f.t.send_text_input_event(TextInputEvent::Commit("e".into()));
    f.t.send_key_event(KeyEvent::down(LogicalKey::Character("e".into())));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "abccdde");
}

#[test]
fn preedit_composes_with_an_underline_and_commit_replaces_it() {
    let mut f = Field::new(LINUX, 300.0, "x", |e| e);
    f.t.send_text_input_event(TextInputEvent::Enabled);
    f.t.send_text_input_event(TextInputEvent::Preedit {
        text: "ni".into(),
        cursor: Some((2, 2)),
    });
    f.t.pump().unwrap();
    assert_eq!(f.text(), "xni");
    assert_eq!(f.c.value(&f.t).composing, Some(TextRange::new(1, 3)));
    assert_eq!(f.render().config().composing, Some(TextRange::new(1, 3)));
    assert_eq!(f.selection(), (3, 3));
    // Keys belong to the input method while it composes.
    f.t.send_key_event(KeyEvent::down(LogicalKey::Character("q".into())));
    f.t.send_key_down_up(LogicalKey::Backspace);
    f.t.pump().unwrap();
    assert_eq!(f.text(), "xni");
    f.t.send_text_input_event(TextInputEvent::Preedit {
        text: "nihao".into(),
        cursor: Some((1, 1)),
    });
    f.t.pump().unwrap();
    assert_eq!(f.text(), "xnihao");
    assert_eq!(f.selection(), (2, 2), "the input method's cursor");
    f.t.send_text_input_event(TextInputEvent::Commit("你好".into()));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "x你好");
    assert_eq!(f.c.value(&f.t).composing, None);
    assert_eq!(f.render().config().composing, None);
    assert_eq!(f.selection(), (7, 7));
    // An empty preedit cancels composing.
    f.t.send_text_input_event(TextInputEvent::Preedit {
        text: "zz".into(),
        cursor: None,
    });
    f.t.send_text_input_event(TextInputEvent::Preedit {
        text: String::new(),
        cursor: None,
    });
    f.t.pump().unwrap();
    assert_eq!(f.text(), "x你好");
}

#[test]
fn delta_updates_and_enter_text_pass_the_formatters() {
    let mut f = Field::new(LINUX, 300.0, "ab", |e| e.max_length(4));
    let old = f.c.value(&f.t);
    let new = TextEditingValue::new("abcd").with_selection(TextSelection::collapsed(4));
    assert!(
        f.t.owner_mut()
            .update_editing_value(vec![TextEditingDelta::between(&old, &new)])
    );
    f.t.pump().unwrap();
    assert_eq!(f.text(), "abcd");
    assert!(f.t.enter_text(f.e, "123456"));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "abcd", "over the limit: refused");
    assert!(f.t.enter_text(f.e, "xy"));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "xy");
    assert_eq!(f.selection(), (2, 2));
}

#[test]
fn enter_text_focuses_a_field_and_the_state_reports_its_hints() {
    let mut t = WidgetTester::new();
    t.pump_widget(super::editable::app(
        LINUX,
        300.0,
        crate::EditableText::new()
            .obscure_text(true)
            .keyboard_type(TextInputType::Number)
            .text_input_action(TextInputAction::Next),
    ))
    .unwrap();
    let e = super::find_one::<crate::EditableText>(&t);
    assert!(t.enter_text(e, "42"));
    t.pump().unwrap();
    let state = t.text_input_state();
    assert!(state.active);
    assert_eq!(state.input_type, TextInputType::Number);
    assert_eq!(state.action, Some(TextInputAction::Next));
    assert!(state.obscure_text);
    assert!(!state.autocorrect);
    let controller = t
        .state::<crate::EditableTextState, _>(e, crate::EditableTextState::controller)
        .flatten()
        .unwrap();
    assert_eq!(controller.text(&t), "42");
    // The input method's Next action moves on; there is nowhere to go, so
    // focus stays in the scope.
    assert!(t.send_text_input_event(TextInputEvent::PerformAction(TextInputAction::Next)));
}
