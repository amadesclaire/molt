//! Pointer gestures of an editable field. Flutter's
//! `TextSelectionGestureDetectorBuilder` behavior, without handles,
//! toolbar or magnifier.
//!
//! - Mouse (handled on pointer down, as Flutter desktop does): one click
//!   puts the caret exactly at the clicked glyph boundary, a double click
//!   selects the word, a triple click selects the line (Linux, as GTK) or
//!   the paragraph (other platforms); shift+click extends the selection
//!   from its base. Dragging with the button down extends by character, or
//!   by word after a double click, or by line after a triple click.
//! - Touch: a tap puts the caret at the edge of the tapped word (Flutter's
//!   `selectWordEdge`, as on iOS), a double tap selects the word, a triple
//!   tap the line or paragraph; a long press selects the word and dragging
//!   it extends by words. A touch drag does not select (it scrolls an
//!   enclosing scrollable).
//!
//! Consecutive taps count when each comes within [`TAP_COUNT_TIMEOUT`] of
//! the last and within [`TAP_COUNT_SLOP`] of the first.

use std::time::Duration;

use molt_core::Offset;
use molt_gestures::{
    GestureEvent, LongPressGestureRecognizer, PointerDeviceKind, PointerEvent, PointerId,
    TapGestureRecognizer,
};
use molt_render::RenderId;
use molt_text::{
    RenderEditable, TextPosition, TextSelection, hard_line_end, hard_line_start, word_segment_at,
};

use crate::context::{EventCx, StateHandle};
use crate::editable_text::{
    EditableText, EditableTextState, Editing, SelectionChangedCause, edit, field_ref,
};
use crate::gesture_detector::{RawGestureDetector, RecognizerFactory};
use crate::listener::{Listener, MouseRegion};
use crate::platform::TargetPlatform;
use crate::widget::{IntoWidget, Widget};

/// How far apart, in time, taps still count as one multi-tap. Flutter's
/// `kDoubleTapTimeout`.
pub const TAP_COUNT_TIMEOUT: Duration = Duration::from_millis(300);

/// How far apart, in logical pixels, taps still count as one multi-tap.
/// Flutter's `kDoubleTapSlop`.
pub const TAP_COUNT_SLOP: f64 = 100.0;

/// What a drag extends the selection by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DragUnit {
    #[default]
    Character,
    Word,
    Line,
}

/// Tap counting and the selection drag in progress.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PointerTracking {
    count: u32,
    last_time: Option<Duration>,
    first_position: Offset,
    /// The mouse pointer dragging a selection, the unit, and the range the
    /// drag started from (base end kept).
    drag: Option<(PointerId, DragUnit, usize, usize)>,
    /// The text offset where a long press started.
    long_press_origin: Option<usize>,
}

impl PointerTracking {
    /// Counts a tap at `position` and `time`, returning 1 for a single tap,
    /// 2 for a double tap and so on.
    fn count(&mut self, position: Offset, time: Duration) -> u32 {
        let consecutive = self
            .last_time
            .is_some_and(|last| time.saturating_sub(last) <= TAP_COUNT_TIMEOUT)
            && (position - self.first_position).distance() <= TAP_COUNT_SLOP;
        if consecutive {
            self.count += 1;
        } else {
            self.count = 1;
            self.first_position = position;
        }
        self.last_time = Some(time);
        self.count
    }
}

/// Wraps the field's render object widget in its pointer handling: the
/// I-beam cursor, mouse selection on raw pointer events, and tap and long
/// press recognizers for touch.
pub(crate) fn wrap_gestures(
    handle: StateHandle<EditableTextState>,
    widget: &EditableText,
    leaf: Widget,
) -> Widget {
    let mouse = MouseRegion::new().cursor(widget.mouse_cursor).child(leaf);
    if !widget.enabled {
        return mouse.into_widget();
    }
    let mouse = Listener::new()
        .on_pointer_signal(move |cx, event| crate::editable_text_hooks::wheel_scroll(cx, handle, event))
        .child(mouse);
    let touch_devices = || {
        Some(vec![
            PointerDeviceKind::Touch,
            PointerDeviceKind::Stylus,
            PointerDeviceKind::InvertedStylus,
            PointerDeviceKind::Unknown,
        ])
    };
    let tap = RecognizerFactory::new(
        TapGestureRecognizer::new,
        move |r: &mut TapGestureRecognizer| r.settings.supported_devices = touch_devices(),
        move |cx, event| match event {
            GestureEvent::TapUp { details, .. } => {
                touch_tap(cx, handle, details.global_position);
                true
            }
            _ => false,
        },
    );
    let long_press = RecognizerFactory::new(
        LongPressGestureRecognizer::new,
        move |r: &mut LongPressGestureRecognizer| r.settings.supported_devices = touch_devices(),
        move |cx, event| match event {
            GestureEvent::LongPressStart { details, .. } => {
                long_press(cx, handle, details.global_position, true);
                true
            }
            GestureEvent::LongPressMoveUpdate { details, .. } => {
                long_press(cx, handle, details.global_position, false);
                true
            }
            GestureEvent::LongPressEnd { details, .. } => {
                crate::editable_text_hooks::request_context_menu(cx, handle, details.global_position);
                true
            }
            _ => false,
        },
    );
    let detector = RawGestureDetector::new()
        .recognizer(tap)
        .recognizer(long_press)
        .child(mouse);
    Listener::new()
        .on_pointer_down(move |cx, event| mouse_down(cx, handle, event))
        .on_pointer_move(move |cx, event| mouse_move(cx, handle, event))
        .on_pointer_up(move |cx, event| mouse_up(cx, handle, event))
        .on_pointer_cancel(move |cx, event| mouse_up(cx, handle, event))
        .child(detector)
        .into_widget()
}

/// The text position under a global point, and the render object.
fn position_at(cx: &EventCx<'_>, id: RenderId, global: Offset) -> Option<TextPosition> {
    let tree = &cx.owner().render;
    let local = crate::geometry::local_to_global(tree, id, true)
        .inverse()?
        .transform_point(global);
    tree.object::<RenderEditable>(id)
        .map(|r| r.position_for_point(local))
}

fn request_focus(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>) {
    if let Some(focus) = field_ref(cx.owner(), handle).and_then(|f| f.focus)
        && !focus.has_focus(cx)
    {
        focus.request_focus(cx);
    }
}

fn platform_of(cx: &EventCx<'_>, handle: StateHandle<EditableTextState>) -> TargetPlatform {
    let owner = cx.owner();
    let mut current = Some(handle.element());
    while let Some(e) = current {
        if let Some(p) = owner
            .widget(e)
            .and_then(|w| w.downcast_ref::<crate::platform::DefaultTargetPlatform>())
        {
            return p.platform;
        }
        current = owner.parent(e);
    }
    TargetPlatform::host()
}

/// The range a multi-tap of `count` selects around `offset`, and the drag
/// unit that follows it.
fn tap_range(
    e: &Editing<'_>,
    platform: TargetPlatform,
    count: u32,
    offset: usize,
) -> (usize, usize, DragUnit) {
    let text = &e.editor.value.text;
    match count {
        1 => (offset, offset, DragUnit::Character),
        2 => {
            let word = word_range(text, e.editor.obscured, offset);
            (word.0, word.1, DragUnit::Word)
        }
        _ => {
            let (start, end) = line_range(e, platform, offset);
            (start, end, DragUnit::Line)
        }
    }
}

fn word_range(text: &str, obscured: bool, offset: usize) -> (usize, usize) {
    if obscured {
        return (0, text.len());
    }
    let word = word_segment_at(text, offset);
    (word.start, word.end)
}

/// The visual line (Linux) or the paragraph (elsewhere) holding `offset`.
fn line_range(e: &Editing<'_>, platform: TargetPlatform, offset: usize) -> (usize, usize) {
    let text = &e.editor.value.text;
    if platform == TargetPlatform::Linux {
        let mut editor = e.editor.clone();
        editor.select_line_at(e.render, offset);
        (editor.value.selection.start(), editor.value.selection.end())
    } else {
        (hard_line_start(text, offset), hard_line_end(text, offset))
    }
}

/// Selects from the anchor range `(start, end)` to the unit around
/// `offset`, keeping the far end of the anchor as base.
fn extend_by_unit(
    e: &mut Editing<'_>,
    platform: TargetPlatform,
    unit: DragUnit,
    anchor: (usize, usize),
    offset: usize,
) {
    let (start, end) = match unit {
        DragUnit::Character => (offset, offset),
        DragUnit::Word => word_range(&e.editor.value.text, e.editor.obscured, offset),
        DragUnit::Line => line_range(e, platform, offset),
    };
    let selection = if unit == DragUnit::Character {
        TextSelection::new(anchor.0, offset)
    } else if start < anchor.0 {
        TextSelection::new(anchor.1, start)
    } else {
        TextSelection::new(anchor.0, end.max(anchor.1))
    };
    e.editor.set_selection(selection);
}

fn mouse_down(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, event: &PointerEvent) {
    if event.device != PointerDeviceKind::Mouse {
        return;
    }
    if event.buttons.contains(molt_gestures::PointerButtons::SECONDARY) {
        crate::editable_text_hooks::secondary_click(cx, handle, event.position);
        return;
    }
    if !event.buttons.contains(molt_gestures::PointerButtons::PRIMARY) {
        return;
    }
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    request_focus(cx, handle);
    if !field.widget.enable_interactive_selection {
        return;
    }
    let Some(id) = field.render else {
        return;
    };
    let Some(position) = position_at(cx, id, event.position) else {
        return;
    };
    let platform = platform_of(cx, handle);
    let held = cx.owner().hardware_keyboard().modifiers();
    let count = cx
        .owner_mut()
        .with_state_mut::<EditableTextState, _>(handle.element(), |s| {
            s.pointer.count(event.position, event.time_stamp)
        })
        .unwrap_or(1);
    let mut drag = None;
    let cause = if count == 2 {
        SelectionChangedCause::DoubleTap
    } else {
        SelectionChangedCause::Tap
    };
    edit(cx, handle, Some(cause), false, |e| {
        if held.shift() && count == 1 {
            let base = e.editor.value.selection.base;
            e.editor
                .set_selection(TextSelection::new(base, position.offset).with_affinity(position.affinity));
            drag = Some((DragUnit::Character, base, base));
            return;
        }
        let (start, end, unit) = tap_range(e, platform, count, position.offset);
        let selection = if unit == DragUnit::Character {
            TextSelection::from_position(position)
        } else {
            TextSelection::new(start, end)
        };
        e.editor.set_selection(selection);
        drag = Some((unit, start, end));
    });
    if let Some((unit, start, end)) = drag {
        cx.owner_mut()
            .with_state_mut::<EditableTextState, _>(handle.element(), |s| {
                s.pointer.drag = Some((event.pointer, unit, start, end));
            });
    }
}

fn mouse_move(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, event: &PointerEvent) {
    let drag = cx
        .owner()
        .with_state::<EditableTextState, _>(handle.element(), |s| s.pointer.drag)
        .flatten();
    let Some((pointer, unit, start, end)) = drag else {
        return;
    };
    if pointer != event.pointer {
        return;
    }
    let Some(id) = field_ref(cx.owner(), handle).and_then(|f| f.render) else {
        return;
    };
    let Some(position) = position_at(cx, id, event.position) else {
        return;
    };
    let platform = platform_of(cx, handle);
    edit(cx, handle, Some(SelectionChangedCause::Drag), false, |e| {
        extend_by_unit(e, platform, unit, (start, end), position.offset);
    });
}

fn mouse_up(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, event: &PointerEvent) {
    cx.owner_mut()
        .with_state_mut::<EditableTextState, _>(handle.element(), |s| {
            if s.pointer.drag.is_some_and(|d| d.0 == event.pointer) {
                s.pointer.drag = None;
            }
        });
}

/// A touch tap (on up): word edge, word or line by tap count.
fn touch_tap(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, global: Offset) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    request_focus(cx, handle);
    let Some(id) = field.render.filter(|_| field.widget.enable_interactive_selection) else {
        return;
    };
    let Some(position) = position_at(cx, id, global) else {
        return;
    };
    let platform = platform_of(cx, handle);
    let now = cx.owner().gesture_system().now();
    let count = cx
        .owner_mut()
        .with_state_mut::<EditableTextState, _>(handle.element(), |s| s.pointer.count(global, now))
        .unwrap_or(1);
    let cause = if count == 2 {
        SelectionChangedCause::DoubleTap
    } else {
        SelectionChangedCause::Tap
    };
    edit(cx, handle, Some(cause), false, |e| {
        if count == 1 {
            let caret = word_edge(&e.editor.value.text, e.editor.obscured, position);
            e.editor.set_selection(caret);
        } else {
            let (start, end, _) = tap_range(e, platform, count, position.offset);
            e.editor.set_selection(TextSelection::new(start, end));
        }
    });
}

/// Flutter's `selectWordEdge`: a caret at the start of the word under
/// `position` when the position is at most one character into it, at its
/// end otherwise. Outside words (spaces, punctuation), the position itself.
pub(crate) fn word_edge(text: &str, obscured: bool, position: TextPosition) -> TextSelection {
    if obscured {
        return TextSelection::from_position(position);
    }
    let word = word_segment_at(text, position.offset);
    let is_word = text
        .get(word.start..word.end)
        .is_some_and(|w| w.chars().any(char::is_alphanumeric));
    if !is_word || position.offset == word.start || position.offset >= word.end {
        return TextSelection::from_position(position);
    }
    let first = text[word.start..].chars().next().map_or(1, char::len_utf8);
    if position.offset - word.start <= first {
        TextSelection::collapsed(word.start)
    } else {
        TextSelection::from_position(TextPosition::upstream(word.end))
    }
}

/// A touch long press: selects the word, and the words up to the pointer
/// while it moves.
fn long_press(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, global: Offset, start: bool) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    if start {
        request_focus(cx, handle);
    }
    let Some(id) = field.render.filter(|_| field.widget.enable_interactive_selection) else {
        return;
    };
    let Some(position) = position_at(cx, id, global) else {
        return;
    };
    let element = handle.element();
    let origin = cx
        .owner_mut()
        .with_state_mut::<EditableTextState, _>(element, |s| {
            if start {
                s.pointer.long_press_origin = Some(position.offset);
            }
            s.pointer.long_press_origin
        });
    let origin = origin.flatten().unwrap_or(position.offset);
    let platform = platform_of(cx, handle);
    edit(cx, handle, Some(SelectionChangedCause::LongPress), false, |e| {
        let anchor = word_range(&e.editor.value.text, e.editor.obscured, origin);
        extend_by_unit(e, platform, DragUnit::Word, anchor, position.offset);
    });
}
