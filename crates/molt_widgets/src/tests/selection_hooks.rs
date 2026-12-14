//! The text field hooks of `EditableText` (`editable_text_hooks.rs`): the
//! paragraph moves now run on `molt_text`'s editor, the handle layer links,
//! selection endpoints in global coordinates, the handle drag entry points,
//! the context menu request, wheel scrolling of a multiline field,
//! clipboard and select-all entry points, and the `SetSelection` and
//! `SetText` semantics actions.

use std::cell::RefCell;
use std::rc::Rc;

use molt_core::{Alignment, EdgeInsets, Offset};
use molt_gestures::{PointerButtons, PointerDeviceKind};
use molt_semantics::{ActionArgs, SemanticsFlag};
use molt_text::{TextPosition, TextSelection};

use super::editable::{Field, LINUX, close, width_of};
use super::find_one;
use crate::testing::WidgetTester;
use crate::{
    Align, CompositedTransformFollower, DefaultKeyboardActions, DefaultTargetPlatform, EditableText,
    EditableTextState, EventCx, IntoWidget, Key, LayerLink, LogicalKey, Padding, SizedBox, Stack,
    StateHandle, TextEditingController, Widget,
};

fn handle(f: &Field) -> StateHandle<EditableTextState> {
    StateHandle::new(f.e)
}

#[test]
fn paragraph_moves_use_the_editor_and_step_over_boundaries() {
    use LogicalKey::{ArrowDown, ArrowUp, ControlLeft, ShiftLeft};
    let mut f = Field::new(LINUX, 300.0, "ab\ncd\nef", |e| e.multiline(None));
    f.set_selection(0, 0);
    f.chord(&[ControlLeft, ShiftLeft], ArrowDown);
    assert_eq!(f.selection(), (0, 2));
    f.chord(&[ControlLeft, ShiftLeft], ArrowDown);
    assert_eq!(f.selection(), (0, 5), "at a boundary, on to the next one");
    f.chord(&[ControlLeft, ShiftLeft], ArrowUp);
    assert_eq!(f.selection(), (0, 3));
    f.chord(&[ControlLeft, ShiftLeft], ArrowUp);
    assert_eq!(f.selection(), (0, 0));
}

#[test]
fn paragraph_moves_or_caret_location_stop_at_the_base_on_mac() {
    use LogicalKey::{AltLeft, ArrowDown, ArrowUp, ShiftLeft};
    let mut f = Field::new(super::editable::MAC, 300.0, "ab\ncd\nef", |e| e.multiline(None));
    f.set_selection(4, 4);
    f.chord(&[AltLeft, ShiftLeft], ArrowUp);
    assert_eq!(f.selection(), (4, 3));
    f.chord(&[AltLeft, ShiftLeft], ArrowUp);
    assert_eq!(f.selection(), (4, 0));
    f.chord(&[AltLeft, ShiftLeft], ArrowDown);
    assert_eq!(f.selection(), (4, 2));
    f.chord(&[AltLeft, ShiftLeft], ArrowDown);
    assert_eq!(f.selection(), (4, 4), "crossing the base collapses there");
}

#[test]
fn read_only_reaches_the_render_object_and_the_editor() {
    let mut f = Field::new(LINUX, 300.0, "fixed", |e| e.read_only(true));
    assert!(f.render().is_read_only());
    let h = handle(&f);
    h.paste(&mut EventCx::new(f.t.owner_mut()));
    h.cut_selection(&mut EventCx::new(f.t.owner_mut()));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "fixed");
    // Code still changes the controller.
    f.c.set_text(&mut f.t, "changed");
    f.t.pump().unwrap();
    assert_eq!(f.text(), "changed");
}

/// A field 300 wide under 10, 20 of padding, and a follower on `link`
/// (when given) whose 4 x 4 child is keyed `follower`.
fn padded_app(c: TextEditingController, link: Option<LayerLink>) -> Widget {
    let field =
        DefaultTargetPlatform::new(
            LINUX,
            DefaultKeyboardActions::new(Align::new(Alignment::TOP_LEFT).child(
                Padding::new(EdgeInsets::ltrb(10.0, 20.0, 0.0, 0.0)).child(
                    SizedBox::from_options(Some(300.0), None).child(EditableText::new().controller(c)),
                ),
            )),
        )
        .into_widget();
    let follower = match link {
        Some(link) => CompositedTransformFollower::new(link)
            .child(
                SizedBox::from_options(Some(4.0), Some(4.0))
                    .child(SizedBox::shrink())
                    .into_widget()
                    .with_key(Key::value("follower")),
            )
            .into_widget(),
        None => SizedBox::shrink().into_widget(),
    };
    Stack::new([field, follower]).into_widget()
}

#[test]
fn handle_layer_links_and_global_endpoints_follow_the_selection() {
    let mut t = WidgetTester::new();
    let c = TextEditingController::new(&mut t, "hello world");
    t.pump_widget(padded_app(c, None)).unwrap();
    let e = find_one::<EditableText>(&t);
    assert!(t.show_keyboard(e));
    t.pump().unwrap();
    c.set_selection(&mut t, TextSelection::new(0, 5));
    t.pump().unwrap();
    let h = StateHandle::<EditableTextState>::new(e);
    let start_link = h.start_handle_layer_link(&t).unwrap();
    let end_link = h.end_handle_layer_link(&t).unwrap();
    assert_ne!(start_link, end_link);

    let f = Field { t, c, e };
    let line = f.render().preferred_line_height();
    let points = h.selection_endpoints(&f.t);
    assert_eq!(points.len(), 2);
    assert!(close(points[0].point.dx, 10.0), "{points:?}");
    assert!(close(points[0].point.dy, 20.0 + line), "{points:?}");
    assert!(close(points[1].point.dx, 10.0 + width_of("hello")), "{points:?}");
    assert!(close(points[1].point.dy, 20.0 + line), "{points:?}");
    let Field { mut t, c, e } = f;

    // A follower on the end link sits at the end point.
    t.pump_widget(padded_app(c, Some(end_link))).unwrap();
    assert_eq!(find_one::<EditableText>(&t), e, "the field kept its element");
    let follower = t.find_by_key(&Key::value("follower"))[0];
    let rect = t.global_rect(follower).unwrap();
    assert!(close(rect.left, points[1].point.dx), "{rect:?}");
    assert!(close(rect.top, points[1].point.dy), "{rect:?}");
    assert!(close(rect.width(), 4.0));

    // Moving the selection moves the target after the next frame.
    c.set_selection(&mut t, TextSelection::new(0, 11));
    t.pump().unwrap();
    let rect = t.global_rect(follower).unwrap();
    assert!(close(rect.left, 10.0 + width_of("hello world")), "{rect:?}");

    // A caret: one endpoint, and both links at it.
    c.set_selection(&mut t, TextSelection::collapsed(6));
    t.pump().unwrap();
    let points = h.selection_endpoints(&t);
    assert_eq!(points.len(), 1);
    assert!(close(points[0].point.dx, 10.0 + width_of("hello ")), "{points:?}");
    let rect = t.global_rect(follower).unwrap();
    assert!(close(rect.left, points[0].point.dx), "{rect:?}");
}

#[test]
fn handle_drags_move_the_base_or_the_extent() {
    let mut f = Field::new(LINUX, 300.0, "hello world", |e| e);
    let h = handle(&f);
    f.set_selection(0, 5);
    let to = f.point_at(11, 0.0);
    assert!(h.move_selection_extent_to(&mut EventCx::new(f.t.owner_mut()), to));
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (0, 11));
    assert_eq!(
        h.selection_changed_cause(&f.t),
        Some(crate::SelectionChangedCause::Drag)
    );
    let to = f.point_at(6, 0.0);
    assert!(h.move_selection_base_to(&mut EventCx::new(f.t.owner_mut()), to));
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (6, 11));
    // The same place again changes nothing.
    assert!(!h.move_selection_base_to(&mut EventCx::new(f.t.owner_mut()), to));
}

#[test]
fn clipboard_select_all_and_bring_into_view_entry_points() {
    let mut f = Field::new(LINUX, 60.0, "a long line of text", |e| e);
    let h = handle(&f);
    h.select_all(
        &mut EventCx::new(f.t.owner_mut()),
        crate::SelectionChangedCause::Toolbar,
    );
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (0, 19));
    assert_eq!(
        h.selection_changed_cause(&f.t),
        Some(crate::SelectionChangedCause::Toolbar)
    );
    h.copy_selection(&mut EventCx::new(f.t.owner_mut()));
    assert_eq!(
        f.t.clipboard().get_text().unwrap().as_deref(),
        Some("a long line of text")
    );
    h.cut_selection(&mut EventCx::new(f.t.owner_mut()));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "");
    h.paste(&mut EventCx::new(f.t.owner_mut()));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "a long line of text");
    // The caret is at the end, scrolled into view; bring the start back.
    let scrolled = f.render().effective_scroll_offset();
    assert!(scrolled > 0.0, "{scrolled}");
    h.bring_into_view(f.t.owner_mut(), TextPosition::new(0));
    assert!(close(f.render().effective_scroll_offset(), 0.0));
}

#[test]
fn context_menu_requests_report_the_global_anchor() {
    let log: Rc<RefCell<Vec<Offset>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let mut f = Field::new(LINUX, 300.0, "hello world", move |e| {
        e.on_context_menu_request(move |_, at| sink.borrow_mut().push(at))
    });
    // A right click outside the selection moves the caret there.
    f.set_selection(0, 5);
    let at = f.point_at(8, 0.0);
    let mut g =
        f.t.start_gesture_with(at, PointerDeviceKind::Mouse, PointerButtons::SECONDARY);
    g.up(&mut f.t);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (8, 8));
    assert_eq!(*log.borrow(), [at]);
    // Inside the selection it keeps the selection.
    f.set_selection(0, 5);
    let inside = f.point_at(2, 0.0);
    let mut g =
        f.t.start_gesture_with(inside, PointerDeviceKind::Mouse, PointerButtons::SECONDARY);
    g.up(&mut f.t);
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (0, 5));
    assert_eq!(*log.borrow(), [at, inside]);
    // A touch long press selects the word and reports where it ended.
    let word = f.point_at(7, 0.0);
    f.t.long_press_at(word).unwrap();
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (6, 11));
    assert_eq!(log.borrow().len(), 3);
    assert_eq!(log.borrow()[2], word);
}

#[test]
fn the_wheel_scrolls_a_multiline_field_within_its_extent() {
    let mut f = Field::new(LINUX, 200.0, "1\n2\n3\n4\n5\n6", |e| e.multiline(Some(2)));
    let max = f.render().max_scroll_extent();
    let line = f.render().preferred_line_height();
    assert!(close(max, 4.0 * line), "{max} vs {line}");
    let center = f.t.center(f.e).unwrap();
    // The caret started at the end, so the text is scrolled to the bottom.
    assert!(close(f.render().effective_scroll_offset(), max));
    f.t.scroll_wheel_at(center, Offset::new(0.0, -1000.0));
    f.t.pump().unwrap();
    assert!(close(f.render().effective_scroll_offset(), 0.0));
    f.t.scroll_wheel_at(center, Offset::new(0.0, 10.0));
    f.t.pump().unwrap();
    assert!(close(f.render().effective_scroll_offset(), 10.0));
    f.t.scroll_wheel_at(center, Offset::new(0.0, 1000.0));
    f.t.pump().unwrap();
    assert!(close(f.render().effective_scroll_offset(), max));

    // A single line field leaves the wheel alone.
    let mut g = Field::new(LINUX, 40.0, "a long single line", |e| e);
    let before = g.render().effective_scroll_offset();
    let center = g.t.center(g.e).unwrap();
    g.t.scroll_wheel_at(center, Offset::new(0.0, -50.0));
    g.t.pump().unwrap();
    assert!(close(g.render().effective_scroll_offset(), before));
}

#[test]
fn semantics_set_selection_and_set_text_carry_their_arguments() {
    let mut f = Field::new(LINUX, 300.0, "hello", |e| e);
    let find = |t: &mut WidgetTester| {
        let sem = t.semantics();
        let node = sem
            .tree()
            .descendants(sem.root().unwrap())
            .filter_map(|id| sem.tree().get(id))
            .find(|n| n.flags().contains(SemanticsFlag::IsTextField))
            .unwrap();
        (node.id(), node.config().text_selection, node.actions())
    };
    let (id, selection, actions) = find(&mut f.t);
    assert_eq!(
        selection,
        Some(molt_semantics::TextSelection { base: 5, extent: 5 })
    );
    assert!(actions.contains(molt_semantics::SemanticsAction::SetSelection));
    assert!(actions.contains(molt_semantics::SemanticsAction::SetText));
    let args = ActionArgs::SetSelection(molt_semantics::TextSelection { base: 1, extent: 3 });
    assert!(f.t.perform_semantics_action_with_args(id, molt_semantics::SemanticsAction::SetSelection, args));
    f.t.pump().unwrap();
    assert_eq!(f.selection(), (1, 3));
    let (id, selection, _) = find(&mut f.t);
    assert_eq!(
        selection,
        Some(molt_semantics::TextSelection { base: 1, extent: 3 })
    );
    let args = ActionArgs::SetText("new text".into());
    assert!(f.t.perform_semantics_action_with_args(id, molt_semantics::SemanticsAction::SetText, args));
    f.t.pump().unwrap();
    assert_eq!(f.text(), "new text");
    assert_eq!(f.selection(), (8, 8));

    // A read only field offers no SetText.
    let mut r = Field::new(LINUX, 300.0, "fixed", |e| e.read_only(true));
    let (_, _, actions) = find(&mut r.t);
    assert!(!actions.contains(molt_semantics::SemanticsAction::SetText));
    assert!(actions.contains(molt_semantics::SemanticsAction::SetSelection));
}

#[test]
fn handle_of_finds_the_field_from_a_global_key() {
    let mut t = WidgetTester::new();
    let key = crate::GlobalKey::new();
    t.pump_widget(EditableText::new().into_widget().with_key(key))
        .unwrap();
    let h = EditableTextState::handle_of(&t, &key).unwrap();
    assert_eq!(h.element(), find_one::<EditableText>(&t));
}
