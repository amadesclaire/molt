//! Input decorator geometry, `TextField` behavior and the selection UI
//! (handles, toolbar, context menu).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, missing_docs)]

mod common;

use std::time::Duration;

use common::{Drawn, app, drawn, same_color, text_width};
use molt_animation::{Curve, curves};
use molt_core::{Alignment, Color, Offset, Rect};
use molt_gestures::{PointerButtons, PointerDeviceKind};
use molt_material::{
    ColorScheme, DesktopTextSelectionToolbar, Icon, Icons, InputDecoration, InputDecorator,
    InputDecoratorState, RenderInputDecorator, SelectionHandlePainter, TextField, TextFieldState,
    TextSelectionToolbar, ThemeData, ToolbarKind,
};
use molt_text::TextSelection;
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Align, CustomPaint, EditableText, ElementId, IntoWidget, LogicalKey, Overlay, OverlayEntry, SizedBox,
    TextEditingController, Widget,
};

const WIDTH: f64 = 300.0;

/// `child` 300 wide at the top left of an overlay in a Material app.
fn host<M>(child: impl IntoWidget<M>) -> Widget {
    let child = Align::new(Alignment::TOP_LEFT)
        .child(SizedBox::from_options(Some(WIDTH), None).child(child))
        .into_widget();
    app(Overlay::new(vec![OverlayEntry::new(move |_| child.clone())]))
}

fn scheme() -> ColorScheme {
    ThemeData::light().color_scheme
}

fn body_large() -> molt_text::TextStyle {
    ThemeData::light().text_theme.body_large
}

fn pumped(widget: Widget) -> WidgetTester {
    let mut t = WidgetTester::new();
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(widget).unwrap();
    t
}

fn decorator(t: &WidgetTester) -> ElementId {
    t.find_by_type::<InputDecorator>()[0]
}

fn render(t: &WidgetTester) -> &RenderInputDecorator {
    let id = t.render_id(decorator(t)).unwrap();
    t.owner()
        .render_tree()
        .object::<RenderInputDecorator>(id)
        .unwrap()
}

fn editable(t: &WidgetTester) -> ElementId {
    t.find_by_type::<EditableText>()[0]
}

fn field_state<R>(t: &WidgetTester, f: impl FnOnce(&TextFieldState) -> R) -> R {
    let e = t.find_by_type::<TextField>()[0];
    t.state::<TextFieldState, _>(e, f).unwrap()
}

fn controller(t: &WidgetTester) -> TextEditingController {
    field_state(t, |s| s.controller().unwrap())
}

fn assert_rect(actual: Rect, expected: Rect) {
    let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
    assert!(
        close(actual.left, expected.left)
            && close(actual.top, expected.top)
            && close(actual.right, expected.right)
            && close(actual.bottom, expected.bottom),
        "{actual:?} != {expected:?}"
    );
}

/// Focuses the field and pumps until the label animation is at `t` of its
/// 167 ms (the ticker starts on the frame after the focus change).
fn focus_and_pump(t: &mut WidgetTester, fraction: f64) {
    let e = editable(t);
    t.show_keyboard(e);
    t.pump().unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_secs_f64(0.167 * fraction))
        .unwrap();
}

fn label_width() -> f64 {
    text_width(body_large(), "Label")
}

// ---------------------------------------------------------------------------
// Decorator geometry.

#[test]
fn filled_label_rests_centered_and_floats_to_the_top() {
    let mut t = pumped(host(
        TextField::new().with_decoration(InputDecoration::filled_variant().label_text("Label")),
    ));
    let w = label_width();
    assert_eq!(t.size(decorator(&t)).unwrap().height, 56.0);
    assert_rect(
        render(&t).label_rect().unwrap(),
        Rect::from_ltrb(12.0, 16.0, 12.0 + w, 40.0),
    );
    assert_rect(
        t.global_rect(editable(&t)).unwrap(),
        Rect::from_ltrb(12.0, 24.0, 288.0, 48.0),
    );

    focus_and_pump(&mut t, 0.5);
    let value = t.state::<InputDecoratorState, _>(decorator(&t), InputDecoratorState::float_value);
    assert_eq!(value, Some(0.5));
    let c = curves::FAST_OUT_SLOW_IN.transform(0.5);
    let scale = 1.0 - 0.25 * c;
    let top = 16.0 + (8.0 - 16.0) * c;
    assert_rect(
        render(&t).label_rect().unwrap(),
        Rect::from_ltrb(12.0, top, 12.0 + w * scale, top + 24.0 * scale),
    );

    t.pump_and_settle().unwrap();
    assert_rect(
        render(&t).label_rect().unwrap(),
        Rect::from_ltrb(12.0, 8.0, 12.0 + w * 0.75, 26.0),
    );
    assert_eq!(t.size(decorator(&t)).unwrap().height, 56.0);
}

#[test]
fn outlined_label_floats_onto_the_border_and_cuts_a_gap() {
    let mut t = pumped(host(
        TextField::new().with_decoration(InputDecoration::outlined().label_text("Label")),
    ));
    let w = label_width();
    assert_eq!(t.size(decorator(&t)).unwrap().height, 56.0);
    assert_rect(
        render(&t).label_rect().unwrap(),
        Rect::from_ltrb(12.0, 16.0, 12.0 + w, 40.0),
    );
    assert_eq!(render(&t).gap(), None);
    assert_rect(
        t.global_rect(editable(&t)).unwrap(),
        Rect::from_ltrb(12.0, 16.0, 288.0, 40.0),
    );

    focus_and_pump(&mut t, 0.5);
    let c = curves::FAST_OUT_SLOW_IN.transform(0.5);
    let (start, open) = render(&t).gap().unwrap();
    assert_eq!(start, 9.0);
    assert!((open - (w * 0.75 + 8.0) * c).abs() < 1e-9, "{open}");

    t.pump_and_settle().unwrap();
    // Centered on the 2 px focused border: -18 / 2 + 2 / 2.
    assert_rect(
        render(&t).label_rect().unwrap(),
        Rect::from_ltrb(12.0, -8.0, 12.0 + w * 0.75, 10.0),
    );
    let (start, open) = render(&t).gap().unwrap();
    assert_eq!(start, 9.0);
    assert!((open - (w * 0.75 + 8.0)).abs() < 1e-9);
    // The border path skips the gap: it stops at 9 and resumes at 9 + open.
    let border = drawn(&t)
        .into_iter()
        .find_map(|d| match d {
            Drawn::Path(_, path, paint) if same_color(paint.color, scheme().primary) => Some(path),
            _ => None,
        })
        .unwrap();
    let text = format!("{border:?}");
    assert!(text.contains("LineTo(Offset { dx: 9.0, dy: 1.0 })"), "{text}");
    assert!(
        text.contains(&format!("MoveTo(Offset {{ dx: {:?}, dy: 1.0 }})", 9.0 + open)),
        "{text}"
    );
}

#[test]
fn dense_fields_are_48_high() {
    for decoration in [
        InputDecoration::filled_variant().label_text("Label"),
        InputDecoration::outlined().label_text("Label"),
        InputDecoration::new().label_text("Label"),
    ] {
        let dense = decoration.clone().is_dense(true);
        let t = pumped(host(TextField::new().with_decoration(decoration)));
        assert_eq!(t.size(decorator(&t)).unwrap().height, 56.0);
        let t = pumped(host(TextField::new().with_decoration(dense)));
        assert_eq!(t.size(decorator(&t)).unwrap().height, 48.0);
    }
}

#[test]
fn filled_text_floats_the_label_without_focus() {
    let t =
        pumped(host(TextField::new().controller_text("Hi").with_decoration(
            InputDecoration::filled_variant().label_text("Label"),
        )));
    let w = label_width();
    assert_rect(
        render(&t).label_rect().unwrap(),
        Rect::from_ltrb(12.0, 8.0, 12.0 + w * 0.75, 26.0),
    );
}

#[test]
fn helper_error_and_counter_sit_below_the_container() {
    let t = pumped(host(
        TextField::new().max_length(10).with_decoration(
            InputDecoration::filled_variant()
                .label_text("Label")
                .helper_text("Helper"),
        ),
    ));
    // 56 + 8 gap + 16 line of body small.
    assert_eq!(t.size(decorator(&t)).unwrap().height, 80.0);
    let helper = t.global_rect(t.find_text("Helper")[0]).unwrap();
    assert_eq!((helper.left, helper.top, helper.bottom), (12.0, 64.0, 80.0));
    let counter = t.global_rect(t.find_text("0/10")[0]).unwrap();
    assert_eq!((counter.right, counter.top), (288.0, 64.0));

    let t = pumped(host(
        TextField::new().with_decoration(
            InputDecoration::filled_variant()
                .label_text("Label")
                .helper_text("Helper")
                .error_text("Wrong"),
        ),
    ));
    assert!(t.find_text("Helper").is_empty());
    let error = t.global_rect(t.find_text("Wrong")[0]).unwrap();
    assert_eq!((error.left, error.top), (12.0, 64.0));
    let ops = drawn(&t);
    let underline = ops
        .iter()
        .find(|d| matches!(d, Drawn::Line(..)))
        .expect("an underline");
    assert!(same_color(underline.color(), scheme().error));
}

#[test]
fn prefix_and_suffix_icons_take_48_wide_slots() {
    let t = pumped(host(
        TextField::new().with_decoration(
            InputDecoration::filled_variant()
                .label_text("Label")
                .prefix_icon(Icon::new(Icons::search()))
                .suffix_icon(Icon::new(Icons::close())),
        ),
    ));
    assert_eq!(t.size(decorator(&t)).unwrap().height, 56.0);
    let icons = t.find_by_type::<Icon>();
    let prefix = t.global_rect(icons[0]).unwrap();
    let suffix = t.global_rect(icons[1]).unwrap();
    assert_rect(prefix, Rect::from_ltrb(12.0, 16.0, 36.0, 40.0));
    assert_rect(suffix, Rect::from_ltrb(264.0, 16.0, 288.0, 40.0));
    let input = t.global_rect(editable(&t)).unwrap();
    assert_eq!((input.left, input.right), (48.0, 252.0));
}

#[test]
fn prefix_and_suffix_text_show_once_the_label_floats() {
    let mut t = pumped(host(
        TextField::new().with_decoration(
            InputDecoration::filled_variant()
                .label_text("Label")
                .prefix_text("$")
                .suffix_text("kg"),
        ),
    ));
    let input = t.global_rect(editable(&t)).unwrap();
    let dollar = text_width(body_large(), "$");
    let kg = text_width(body_large(), "kg");
    assert_eq!(input.left, 12.0 + dollar);
    assert_eq!(input.right, 288.0 - kg);
    focus_and_pump(&mut t, 1.0);
    t.pump_and_settle().unwrap();
    let prefix = t.global_rect(t.find_text("$")[0]).unwrap();
    assert_eq!((prefix.left, prefix.top), (12.0, 24.0));
}

// ---------------------------------------------------------------------------
// TextField behavior.

#[test]
fn typing_updates_the_text_and_the_counter() {
    let mut t = pumped(host(TextField::new().max_length(5)));
    assert_eq!(t.find_text("0/5").len(), 1);
    let e = editable(&t);
    t.enter_text(e, "abc");
    t.pump().unwrap();
    assert_eq!(controller(&t).text(&t), "abc");
    assert_eq!(t.find_text("3/5").len(), 1);
    t.send_key_down_up(LogicalKey::Backspace);
    t.pump().unwrap();
    assert_eq!(controller(&t).text(&t), "ab");
    assert_eq!(t.find_text("2/5").len(), 1);
    // The limit is enforced.
    t.enter_text(e, "abcdefgh");
    t.pump().unwrap();
    assert_eq!(controller(&t).text(&t), "abcde");
    assert_eq!(t.find_text("5/5").len(), 1);
}

#[test]
fn on_changed_and_on_submitted_run() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let (a, b) = (Rc::clone(&log), Rc::clone(&log));
    let mut t = pumped(host(
        TextField::new()
            .on_changed(move |_, s| a.borrow_mut().push(format!("changed {s}")))
            .on_submitted(move |_, s| b.borrow_mut().push(format!("submitted {s}"))),
    ));
    let e = editable(&t);
    t.enter_text(e, "go");
    t.pump().unwrap();
    t.send_key_down_up(LogicalKey::Enter);
    t.pump().unwrap();
    assert_eq!(*log.borrow(), ["changed go", "submitted go"]);
}

#[test]
fn error_state_colors_the_border_label_and_caret() {
    let mut t = pumped(host(
        TextField::new().with_decoration(
            InputDecoration::filled_variant()
                .label_text("Label")
                .error_text("Bad"),
        ),
    ));
    let e = editable(&t);
    t.show_keyboard(e);
    t.pump_and_settle().unwrap();
    let error = scheme().error;
    let ops = drawn(&t);
    let line = ops.iter().find(|d| matches!(d, Drawn::Line(..))).unwrap();
    assert!(same_color(line.color(), error));
    assert_eq!(line.paint().unwrap().stroke_width, 2.0);
    // Caret.
    assert!(ops.iter().any(|d| matches!(d, Drawn::Rect(r, p)
        if same_color(p.color, error) && r.width() == 2.0 && r.height() == 24.0)));
    // Label and error text glyphs.
    let glyphs = ops
        .iter()
        .filter(|d| matches!(d, Drawn::Glyphs(..)) && same_color(d.color(), error))
        .count();
    assert!(
        glyphs >= 2,
        "{glyphs} {:?}",
        ops.iter()
            .filter(|d| matches!(d, Drawn::Glyphs(..)))
            .collect::<Vec<_>>()
    );
}

#[test]
fn disabled_field_refuses_focus_and_dims() {
    let mut t =
        pumped(host(TextField::new().enabled(false).with_decoration(
            InputDecoration::filled_variant().label_text("Label"),
        )));
    t.tap_at(Offset::new(100.0, 36.0));
    t.pump().unwrap();
    assert!(!field_state(&t, TextFieldState::is_focused));
    let on_surface = scheme().on_surface;
    let line = drawn(&t)
        .into_iter()
        .find(|d| matches!(d, Drawn::Line(..)))
        .unwrap();
    assert!(same_color(line.color(), on_surface.scale_alpha(0.38)));
    let fill = drawn(&t)
        .into_iter()
        .find(|d| matches!(d, Drawn::RRect(..)))
        .unwrap();
    assert!(same_color(fill.color(), on_surface.scale_alpha(0.04)));
}

#[test]
fn tap_anywhere_focuses_and_shows_the_caret() {
    use std::cell::Cell;
    use std::rc::Rc;
    let taps = Rc::new(Cell::new(0));
    let count = Rc::clone(&taps);
    let mut t = pumped(host(
        TextField::new()
            .on_tap(move |_| count.set(count.get() + 1))
            .with_decoration(InputDecoration::filled_variant().label_text("Label")),
    ));
    // Above the input, in the container's top padding.
    t.tap_at(Offset::new(150.0, 4.0));
    t.pump_and_settle().unwrap();
    assert!(field_state(&t, TextFieldState::is_focused));
    assert_eq!(taps.get(), 1);
    let primary = scheme().primary;
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::Rect(r, p)
        if same_color(p.color, primary) && *r == Rect::from_ltrb(12.0, 24.0, 14.0, 48.0))));
}

#[test]
fn tap_in_the_decorator_padding_moves_the_caret() {
    let mut t = pumped(host(
        TextField::new()
            .controller_text("hello world")
            .with_decoration(InputDecoration::filled_variant().label_text("Label")),
    ));
    // Below the text, near its end, in the container's bottom padding.
    let end = 12.0 + text_width(body_large(), "hello world");
    t.tap_at(Offset::new(end - 2.0, 52.0));
    t.pump().unwrap();
    assert!(field_state(&t, TextFieldState::is_focused));
    let sel = controller(&t).selection(&t);
    assert!(sel.is_collapsed() && sel.extent == 11, "{sel:?}");
    // Left of the text, in the start padding: the caret goes to 0.
    t.tap_at(Offset::new(4.0, 36.0));
    t.pump().unwrap();
    let sel = controller(&t).selection(&t);
    assert!(sel.is_collapsed() && sel.extent == 0, "{sel:?}");
}

#[test]
fn long_press_in_the_decorator_padding_selects_the_nearest_word() {
    let mut t = pumped(host(
        TextField::new()
            .controller_text("hello world")
            .with_decoration(InputDecoration::filled_variant().label_text("Label")),
    ));
    let x = 12.0 + text_width(body_large(), "hello w");
    t.long_press_at(Offset::new(x, 52.0)).unwrap();
    t.pump().unwrap();
    assert_eq!(controller(&t).selection(&t), TextSelection::new(6, 11));
    assert!(field_state(&t, TextFieldState::handles_visible));
    assert_eq!(
        field_state(&t, TextFieldState::toolbar),
        Some(ToolbarKind::Mobile)
    );
}

#[test]
fn hover_darkens_the_border() {
    let mut t = pumped(host(
        TextField::new().with_decoration(InputDecoration::outlined().label_text("Label")),
    ));
    let border = |t: &WidgetTester| {
        drawn(t)
            .into_iter()
            .find(|d| matches!(d, Drawn::RRect(_, p) if !d.is_fill() && p.stroke_width > 0.0))
            .unwrap()
            .color()
    };
    assert!(same_color(border(&t), scheme().outline));
    t.hover_at(Offset::new(100.0, 28.0));
    t.pump().unwrap();
    assert!(field_state(&t, TextFieldState::is_hovering));
    // The color runs there over 167 ms.
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(60)).unwrap();
    let mid = border(&t);
    assert!(!same_color(mid, scheme().outline) && !same_color(mid, scheme().on_surface));
    t.pump_and_settle().unwrap();
    assert!(same_color(border(&t), scheme().on_surface));
}

#[test]
fn obscured_text_hides_copy_and_cut() {
    let mut t = pumped(host(
        TextField::new().controller_text("secret").obscure_text(true),
    ));
    let e = editable(&t);
    t.show_keyboard(e);
    t.pump().unwrap();
    t.long_press_at(Offset::new(20.0, 28.0)).unwrap();
    t.pump().unwrap();
    // An obscured long press selects everything.
    assert_eq!(controller(&t).selection(&t), TextSelection::new(0, 6));
    assert_eq!(labels(&t), Vec::<String>::new());
    let w = t.find_by_type::<EditableText>()[0];
    assert!(
        t.owner()
            .widget(w)
            .unwrap()
            .downcast_ref::<EditableText>()
            .unwrap()
            .obscure_text
    );
}

// ---------------------------------------------------------------------------
// Selection handles and toolbars.

/// The labels of the toolbar buttons showing, in order.
fn labels(t: &WidgetTester) -> Vec<String> {
    let mut out = Vec::new();
    for kind in ["Cut", "Copy", "Paste", "Select all"] {
        for e in t.find_text(kind) {
            out.push((t.global_rect(e).unwrap().left, kind.to_owned()));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, k)| k).collect()
}

fn handle_rects(t: &WidgetTester) -> Vec<Rect> {
    t.find_by_type::<CustomPaint<SelectionHandlePainter>>()
        .into_iter()
        .map(|e| t.global_rect(e).unwrap())
        .collect()
}

/// A bare field with `text` at the origin: the text starts at x 0, its
/// line is 0 to 24.
fn bare(text: &str) -> Widget {
    host(TextField::new().controller_text(text).decoration(None))
}

#[test]
fn long_press_selects_a_word_and_shows_handles_and_toolbar() {
    let mut t = pumped(bare("hello world"));
    let style = body_large();
    let x = text_width(style.clone(), "hello w");
    t.long_press_at(Offset::new(x, 12.0)).unwrap();
    t.pump().unwrap();
    assert_eq!(controller(&t).selection(&t), TextSelection::new(6, 11));
    assert!(field_state(&t, TextFieldState::handles_visible));
    assert_eq!(
        field_state(&t, TextFieldState::toolbar),
        Some(ToolbarKind::Mobile)
    );
    let start = text_width(style.clone(), "hello ");
    let end = text_width(style, "hello world");
    let rects = handle_rects(&t);
    assert_eq!(rects.len(), 2);
    assert_rect(rects[0], Rect::from_ltrb(start - 22.0, 24.0, start, 46.0));
    assert_rect(rects[1], Rect::from_ltrb(end, 24.0, end + 22.0, 46.0));
    assert_eq!(labels(&t), ["Cut", "Copy", "Select all"]);
    // The toolbar does not fit above the field: it goes 20 below the line.
    let bar = t.find_by_type::<TextSelectionToolbar>()[0];
    let material = t
        .find_by_type::<molt_material::Material>()
        .into_iter()
        .rfind(|&m| t.owner().descendants(bar).contains(&m))
        .unwrap();
    let rect = t.global_rect(material).unwrap();
    assert_eq!(rect.top, 44.0);
    assert_eq!(rect.height(), 44.0);
    // Centered on the selection, but kept 8 inside the screen.
    let centered = f64::midpoint(start, end) - rect.width() / 2.0;
    assert!((rect.left - centered.max(8.0)).abs() < 1e-3, "{rect:?}");
}

#[test]
fn dragging_the_end_handle_extends_by_glyphs() {
    let mut t = pumped(bare("hello world again"));
    let style = body_large();
    t.long_press_at(Offset::new(text_width(style.clone(), "he"), 12.0))
        .unwrap();
    t.pump().unwrap();
    assert_eq!(controller(&t).selection(&t), TextSelection::new(0, 5));
    let rects = handle_rects(&t);
    let end = rects[1].center();
    // Drag right to the middle of the "r" of "world": selection ends after "wo".
    let target = text_width(style.clone(), "hello wo") + 1.0;
    let dx = target - text_width(style.clone(), "hello");
    let mut g = t.start_gesture(end);
    g.move_by(&mut t, Offset::new(dx / 2.0, 0.0));
    t.pump().unwrap();
    g.move_by(&mut t, Offset::new(dx / 2.0, 0.0));
    t.pump().unwrap();
    g.up(&mut t);
    t.pump().unwrap();
    t.pump().unwrap();
    assert_eq!(controller(&t).selection(&t), TextSelection::new(0, 8));
    // The handle followed.
    let moved = handle_rects(&t)[1];
    assert!(
        (moved.left - text_width(style, "hello wo")).abs() < 1e-3,
        "{moved:?}"
    );
}

#[test]
fn handles_never_cross() {
    let mut t = pumped(bare("hello world"));
    let style = body_large();
    t.long_press_at(Offset::new(text_width(style.clone(), "hello w"), 12.0))
        .unwrap();
    t.pump().unwrap();
    let start = handle_rects(&t)[0].center();
    // Drag the start handle far past the end.
    let mut g = t.start_gesture(start);
    g.move_by(&mut t, Offset::new(30.0, 0.0));
    g.move_by(&mut t, Offset::new(200.0, 0.0));
    g.up(&mut t);
    t.pump().unwrap();
    let sel = controller(&t).selection(&t);
    assert!(sel.start() < sel.end(), "{sel:?}");
    assert_eq!(sel.end(), 11);
}

#[test]
fn toolbar_buttons_follow_the_selection_and_read_only() {
    // Empty field: only paste, and only with something on the clipboard.
    let mut t = pumped(bare(""));
    t.long_press_at(Offset::new(10.0, 12.0)).unwrap();
    t.pump().unwrap();
    assert_eq!(labels(&t), Vec::<String>::new());
    t.clipboard().set_text("clip").unwrap();
    t.long_press_at(Offset::new(10.0, 12.0)).unwrap();
    t.pump().unwrap();
    assert_eq!(labels(&t), ["Paste"]);

    // Read only: copy and select all.
    let mut t = pumped(host(
        TextField::new()
            .controller_text("one two")
            .read_only(true)
            .decoration(None),
    ));
    t.clipboard().set_text("clip").unwrap();
    t.long_press_at(Offset::new(5.0, 12.0)).unwrap();
    t.pump().unwrap();
    assert_eq!(controller(&t).selection(&t), TextSelection::new(0, 3));
    assert_eq!(labels(&t), ["Copy", "Select all"]);
}

fn tap_label(t: &mut WidgetTester, label: &str) {
    let e = t.find_text(label)[0];
    let c = t.global_rect(e).unwrap().center();
    t.tap_at(c);
    t.pump().unwrap();
}

#[test]
fn copy_cut_paste_and_select_all_use_the_clipboard() {
    let mut t = pumped(bare("hello world"));
    let style = body_large();
    let x = text_width(style, "hel");
    t.long_press_at(Offset::new(x, 12.0)).unwrap();
    t.pump().unwrap();
    tap_label(&mut t, "Copy");
    assert_eq!(t.clipboard().get_text().unwrap().as_deref(), Some("hello"));
    assert_eq!(field_state(&t, TextFieldState::toolbar), None);

    t.long_press_at(Offset::new(x, 12.0)).unwrap();
    t.pump().unwrap();
    tap_label(&mut t, "Cut");
    assert_eq!(controller(&t).text(&t), " world");
    assert_eq!(field_state(&t, TextFieldState::toolbar), None);

    t.long_press_at(Offset::new(30.0, 12.0)).unwrap();
    t.pump().unwrap();
    assert_eq!(labels(&t), ["Cut", "Copy", "Paste", "Select all"]);
    tap_label(&mut t, "Select all");
    assert_eq!(controller(&t).selection(&t), TextSelection::new(0, 6));
    assert_eq!(labels(&t), ["Cut", "Copy", "Paste"]);
    tap_label(&mut t, "Paste");
    assert_eq!(controller(&t).text(&t), "hello");
}

#[test]
fn right_click_opens_the_context_menu_at_the_pointer() {
    let mut t = pumped(bare("hello world"));
    let at = Offset::new(text_width(body_large(), "hello wo"), 12.0);
    let mut g = t.start_gesture_with(at, PointerDeviceKind::Mouse, PointerButtons::SECONDARY);
    g.up(&mut t);
    t.pump().unwrap();
    assert_eq!(
        field_state(&t, TextFieldState::toolbar),
        Some(ToolbarKind::Desktop(at))
    );
    assert!(!field_state(&t, TextFieldState::handles_visible));
    let menu = t.find_by_type::<DesktopTextSelectionToolbar>()[0];
    let material = t
        .find_by_type::<molt_material::Material>()
        .into_iter()
        .find(|&m| t.owner().descendants(menu).contains(&m))
        .unwrap();
    let rect = t.global_rect(material).unwrap();
    assert_eq!((rect.left, rect.top, rect.width()), (at.dx, at.dy, 222.0));
    // A caret was placed at the click (outside any selection).
    assert!(controller(&t).selection(&t).is_collapsed());
    assert_eq!(labels(&t), ["Select all"]);
    // Escape closes it.
    t.send_key_down_up(LogicalKey::Escape);
    t.pump().unwrap();
    assert_eq!(field_state(&t, TextFieldState::toolbar), None);
}

#[test]
fn mouse_selection_shows_no_handles_and_a_press_elsewhere_hides_the_toolbar() {
    let mut t = pumped(bare("hello world"));
    let mut g = t.start_gesture_with(
        Offset::new(2.0, 12.0),
        PointerDeviceKind::Mouse,
        PointerButtons::PRIMARY,
    );
    g.move_to(&mut t, Offset::new(40.0, 12.0));
    g.up(&mut t);
    t.pump().unwrap();
    assert!(!controller(&t).selection(&t).is_collapsed());
    assert!(!field_state(&t, TextFieldState::handles_visible));
    assert!(handle_rects(&t).is_empty());

    t.long_press_at(Offset::new(10.0, 12.0)).unwrap();
    t.pump().unwrap();
    assert!(field_state(&t, TextFieldState::toolbar).is_some());
    t.tap_at(Offset::new(600.0, 400.0));
    t.pump().unwrap();
    assert_eq!(field_state(&t, TextFieldState::toolbar), None);
    assert!(!field_state(&t, TextFieldState::handles_visible));
}

#[test]
fn dark_toolbar_uses_the_dark_surface() {
    assert!(same_color(
        molt_material::toolbar_color(&ThemeData::dark().color_scheme),
        Color::from_argb32(0xff42_4242)
    ));
    assert!(same_color(
        molt_material::toolbar_color(&ThemeData::light().color_scheme),
        Color::WHITE
    ));
}
