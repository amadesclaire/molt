//! `EditableText`: typing, the caret blink, editing shortcuts on Linux and
//! macOS, the clipboard, undo, formatters, obscured and read only fields,
//! the controller, callbacks, pointer selection, caret reveal and
//! semantics. Sizes come from the bundled test font (Noto Sans, 14 px).

use std::time::Duration;

use molt_core::{Alignment, EdgeInsets, Offset, Rect};
use molt_render::RenderId;
use molt_semantics::SemanticsFlag;
use molt_text::{
    CARET_GAP, FilteringTextInputFormatter, FontCollection, Paragraph, ParagraphStyle, RenderEditable,
    TextEditingValue, TextSelection, TextSpan, TextStyle,
};

use super::{Log, count, find_one, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    Align, Column, DefaultKeyboardActions, DefaultTargetPlatform, EditableText, EditableTextState, ElementId,
    IntoWidget, KeyEvent, LogicalKey, Padding, PointerButtons, PointerDeviceKind, SizedBox, TargetPlatform,
    TextEditingController, UnfocusDisposition, Widget,
};

pub(super) const LINUX: TargetPlatform = TargetPlatform::Linux;
pub(super) const MAC: TargetPlatform = TargetPlatform::MacOS;

pub(super) fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// The width of `text` on one line in the default style.
pub(super) fn width_of(text: &str) -> f64 {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(&TextSpan::text(text), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut fonts, f64::INFINITY);
    p.width()
}

/// `field` at the top left of the window, `width` wide, under the default
/// keyboard actions (Tab traversal) and `platform`.
pub(super) fn app<M>(platform: TargetPlatform, width: f64, field: impl IntoWidget<M>) -> Widget {
    DefaultTargetPlatform::new(
        platform,
        DefaultKeyboardActions::new(
            Align::new(Alignment::TOP_LEFT).child(SizedBox::from_options(Some(width), None).child(field)),
        ),
    )
    .into_widget()
}

pub(super) struct Field {
    pub(super) t: WidgetTester,
    pub(super) c: TextEditingController,
    pub(super) e: ElementId,
}

impl Field {
    /// A focused field showing `text`, caret at the end.
    pub(super) fn new(
        platform: TargetPlatform,
        width: f64,
        text: &str,
        f: impl FnOnce(EditableText) -> EditableText,
    ) -> Self {
        let mut t = WidgetTester::new();
        let c = TextEditingController::new(&mut t, text);
        t.pump_widget(app(platform, width, f(EditableText::new().controller(c))))
            .unwrap();
        let e = find_one::<EditableText>(&t);
        assert!(t.show_keyboard(e));
        t.pump().unwrap();
        Self { t, c, e }
    }

    pub(super) fn render_id(&self) -> RenderId {
        let owner = self.t.owner();
        owner
            .with_state::<EditableTextState, _>(self.e, |s| s.render_id(owner))
            .flatten()
            .unwrap()
    }

    pub(super) fn render(&self) -> &RenderEditable {
        self.t
            .owner()
            .render_tree()
            .object::<RenderEditable>(self.render_id())
            .unwrap()
    }

    pub(super) fn text(&self) -> String {
        self.c.text(&self.t)
    }

    pub(super) fn selection(&self) -> (usize, usize) {
        let s = self.c.selection(&self.t);
        (s.base, s.extent)
    }

    pub(super) fn set_selection(&mut self, base: usize, extent: usize) {
        self.c
            .set_selection(&mut self.t, TextSelection::new(base, extent));
        self.t.pump().unwrap();
    }

    /// Types `text` one character at a time as key presses.
    pub(super) fn type_keys(&mut self, text: &str) {
        for c in text.chars() {
            let key = LogicalKey::Character(c.to_string());
            self.t.send_key_event(KeyEvent::down(key.clone()));
            self.t.send_key_event(KeyEvent::up(key));
        }
        self.t.pump().unwrap();
    }

    /// Presses `key` while holding `modifiers`, then pumps.
    pub(super) fn chord(&mut self, modifiers: &[LogicalKey], key: LogicalKey) -> bool {
        for m in modifiers {
            self.t.send_key_event(KeyEvent::down(m.clone()));
        }
        let handled = self.t.send_key_down_up(key);
        for m in modifiers.iter().rev() {
            self.t.send_key_event(KeyEvent::up(m.clone()));
        }
        self.t.pump().unwrap();
        handled
    }

    pub(super) fn key(&mut self, key: LogicalKey) -> bool {
        self.chord(&[], key)
    }

    /// The global point inside the field on the caret line for `offset`,
    /// `dx` right of its caret.
    pub(super) fn point_at(&self, offset: usize, dx: f64) -> Offset {
        let rect = self.render().caret_rect_for(molt_text::TextPosition::new(offset));
        let origin = self.t.global_rect(self.e).unwrap().top_left();
        origin + Offset::new(rect.left + dx, rect.center().dy)
    }

    pub(super) fn click(&mut self, at: Offset) {
        let mut g = self
            .t
            .start_gesture_with(at, PointerDeviceKind::Mouse, PointerButtons::PRIMARY);
        g.up(&mut self.t);
    }
}

fn ch(c: &str) -> LogicalKey {
    LogicalKey::character(c)
}

use LogicalKey::{
    AltLeft, ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, ControlLeft, Delete, End, Enter, Home,
    MetaLeft, ShiftLeft,
};

// ---------------------------------------------------------------------------
// Typing and the caret.

#[test]
fn key_presses_type_their_text_once() {
    let mut f = Field::new(LINUX, 300.0, "", |e| e);
    f.type_keys("Hi there");
    assert_eq!(f.text(), "Hi there");
    assert_eq!(f.selection(), (8, 8));
    assert_eq!(f.render().display_text(), "Hi there");
    // Control chords and control characters do not type.
    f.chord(&[ControlLeft], ch("q"));
    f.t.send_key_event(KeyEvent::down(LogicalKey::Tab).with_text(Some("\t".into())));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "Hi there");
    let width = f.t.size(f.e).unwrap().width;
    assert_eq!(width, 300.0, "a field takes the full width");
}

#[test]
fn the_caret_blinks_by_repainting_only_and_stops_when_unfocused() {
    let mut f = Field::new(LINUX, 300.0, "abc", |e| e);
    let id = f.render_id();
    assert!(f.render().show_cursor());
    assert!(f.t.owner().has_active_tickers());
    // 500 ms in, the caret turns off: paint only, no layout.
    let at = f.t.now() + Duration::from_millis(500);
    f.t.owner_mut().begin_frame(at);
    assert!(!f.render().show_cursor());
    assert!(f.t.owner().render_tree().needs_paint(id));
    assert!(!f.t.owner().render_tree().needs_layout(id));
    f.t.pump_duration(Duration::from_millis(500)).unwrap();
    assert!(!f.render().show_cursor());
    f.t.pump_duration(Duration::from_millis(500)).unwrap();
    assert!(f.render().show_cursor(), "on again after 1 s");
    f.t.pump_duration(Duration::from_millis(500)).unwrap();
    assert!(!f.render().show_cursor());
    // Typing shows the caret and restarts the blink.
    f.type_keys("d");
    assert!(f.render().show_cursor());
    f.t.pump_duration(Duration::from_millis(400)).unwrap();
    assert!(f.render().show_cursor(), "the blink started over at the edit");
    f.t.pump_duration(Duration::from_millis(100)).unwrap();
    assert!(!f.render().show_cursor());
    // Unfocused: no caret, no ticker.
    let focus =
        f.t.state::<EditableTextState, _>(f.e, EditableTextState::focus_node)
            .flatten()
            .unwrap();
    focus.unfocus(&mut f.t, UnfocusDisposition::Scope);
    f.t.pump().unwrap();
    assert!(!f.render().show_cursor());
    assert!(!f.t.owner().has_active_tickers());
    assert_eq!(f.render().selection(), None);
}

#[test]
fn deterministic_cursor_lets_frames_settle() {
    let mut t = WidgetTester::new();
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(app(LINUX, 200.0, EditableText::new().autofocus(true)))
        .unwrap();
    t.pump().unwrap();
    assert!(t.pump_and_settle().is_ok());
    let e = find_one::<EditableText>(&t);
    assert!(
        t.state::<EditableTextState, _>(e, |s| s.connection().is_some())
            .unwrap()
    );
}

// ---------------------------------------------------------------------------
// Shortcuts.

#[test]
fn linux_movement_and_selection_shortcuts() {
    let mut f = Field::new(LINUX, 400.0, "hello world\nsecond line", |e| e.multiline(None));
    f.set_selection(11, 11);
    f.key(ArrowLeft);
    assert_eq!(f.selection(), (10, 10));
    f.chord(&[ControlLeft], ArrowLeft);
    assert_eq!(f.selection(), (6, 6));
    f.chord(&[ControlLeft], ArrowRight);
    assert_eq!(f.selection(), (11, 11));
    f.key(Home);
    assert_eq!(f.selection(), (0, 0));
    f.key(End);
    assert_eq!(f.selection(), (11, 11));
    f.key(ArrowDown);
    assert_eq!(
        f.selection().1,
        23,
        "the column is kept on the shorter line below"
    );
    f.chord(&[ControlLeft], Home);
    assert_eq!(f.selection(), (0, 0));
    f.chord(&[ControlLeft], End);
    assert_eq!(f.selection(), (23, 23));
    f.chord(&[AltLeft], ArrowUp);
    assert_eq!(f.selection(), (0, 0), "alt+up goes to the document start");
    // Extending.
    f.set_selection(11, 11);
    f.chord(&[ShiftLeft], ArrowLeft);
    assert_eq!(f.selection(), (11, 10));
    f.chord(&[ControlLeft, ShiftLeft], ArrowLeft);
    assert_eq!(f.selection(), (11, 6));
    f.chord(&[ShiftLeft], Home);
    assert_eq!(f.selection(), (11, 0));
    // A plain arrow collapses a selection to its edge.
    f.key(ArrowRight);
    assert_eq!(f.selection(), (11, 11));
    f.chord(&[ControlLeft, ShiftLeft], ArrowDown);
    assert_eq!(
        f.selection(),
        (11, 23),
        "control+shift+down extends to the paragraph end"
    );
    f.chord(&[ControlLeft], ch("a"));
    assert_eq!(f.selection(), (0, 23));
}

#[test]
fn linux_deletion_shortcuts() {
    let mut f = Field::new(LINUX, 400.0, "one two three", |e| e);
    f.key(Backspace);
    assert_eq!(f.text(), "one two thre");
    f.chord(&[ControlLeft], Backspace);
    assert_eq!(f.text(), "one two ");
    f.set_selection(0, 0);
    f.key(Delete);
    assert_eq!(f.text(), "ne two ");
    f.chord(&[ControlLeft], Delete);
    assert_eq!(f.text(), " two ");
    f.set_selection(4, 4);
    f.chord(&[AltLeft], Backspace);
    assert_eq!(f.text(), " ", "alt+backspace deletes to the line start");
    assert_eq!(f.selection(), (0, 0));
    f.set_selection(0, 0);
    f.chord(&[AltLeft], Delete);
    assert_eq!(f.text(), "");
}

#[test]
fn mac_movement_selection_and_deletion_shortcuts() {
    let mut f = Field::new(MAC, 400.0, "hello big world", |e| e);
    f.chord(&[AltLeft], ArrowLeft);
    assert_eq!(f.selection(), (10, 10), "option+left moves by word");
    f.chord(&[MetaLeft], ArrowLeft);
    assert_eq!(f.selection(), (0, 0), "command+left goes to the line start");
    f.chord(&[MetaLeft], ArrowRight);
    assert_eq!(f.selection(), (15, 15));
    f.chord(&[MetaLeft], ArrowUp);
    assert_eq!(f.selection(), (0, 0));
    f.chord(&[AltLeft], ArrowRight);
    assert_eq!(f.selection(), (5, 5));
    f.chord(&[AltLeft, ShiftLeft], ArrowRight);
    assert_eq!(f.selection(), (5, 9));
    // Shift+option+left back across the base stops at the base.
    f.chord(&[AltLeft, ShiftLeft], ArrowLeft);
    assert_eq!(f.selection(), (5, 6));
    f.chord(&[AltLeft, ShiftLeft], ArrowLeft);
    assert_eq!(f.selection(), (5, 5));
    f.chord(&[MetaLeft, ShiftLeft], ArrowRight);
    assert_eq!(
        f.selection(),
        (5, 15),
        "command+shift+right expands to the line end"
    );
    f.chord(&[MetaLeft], ch("a"));
    assert_eq!(f.selection(), (0, 15));
    // Home scrolls without moving the caret.
    f.set_selection(3, 3);
    f.key(Home);
    assert_eq!(f.selection(), (3, 3));
    f.key(End);
    f.chord(&[MetaLeft], ArrowRight);
    f.chord(&[AltLeft], Backspace);
    assert_eq!(f.text(), "hello big ");
    f.chord(&[MetaLeft], Backspace);
    assert_eq!(f.text(), "");
    f.type_keys("ab");
    f.chord(&[LogicalKey::ControlLeft], ch("t"));
    assert_eq!(f.text(), "ba", "control+T transposes");
}

#[test]
fn copy_cut_and_paste_use_the_clipboard() {
    for (platform, command) in [(LINUX, ControlLeft), (MAC, MetaLeft)] {
        let mut f = Field::new(platform, 400.0, "copy me", |e| e);
        f.set_selection(0, 4);
        assert!(f.chord(std::slice::from_ref(&command), ch("c")));
        assert_eq!(f.t.clipboard().get_text().unwrap().as_deref(), Some("copy"));
        assert_eq!(f.text(), "copy me");
        f.chord(std::slice::from_ref(&command), ch("x"));
        assert_eq!(f.text(), " me");
        assert_eq!(f.selection(), (0, 0));
        f.chord(std::slice::from_ref(&command), End);
        f.set_selection(3, 3);
        f.chord(std::slice::from_ref(&command), ch("v"));
        assert_eq!(f.text(), " mecopy", "{platform:?}");
        assert_eq!(f.selection(), (7, 7));
    }
}

#[test]
fn undo_coalesces_typing_within_the_throttle_and_redo_restores() {
    for (platform, command) in [(LINUX, ControlLeft), (MAC, MetaLeft)] {
        let mut f = Field::new(platform, 400.0, "", |e| e);
        f.type_keys("ab");
        f.t.pump_duration(Duration::from_millis(600)).unwrap();
        f.type_keys("c");
        assert_eq!(f.text(), "abc");
        f.chord(std::slice::from_ref(&command), ch("z"));
        assert_eq!(
            f.text(),
            "ab",
            "{platform:?}: the burst after the pause undoes first"
        );
        f.chord(std::slice::from_ref(&command), ch("z"));
        assert_eq!(f.text(), "", "a and b were one step");
        f.chord(std::slice::from_ref(&command), ch("z"));
        assert_eq!(f.text(), "");
        f.chord(&[command.clone(), ShiftLeft], ch("z"));
        assert_eq!(f.text(), "ab");
        assert!(!f.c.can_redo(&f.t));
    }
}

// ---------------------------------------------------------------------------
// Enter, formatters, obscured and read only fields.

#[test]
fn enter_submits_a_single_line_field_and_types_a_newline_in_a_multiline_one() {
    let log = new_log();
    let (l1, l2) = (log.clone(), log.clone());
    let mut f = Field::new(LINUX, 300.0, "", move |e| {
        e.on_submitted(move |_, text| push(&l1, format!("submitted {text}")))
            .on_changed(move |_, text| push(&l2, format!("changed {text}")))
    });
    f.type_keys("go");
    assert!(f.key(Enter));
    assert_eq!(f.text(), "go");
    assert_eq!(take(&log), vec!["changed g", "changed go", "submitted go"]);
    let focus =
        f.t.state::<EditableTextState, _>(f.e, EditableTextState::focus_node)
            .flatten()
            .unwrap();
    assert!(!focus.has_focus(&f.t), "done leaves the field");
    assert!(!f.t.text_input_state().active);

    let mut f = Field::new(LINUX, 300.0, "", |e| e.multiline(Some(3)));
    f.type_keys("a");
    f.key(Enter);
    f.type_keys("b");
    assert_eq!(f.text(), "a\nb");
    assert_eq!(f.selection(), (3, 3));
}

#[test]
fn formatters_and_max_length_shape_every_change() {
    let mut f = Field::new(LINUX, 300.0, "", |e| {
        e.input_formatter(FilteringTextInputFormatter::digits_only())
    });
    f.type_keys("a1b2");
    assert_eq!(f.text(), "12");
    assert_eq!(f.selection(), (2, 2));
    let mut f = Field::new(LINUX, 300.0, "", |e| e.max_length(3));
    f.type_keys("abcd");
    assert_eq!(f.text(), "abc");
    f.t.clipboard().set_text("xyz").unwrap();
    f.set_selection(1, 1);
    f.chord(&[ControlLeft], ch("v"));
    assert_eq!(f.text(), "abc", "a paste past the limit is refused");
}

#[test]
fn obscured_text_shows_bullets_and_refuses_copy() {
    let mut f = Field::new(LINUX, 300.0, "secret", |e| e.obscure_text(true));
    assert_eq!(f.render().display_text(), "\u{2022}".repeat(6));
    f.t.clipboard().set_text("before").unwrap();
    f.chord(&[ControlLeft], ch("a"));
    assert_eq!(f.selection(), (0, 6));
    f.chord(&[ControlLeft], ch("c"));
    f.chord(&[ControlLeft], ch("x"));
    assert_eq!(f.t.clipboard().get_text().unwrap().as_deref(), Some("before"));
    assert_eq!(f.text(), "secret");
    // Word moves jump over the whole text.
    f.set_selection(3, 3);
    f.chord(&[ControlLeft], ArrowLeft);
    assert_eq!(f.selection(), (0, 0));
    let sem = f.t.semantics();
    let node = sem
        .tree()
        .descendants(sem.root().unwrap())
        .filter_map(|id| sem.tree().get(id))
        .find(|n| n.flags().contains(SemanticsFlag::IsTextField))
        .unwrap();
    assert!(node.flags().contains(SemanticsFlag::IsObscured));
    assert_eq!(node.config().value, "\u{2022}".repeat(6));
}

#[test]
fn read_only_fields_refuse_edits_but_select_and_copy() {
    let mut f = Field::new(LINUX, 300.0, "fixed", |e| e.read_only(true));
    assert!(!f.render().show_cursor(), "no caret by default");
    f.type_keys("x");
    f.key(Backspace);
    f.chord(&[ControlLeft], ch("v"));
    assert_eq!(f.text(), "fixed");
    f.chord(&[ShiftLeft], Home);
    assert_eq!(f.selection(), (5, 0));
    f.chord(&[ControlLeft], ch("c"));
    assert_eq!(f.t.clipboard().get_text().unwrap().as_deref(), Some("fixed"));
    f.chord(&[ControlLeft], ch("x"));
    assert_eq!(f.text(), "fixed");
}

// ---------------------------------------------------------------------------
// The controller and callbacks.

#[test]
fn controller_changes_from_outside_update_the_field_and_clamp_the_selection() {
    let mut f = Field::new(LINUX, 300.0, "hello", |e| e);
    let listened = new_log();
    let l = listened.clone();
    f.c.add_listener(&mut f.t, move |cx, c| push(&l, c.text(cx)));
    f.c.set_value(
        &mut f.t,
        TextEditingValue::new("hi").with_selection(TextSelection::new(1, 2)),
    );
    f.c.set_value(
        &mut f.t,
        TextEditingValue {
            text: "hey".into(),
            selection: TextSelection::new(1, 9),
            composing: None,
        },
    );
    assert_eq!(f.selection(), (1, 3), "clamped to the text");
    f.t.pump().unwrap();
    assert_eq!(f.render().display_text(), "hey");
    assert_eq!(f.render().selection(), Some(TextSelection::new(1, 3)));
    assert_eq!(take(&listened), vec!["hi", "hey"]);
    f.c.set_text(&mut f.t, "x");
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (1, 1));
    f.c.clear(&mut f.t);
    assert_eq!(f.text(), "");
}

#[test]
fn callbacks_run_once_per_user_change() {
    let log: Log = new_log();
    let (a, b, c) = (log.clone(), log.clone(), log.clone());
    let mut f = Field::new(LINUX, 300.0, "", move |e| {
        e.on_changed(move |_, _| push(&a, "changed"))
            .on_selection_changed(move |_, _, cause| push(&b, format!("{cause:?} selection")))
            .on_submitted(move |_, _| push(&c, "submitted"))
    });
    f.type_keys("abc");
    f.key(ArrowLeft);
    f.chord(&[ShiftLeft], Home);
    f.key(Enter);
    let entries = take(&log);
    assert_eq!(count(&entries, "changed"), 3);
    assert_eq!(count(&entries, "Some(Keyboard) selection"), 5);
    assert_eq!(count(&entries, "submitted"), 1);
    // Changes through the controller do not call on_changed.
    f.c.set_text(&mut f.t, "zzz");
    assert!(take(&log).is_empty());
}

// ---------------------------------------------------------------------------
// Pointer selection.

#[test]
fn a_click_puts_the_caret_at_the_nearest_glyph_boundary() {
    let mut f = Field::new(LINUX, 300.0, "Hello", |e| e);
    let hello = width_of("Hello");
    assert!(close(hello, 33.964), "{hello}");
    let he = width_of("He");
    assert!(close(
        f.render().caret_rect_for(molt_text::TextPosition::new(2)).left,
        he
    ));
    for (offset, dx) in [(0, 0.4), (2, -0.4), (2, 0.4), (5, 0.0)] {
        let at = f.point_at(offset, dx);
        f.click(at);
        f.t.pump_duration(Duration::from_millis(400)).unwrap();
        assert_eq!(
            f.selection(),
            (offset, offset),
            "click {dx} from boundary {offset}"
        );
    }
    // Past the end of the text: the end.
    let at = f.point_at(5, 100.0);
    f.click(at);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (5, 5));
}

#[test]
fn double_and_triple_clicks_select_word_and_line_and_drag_extends() {
    let mut f = Field::new(LINUX, 400.0, "one two three\nfour", |e| e.multiline(None));
    let at = f.point_at(5, 1.0);
    f.click(at);
    f.click(at);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (4, 7), "double click: the word");
    f.click(at);
    f.t.pump().unwrap();
    assert_eq!(
        f.selection(),
        (0, 13),
        "triple click: the line, without its break"
    );
    f.t.pump_duration(Duration::from_millis(500)).unwrap();
    // Drag by character.
    let from = f.point_at(1, 0.0);
    let to = f.point_at(10, 0.0);
    let mut g =
        f.t.start_gesture_with(from, PointerDeviceKind::Mouse, PointerButtons::PRIMARY);
    let mid = f.point_at(6, 0.0);
    g.move_to(&mut f.t, mid);
    g.move_to(&mut f.t, to);
    g.up(&mut f.t);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (1, 10));
    f.t.pump_duration(Duration::from_millis(500)).unwrap();
    // Double click then drag: by word.
    let start = f.point_at(5, 1.0);
    f.click(start);
    let mut g =
        f.t.start_gesture_with(start, PointerDeviceKind::Mouse, PointerButtons::PRIMARY);
    let to = f.point_at(10, 1.0);
    g.move_to(&mut f.t, to);
    g.up(&mut f.t);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (4, 13));
}

#[test]
fn shift_click_extends_the_selection() {
    let mut f = Field::new(LINUX, 400.0, "hello world", |e| e);
    f.set_selection(2, 2);
    f.t.send_key_event(KeyEvent::down(ShiftLeft));
    let at = f.point_at(8, 0.0);
    f.click(at);
    f.t.send_key_event(KeyEvent::up(ShiftLeft));
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (2, 8));
}

#[test]
fn touch_taps_go_to_word_edges_and_long_press_selects_a_word() {
    let mut f = Field::new(LINUX, 400.0, "hello world", |e| e);
    // Inside "world", past its first character: the word's end.
    let at = f.point_at(8, 0.3);
    f.t.tap_at(at);
    f.t.pump_duration(Duration::from_millis(400)).unwrap();
    assert_eq!(f.selection(), (11, 11));
    // One character in: the word's start.
    let at = f.point_at(7, 0.3);
    f.t.tap_at(at);
    f.t.pump_duration(Duration::from_millis(400)).unwrap();
    assert_eq!(f.selection(), (6, 6));
    // Double tap selects the word.
    let at = f.point_at(2, 0.3);
    f.t.tap_at(at);
    f.t.tap_at(at);
    f.t.pump_duration(Duration::from_millis(400)).unwrap();
    assert_eq!(f.selection(), (0, 5));
    let at = f.point_at(8, 0.3);
    f.t.long_press_at(at).unwrap();
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (6, 11));
}

#[test]
fn tapping_an_unfocused_field_focuses_it() {
    let mut t = WidgetTester::new();
    let c = TextEditingController::new(&mut t, "abc");
    t.pump_widget(app(LINUX, 300.0, EditableText::new().controller(c)))
        .unwrap();
    let e = find_one::<EditableText>(&t);
    assert!(!t.text_input_state().active);
    let center = t.center(e).unwrap();
    let mut g = t.start_gesture_with(center, PointerDeviceKind::Mouse, PointerButtons::PRIMARY);
    g.up(&mut t);
    t.pump().unwrap();
    assert!(t.text_input_state().active);
    t.hover_at(center);
    assert_eq!(t.owner().mouse_cursor(), crate::MouseCursor::Text);
}

// ---------------------------------------------------------------------------
// Revealing the caret.

#[test]
fn typing_past_the_edge_of_a_narrow_field_scrolls_the_caret_into_view() {
    let mut f = Field::new(LINUX, 50.0, "", |e| e);
    f.type_keys("hello");
    assert_eq!(f.render().effective_scroll_offset(), 0.0, "still fits");
    f.type_keys(" world");
    let render = f.render();
    let text = width_of("hello world");
    // The caret (2 px wide, right after the text) ends at the right edge.
    let expected = text + 2.0 - 50.0;
    assert!(
        close(render.effective_scroll_offset(), expected),
        "{} vs {expected}",
        render.effective_scroll_offset()
    );
    assert!(close(expected, 25.36), "{expected}");
    // The text box reserves one more pixel (the caret gap) at the end.
    assert!(close(render.max_scroll_extent(), expected + CARET_GAP));
    assert!(close(render.caret_rect().unwrap().right, 50.0));
    // Home brings the start back.
    f.key(Home);
    assert_eq!(f.render().effective_scroll_offset(), 0.0);
}

#[test]
fn a_multiline_field_scrolls_vertically_to_the_caret() {
    let mut f = Field::new(LINUX, 200.0, "", |e| e.multiline(Some(2)));
    let line = f.render().preferred_line_height();
    assert!(close(line, 19.068), "{line}");
    f.type_keys("a");
    for c in ["b", "c", "d"] {
        f.key(Enter);
        f.type_keys(c);
    }
    assert!(close(f.t.size(f.e).unwrap().height, 2.0 * line));
    assert!(close(f.render().effective_scroll_offset(), 2.0 * line));
    f.chord(&[ControlLeft], Home);
    assert_eq!(f.render().effective_scroll_offset(), 0.0);
}

// ---------------------------------------------------------------------------
// Semantics.

#[test]
fn semantics_node_is_a_text_field_with_the_value() {
    let mut f = Field::new(LINUX, 300.0, "hello", |e| e);
    let sem = f.t.semantics();
    let node = sem
        .tree()
        .descendants(sem.root().unwrap())
        .filter_map(|id| sem.tree().get(id))
        .find(|n| n.flags().contains(SemanticsFlag::IsTextField))
        .unwrap();
    let id = node.id();
    assert_eq!(node.config().value, "hello");
    assert!(node.flags().contains(SemanticsFlag::IsFocused));
    assert!(!node.flags().contains(SemanticsFlag::IsMultiline));
    assert!(
        node.actions()
            .contains(molt_semantics::SemanticsAction::MoveCursorBackwardByCharacter)
    );
    assert!(f.t.perform_semantics_action(id, molt_semantics::SemanticsAction::MoveCursorBackwardByCharacter));
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (4, 4));
}

#[test]
fn padding_moves_the_cursor_area_with_the_field() {
    let mut t = WidgetTester::new();
    let c = TextEditingController::new(&mut t, "ab");
    t.pump_widget(DefaultKeyboardActions::new(
        Align::new(Alignment::TOP_LEFT).child(
            Padding::new(EdgeInsets::ltrb(10.0, 20.0, 0.0, 0.0))
                .child(SizedBox::from_options(Some(100.0), None).child(EditableText::new().controller(c))),
        ),
    ))
    .unwrap();
    let e = find_one::<EditableText>(&t);
    t.show_keyboard(e);
    t.pump().unwrap();
    let f = Field { t, c, e };
    let caret = f.render().caret_rect().unwrap();
    let area = f.t.text_input_state().cursor_area.unwrap();
    assert_eq!(area, caret.shift(Offset::new(10.0, 20.0)));
    assert!(close(area.left, 10.0 + width_of("ab")), "{area:?}");
    assert!(close(area.left, 26.464), "{area:?}");
    assert_eq!(area, Rect::from_ltwh(area.left, area.top, 2.0, area.height()));
}

#[test]
fn tab_moves_focus_and_the_text_input_connection_between_fields() {
    let mut t = WidgetTester::new();
    let a = TextEditingController::new(&mut t, "");
    let b = TextEditingController::new(&mut t, "");
    t.pump_widget(DefaultKeyboardActions::new(Column::new([
        SizedBox::from_options(Some(200.0), None)
            .child(EditableText::new().controller(a))
            .into_widget(),
        SizedBox::from_options(Some(200.0), None)
            .child(EditableText::new().controller(b))
            .into_widget(),
    ])))
    .unwrap();
    let fields = t.find_by_type::<EditableText>();
    t.show_keyboard(fields[0]);
    t.pump().unwrap();
    assert_eq!(t.owner_mut().text_input().client_element(), Some(fields[0]));
    t.send_key_event(KeyEvent::down(LogicalKey::Character("x".into())));
    assert!(t.send_key_down_up(LogicalKey::Tab));
    t.pump().unwrap();
    assert_eq!(t.owner_mut().text_input().client_element(), Some(fields[1]));
    t.send_key_event(KeyEvent::down(LogicalKey::Character("y".into())));
    t.send_text_input_event(crate::TextInputEvent::Commit("z".into()));
    t.pump().unwrap();
    assert_eq!(a.text(&t), "x");
    assert_eq!(b.text(&t), "yz");
    let first_connected = t
        .state::<EditableTextState, _>(fields[0], |s| s.connection().is_some())
        .unwrap();
    assert!(!first_connected);
    // The cursor area is the second field's caret.
    let area = t.text_input_state().cursor_area.unwrap();
    let second = t.global_rect(fields[1]).unwrap();
    assert!(
        area.top >= second.top && area.bottom <= second.bottom + 1e-9,
        "{area:?} in {second:?}"
    );
}

#[test]
fn on_key_event_sees_keys_before_the_editing_shortcuts() {
    let log = new_log();
    let seen = log.clone();
    let mut f = Field::new(LINUX, 300.0, "abc", move |e| {
        e.on_key_event(move |cx, event| {
            assert!(cx.element().is_some(), "key callbacks know their element");
            if event.kind != crate::KeyEventKind::Down {
                return crate::KeyEventResult::Ignored;
            }
            match &event.logical {
                LogicalKey::ArrowLeft | LogicalKey::Enter => {
                    push(&seen, format!("{:?}", event.logical));
                    crate::KeyEventResult::Handled
                }
                _ => crate::KeyEventResult::Ignored,
            }
        })
    });
    assert_eq!(f.selection(), (3, 3));
    assert!(f.t.send_key_down_up(LogicalKey::ArrowLeft));
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (3, 3), "the arrow never reached the shortcuts");
    f.t.send_key_down_up(LogicalKey::Enter);
    assert_eq!(take(&log), ["ArrowLeft", "Enter"]);
    // Ignored keys go on as usual.
    f.type_keys("d");
    assert_eq!(f.text(), "abcd");
    f.t.send_key_down_up(LogicalKey::ArrowRight);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (4, 4));
}
