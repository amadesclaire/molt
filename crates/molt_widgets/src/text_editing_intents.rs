//! Editing intents and the default editing shortcuts. Flutter's
//! `text_editing_intents.dart` and `default_text_editing_shortcuts.dart`.
//!
//! [`DefaultTextEditingShortcuts`] maps keys to the intents for the
//! [`TargetPlatform`]: control-based on Linux, Windows, Android and
//! Fuchsia, meta/option-based on macOS and iOS. An [`EditableText`]
//! installs these shortcuts around itself (so they apply only while it is
//! focused) and binds every intent to an action on its controller.
//!
//! [`EditableText`]: crate::EditableText

use molt_core::Size;
use molt_text::{
    RenderEditable, TextPosition, TextSelection, hard_line_end, hard_line_start, next_grapheme_boundary,
    previous_grapheme_boundary,
};

use crate::actions::{Actions, CallbackAction, Intent, Shortcuts, SingleActivator};
use crate::clipboard::clipboard_of;
use crate::context::{BuildCx, EventCx, StateHandle};
use crate::editable_text::{
    EditableText, EditableTextState, Editing, SelectionChangedCause, edit, field_ref,
};
use crate::keyboard::LogicalKey;
use crate::platform::TargetPlatform;
use crate::widget::{IntoWidget, StatelessWidget, Widget};

macro_rules! intents {
    ($($(#[$doc:meta])* $name:ident { $($(#[$fdoc:meta])* $field:ident: $ty:ty),* $(,)? })*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
            pub struct $name {
                $($(#[$fdoc])* pub $field: $ty,)*
            }

            impl Intent for $name {}
        )*
    };
}

intents! {
    /// Deletes the selection, or one grapheme cluster before or after the
    /// caret.
    DeleteCharacterIntent {
        /// Toward the end of the text.
        forward: bool,
    }
    /// Deletes the selection, or to the next word boundary.
    DeleteToNextWordBoundaryIntent {
        /// Toward the end of the text.
        forward: bool,
    }
    /// Deletes the selection, or to the line break.
    DeleteToLineBreakIntent {
        /// Toward the end of the text.
        forward: bool,
    }
    /// Moves the caret, or extends the selection, by one grapheme cluster.
    /// With `collapse_selection`, a selection collapses to its edge instead.
    ExtendSelectionByCharacterIntent {
        /// Right (in the reading direction).
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Moves or extends to the next word boundary.
    ExtendSelectionToNextWordBoundaryIntent {
        /// Toward the end.
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Extends to the next word boundary, collapsing to the base instead
    /// when the extent would cross it (macOS shift+option+arrow).
    ExtendSelectionToNextWordBoundaryOrCaretLocationIntent {
        /// Toward the end.
        forward: bool,
    }
    /// Moves or extends to the start or end of the line.
    ExtendSelectionToLineBreakIntent {
        /// Toward the end.
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Grows the selection to the line break, keeping its other end (macOS
    /// shift+command+arrow).
    ExpandSelectionToLineBreakIntent {
        /// Toward the end.
        forward: bool,
    }
    /// Moves or extends to the line above or below.
    ExtendSelectionVerticallyToAdjacentLineIntent {
        /// Down.
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Moves or extends by a page (the field's height).
    ExtendSelectionVerticallyToAdjacentPageIntent {
        /// Down.
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Moves or extends to the start or end of the paragraph.
    ExtendSelectionToNextParagraphBoundaryIntent {
        /// Toward the end.
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Extends to the paragraph boundary, collapsing to the base instead
    /// when the extent would cross it.
    ExtendSelectionToNextParagraphBoundaryOrCaretLocationIntent {
        /// Toward the end.
        forward: bool,
    }
    /// Moves or extends to the start or end of the text.
    ExtendSelectionToDocumentBoundaryIntent {
        /// Toward the end.
        forward: bool,
        /// Whether to move a caret rather than extend.
        collapse_selection: bool,
    }
    /// Grows the selection to the start or end of the text, keeping its
    /// other end.
    ExpandSelectionToDocumentBoundaryIntent {
        /// Toward the end.
        forward: bool,
    }
    /// Scrolls the field to its start or end without moving the caret
    /// (macOS Home and End).
    ScrollToDocumentBoundaryIntent {
        /// Toward the end.
        forward: bool,
    }
    /// Selects all the text.
    SelectAllTextIntent {}
    /// Copies the selection, or cuts it with `cut`.
    CopySelectionTextIntent {
        /// Whether to remove the copied text.
        cut: bool,
    }
    /// Replaces the selection with the clipboard's text.
    PasteTextIntent {}
    /// Undoes the last change.
    UndoTextIntent {}
    /// Redoes the last undone change.
    RedoTextIntent {}
    /// Swaps the grapheme clusters around the caret (macOS control+T).
    TransposeCharactersIntent {}
    /// Swallows a key so ancestors do not act on it.
    DoNothingAndStopPropagationTextIntent {}
}

impl CopySelectionTextIntent {
    /// Copy.
    pub const COPY: Self = Self { cut: false };
    /// Cut.
    pub const CUT: Self = Self { cut: true };
}

fn key(k: LogicalKey) -> SingleActivator {
    SingleActivator::new(k)
}

fn ch(c: &str) -> SingleActivator {
    SingleActivator::new(LogicalKey::character(c))
}

/// Bindings every platform shares: deleting by character, moving and
/// extending by character and line, and paging.
fn common(s: Shortcuts) -> Shortcuts {
    use LogicalKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, PageDown, PageUp};
    let mut s = s;
    for forward in [false, true] {
        let del = if forward { Delete } else { Backspace };
        let (horizontal, vertical, page) = if forward {
            (ArrowRight, ArrowDown, PageDown)
        } else {
            (ArrowLeft, ArrowUp, PageUp)
        };
        s = s
            .bind(key(del.clone()), DeleteCharacterIntent { forward })
            .bind(key(del).shift(), DeleteCharacterIntent { forward });
        for collapse_selection in [true, false] {
            let with = |a: SingleActivator| if collapse_selection { a } else { a.shift() };
            s = s
                .bind(
                    with(key(horizontal.clone())),
                    ExtendSelectionByCharacterIntent {
                        forward,
                        collapse_selection,
                    },
                )
                .bind(
                    with(key(vertical.clone())),
                    ExtendSelectionVerticallyToAdjacentLineIntent {
                        forward,
                        collapse_selection,
                    },
                )
                .bind(
                    with(key(page.clone())),
                    ExtendSelectionVerticallyToAdjacentPageIntent {
                        forward,
                        collapse_selection,
                    },
                );
        }
    }
    s
}

/// Linux, Windows, Android and Fuchsia: control for words and commands,
/// alt for lines and the document, Home and End for lines.
fn non_apple(s: Shortcuts) -> Shortcuts {
    use LogicalKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, End, Home};
    let mut s = common(s);
    for forward in [false, true] {
        let del = if forward { Delete } else { Backspace };
        let (horizontal, vertical, home) = if forward {
            (ArrowRight, ArrowDown, End)
        } else {
            (ArrowLeft, ArrowUp, Home)
        };
        s = s
            .bind(
                key(del.clone()).control(),
                DeleteToNextWordBoundaryIntent { forward },
            )
            .bind(key(del).alt(), DeleteToLineBreakIntent { forward })
            .bind(
                key(vertical.clone()).control().shift(),
                ExtendSelectionToNextParagraphBoundaryIntent {
                    forward,
                    collapse_selection: false,
                },
            );
        for collapse_selection in [true, false] {
            let with = |a: SingleActivator| if collapse_selection { a } else { a.shift() };
            s = s
                .bind(
                    with(key(horizontal.clone()).alt()),
                    ExtendSelectionToLineBreakIntent {
                        forward,
                        collapse_selection,
                    },
                )
                .bind(
                    with(key(vertical.clone()).alt()),
                    ExtendSelectionToDocumentBoundaryIntent {
                        forward,
                        collapse_selection,
                    },
                )
                .bind(
                    with(key(horizontal.clone()).control()),
                    ExtendSelectionToNextWordBoundaryIntent {
                        forward,
                        collapse_selection,
                    },
                )
                .bind(
                    with(key(home.clone())),
                    ExtendSelectionToLineBreakIntent {
                        forward,
                        collapse_selection,
                    },
                )
                .bind(
                    with(key(home.clone()).control()),
                    ExtendSelectionToDocumentBoundaryIntent {
                        forward,
                        collapse_selection,
                    },
                );
        }
    }
    s.bind(ch("x").control(), CopySelectionTextIntent::CUT)
        .bind(ch("c").control(), CopySelectionTextIntent::COPY)
        .bind(ch("v").control(), PasteTextIntent {})
        .bind(ch("a").control(), SelectAllTextIntent {})
        .bind(ch("z").control(), UndoTextIntent {})
        .bind(ch("z").control().shift(), RedoTextIntent {})
}

/// macOS and iOS: option for words, command for lines, the document and
/// commands; Home and End scroll.
fn apple(s: Shortcuts) -> Shortcuts {
    use LogicalKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, End, Home};
    let mut s = common(s);
    for forward in [false, true] {
        let del = if forward { Delete } else { Backspace };
        let (horizontal, vertical, home) = if forward {
            (ArrowRight, ArrowDown, End)
        } else {
            (ArrowLeft, ArrowUp, Home)
        };
        s = s
            .bind(key(del.clone()).alt(), DeleteToNextWordBoundaryIntent { forward })
            .bind(key(del).meta(), DeleteToLineBreakIntent { forward })
            .bind(
                key(horizontal.clone()).alt(),
                ExtendSelectionToNextWordBoundaryIntent {
                    forward,
                    collapse_selection: true,
                },
            )
            .bind(
                key(horizontal.clone()).alt().shift(),
                ExtendSelectionToNextWordBoundaryOrCaretLocationIntent { forward },
            )
            .bind(
                key(vertical.clone()).alt(),
                ExtendSelectionToLineBreakIntent {
                    forward,
                    collapse_selection: true,
                },
            )
            .bind(
                key(vertical.clone()).alt().shift(),
                ExtendSelectionToNextParagraphBoundaryOrCaretLocationIntent { forward },
            )
            .bind(
                key(horizontal.clone()).meta(),
                ExtendSelectionToLineBreakIntent {
                    forward,
                    collapse_selection: true,
                },
            )
            .bind(
                key(horizontal).meta().shift(),
                ExpandSelectionToLineBreakIntent { forward },
            )
            .bind(
                key(vertical.clone()).meta(),
                ExtendSelectionToDocumentBoundaryIntent {
                    forward,
                    collapse_selection: true,
                },
            )
            .bind(
                key(vertical).meta().shift(),
                ExpandSelectionToDocumentBoundaryIntent { forward },
            )
            .bind(key(home.clone()), ScrollToDocumentBoundaryIntent { forward })
            .bind(
                key(home).shift(),
                ExpandSelectionToDocumentBoundaryIntent { forward },
            );
    }
    s.bind(ch("t").control(), TransposeCharactersIntent {})
        .bind(ch("x").meta(), CopySelectionTextIntent::CUT)
        .bind(ch("c").meta(), CopySelectionTextIntent::COPY)
        .bind(ch("v").meta(), PasteTextIntent {})
        .bind(ch("a").meta(), SelectAllTextIntent {})
        .bind(ch("z").meta(), UndoTextIntent {})
        .bind(ch("z").meta().shift(), RedoTextIntent {})
}

/// The default editing shortcuts for `platform` around `child`.
pub fn text_editing_shortcuts<M>(platform: TargetPlatform, child: impl IntoWidget<M>) -> Shortcuts {
    let s = Shortcuts::new(child).debug_label("DefaultTextEditingShortcuts");
    if platform.is_apple() {
        apple(s)
    } else {
        non_apple(s)
    }
}

/// The default editing shortcuts for the enclosing [`TargetPlatform`].
/// Flutter's `DefaultTextEditingShortcuts`. [`EditableText`] installs them
/// itself; use this to give the same keys to a custom editing widget.
///
/// [`EditableText`]: crate::EditableText
#[derive(Clone, Debug)]
pub struct DefaultTextEditingShortcuts {
    /// The subtree.
    pub child: Widget,
}

impl DefaultTextEditingShortcuts {
    /// The shortcuts around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
        }
    }
}

impl StatelessWidget for DefaultTextEditingShortcuts {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        text_editing_shortcuts(TargetPlatform::of(cx), self.child.clone()).into_widget()
    }
}

// ---------------------------------------------------------------------------
// Actions.

type Handle = StateHandle<EditableTextState>;

/// Collapses a selection to its start (backward) or end (forward) when
/// `collapse` is set, before a move that should start from that edge.
fn collapse_toward(e: &mut Editing<'_>, forward: bool, collapse: bool) {
    let selection = e.editor.value.selection;
    if collapse && !selection.is_collapsed() {
        let edge = if forward {
            selection.end()
        } else {
            selection.start()
        };
        e.editor.set_selection(TextSelection::collapsed(edge));
    }
}

/// Moves the extent to `target` keeping the base, or collapses at the base
/// when the move would cross it.
fn extend_or_stop_at_base(e: &mut Editing<'_>, target: usize) {
    let selection = e.editor.value.selection;
    let (base, extent) = (selection.base, selection.extent);
    let crosses = (extent > base && target < base) || (extent < base && target > base);
    let next = if crosses {
        TextSelection::collapsed(base)
    } else {
        TextSelection::new(base, target)
    };
    e.editor.set_selection(next);
}

fn paragraph_target(text: &str, extent: usize, forward: bool) -> usize {
    if forward {
        let end = hard_line_end(text, extent);
        if end == extent && extent < text.len() {
            hard_line_end(text, next_grapheme_boundary(text, extent))
        } else {
            end
        }
    } else {
        let start = hard_line_start(text, extent);
        if start == extent && extent > 0 {
            hard_line_start(text, previous_grapheme_boundary(text, extent))
        } else {
            start
        }
    }
}

fn move_paragraph(e: &mut Editing<'_>, forward: bool, extend: bool) {
    let selection = e.editor.value.selection;
    let target = paragraph_target(&e.editor.value.text, selection.extent, forward);
    let next = if extend {
        TextSelection::new(selection.base, target)
    } else {
        TextSelection::collapsed(target)
    };
    e.editor.set_selection(next);
}

fn move_page(e: &mut Editing<'_>, forward: bool, extend: bool) {
    let render: &RenderEditable = e.render;
    let selection = e.editor.value.selection;
    let caret = render.caret_rect_for(selection.extent_position());
    let height = if e.size == Size::ZERO {
        render.preferred_line_height()
    } else {
        e.size.height
    };
    let dy = if forward { height } else { -height };
    let point = caret.center() + molt_core::Offset::new(0.0, dy);
    let target = if point.dy < 0.0 && !forward {
        TextPosition::new(0)
    } else if point.dy > render.content_size().height + render.paint_offset().dy && forward {
        TextPosition::new(e.editor.value.text.len())
    } else {
        render.position_for_point(point)
    };
    let next = if extend {
        selection.extend_to(target)
    } else {
        TextSelection::from_position(target)
    };
    e.editor.set_selection(next);
}

fn transpose(e: &mut Editing<'_>) {
    let selection = e.editor.value.selection;
    let text = e.editor.value.text.clone();
    if !selection.is_collapsed() || text.is_empty() || selection.extent == 0 {
        return;
    }
    let caret = if selection.extent >= text.len() {
        previous_grapheme_boundary(&text, text.len())
    } else {
        selection.extent
    };
    let before = previous_grapheme_boundary(&text, caret);
    let after = next_grapheme_boundary(&text, caret);
    if before == caret || after == caret {
        return;
    }
    let swapped = format!("{}{}", &text[caret..after], &text[before..caret]);
    e.editor.set_selection(TextSelection::new(before, after));
    e.editor.insert_text(&swapped);
}

/// Copies (or cuts) the selection to the clipboard. Refused when the field
/// is obscured, and cutting when it is read only.
pub(crate) fn copy_selection(cx: &mut EventCx<'_>, handle: Handle, cut: bool) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    if field.widget.obscure_text || (cut && field.widget.read_only) {
        return;
    }
    let value = field.controller.value(cx);
    if value.selection.is_collapsed() {
        return;
    }
    let text = value
        .selection
        .clamped(&value.text)
        .range()
        .text_inside(&value.text)
        .to_owned();
    if clipboard_of(cx).set_text(&text).is_err() {
        return;
    }
    if cut {
        edit(cx, handle, Some(SelectionChangedCause::Toolbar), true, |e| {
            e.editor.delete_selection();
        });
    }
}

/// Replaces the selection with the clipboard's text. Refused when read
/// only.
pub(crate) fn paste(cx: &mut EventCx<'_>, handle: Handle) {
    if field_ref(cx.owner(), handle).is_none_or(|f| f.widget.read_only) {
        return;
    }
    let Ok(Some(text)) = clipboard_of(cx).get_text() else {
        return;
    };
    edit(cx, handle, Some(SelectionChangedCause::Toolbar), true, |e| {
        e.editor.insert_text(&text);
    });
}

fn scroll_to_document_boundary(cx: &mut EventCx<'_>, handle: Handle, forward: bool) {
    let Some(id) = field_ref(cx.owner(), handle).and_then(|f| f.render) else {
        return;
    };
    let owner = cx.owner_mut();
    let target = owner
        .render
        .object::<RenderEditable>(id)
        .map(|r| if forward { r.max_scroll_extent() } else { 0.0 });
    if let Some(target) = target {
        RenderEditable::set_scroll_offset_in(&mut owner.render, id, target);
    }
}

/// Binds an intent to an editing operation run through [`edit`].
fn on_edit<I: Intent + Copy>(
    actions: Actions,
    handle: Handle,
    format: bool,
    op: impl Fn(&mut Editing<'_>, I) + 'static,
) -> Actions {
    actions.on(move |cx: &mut EventCx<'_>, intent: &I| {
        let intent = *intent;
        edit(cx, handle, Some(SelectionChangedCause::Keyboard), format, |e| {
            op(e, intent);
        });
    })
}

fn deleting_actions(a: Actions, handle: Handle, read_only: bool) -> Actions {
    if read_only {
        // Read only fields refuse the edits; the keys go on to ancestors.
        return a
            .action(CallbackAction::new(|_, _: &DeleteCharacterIntent| {}).enabled(false))
            .action(CallbackAction::new(|_, _: &DeleteToNextWordBoundaryIntent| {}).enabled(false))
            .action(CallbackAction::new(|_, _: &DeleteToLineBreakIntent| {}).enabled(false))
            .action(CallbackAction::new(|_, _: &TransposeCharactersIntent| {}).enabled(false));
    }
    let a = on_edit(a, handle, true, |e, i: DeleteCharacterIntent| {
        if i.forward {
            e.editor.delete_forward();
        } else {
            e.editor.delete_backward();
        }
    });
    let a = on_edit(a, handle, true, |e, i: DeleteToNextWordBoundaryIntent| {
        if i.forward {
            e.editor.delete_word_forward();
        } else {
            e.editor.delete_word_backward();
        }
    });
    let a = on_edit(a, handle, true, |e, i: DeleteToLineBreakIntent| {
        if i.forward {
            e.editor.delete_to_line_end(e.render);
        } else {
            e.editor.delete_to_line_start(e.render);
        }
    });
    on_edit(a, handle, true, |e, _: TransposeCharactersIntent| transpose(e))
}

fn moving_actions(a: Actions, handle: Handle) -> Actions {
    let a = on_edit(a, handle, false, |e, i: ExtendSelectionByCharacterIntent| match (
        i.forward,
        i.collapse_selection,
    ) {
        (true, collapse) => e.editor.move_right(e.render, !collapse),
        (false, collapse) => e.editor.move_left(e.render, !collapse),
    });
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionToNextWordBoundaryIntent| {
            collapse_toward(e, i.forward, i.collapse_selection);
            if i.forward {
                e.editor.move_word_forward(!i.collapse_selection);
            } else {
                e.editor.move_word_backward(!i.collapse_selection);
            }
        },
    );
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionToNextWordBoundaryOrCaretLocationIntent| {
            let mut probe = e.editor.clone();
            if i.forward {
                probe.move_word_forward(true);
            } else {
                probe.move_word_backward(true);
            }
            extend_or_stop_at_base(e, probe.value.selection.extent);
        },
    );
    let a = on_edit(a, handle, false, |e, i: ExtendSelectionToLineBreakIntent| {
        collapse_toward(e, i.forward, i.collapse_selection);
        if i.forward {
            e.editor.move_to_line_end(e.render, !i.collapse_selection);
        } else {
            e.editor.move_to_line_start(e.render, !i.collapse_selection);
        }
    });
    let a = on_edit(a, handle, false, |e, i: ExpandSelectionToLineBreakIntent| {
        let mut probe = e.editor.clone();
        probe.set_selection(TextSelection::collapsed(if i.forward {
            e.editor.value.selection.end()
        } else {
            e.editor.value.selection.start()
        }));
        if i.forward {
            probe.move_to_line_end(e.render, false);
        } else {
            probe.move_to_line_start(e.render, false);
        }
        let target = probe.value.selection.extent_position();
        let expanded = e.editor.value.selection.expand_to(target, true);
        e.editor.set_selection(expanded);
    });
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionVerticallyToAdjacentLineIntent| {
            if i.forward {
                e.editor.move_down(e.render, !i.collapse_selection);
            } else {
                e.editor.move_up(e.render, !i.collapse_selection);
            }
        },
    );
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionVerticallyToAdjacentPageIntent| {
            move_page(e, i.forward, !i.collapse_selection);
        },
    );
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionToNextParagraphBoundaryIntent| {
            collapse_toward(e, i.forward, i.collapse_selection);
            move_paragraph(e, i.forward, !i.collapse_selection);
        },
    );
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionToNextParagraphBoundaryOrCaretLocationIntent| {
            let selection = e.editor.value.selection;
            let target = paragraph_target(&e.editor.value.text, selection.extent, i.forward);
            extend_or_stop_at_base(e, target);
        },
    );
    document_actions(a, handle)
}

fn document_actions(a: Actions, handle: Handle) -> Actions {
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExtendSelectionToDocumentBoundaryIntent| {
            if i.forward {
                e.editor.move_to_document_end(!i.collapse_selection);
            } else {
                e.editor.move_to_document_start(!i.collapse_selection);
            }
        },
    );
    let a = on_edit(
        a,
        handle,
        false,
        |e, i: ExpandSelectionToDocumentBoundaryIntent| {
            let target = if i.forward { e.editor.value.text.len() } else { 0 };
            let expanded = e
                .editor
                .value
                .selection
                .expand_to(TextPosition::new(target), true);
            e.editor.set_selection(expanded);
        },
    );
    let a = on_edit(a, handle, false, |e, _: SelectAllTextIntent| {
        e.editor.select_all();
    });
    a.on(move |cx: &mut EventCx<'_>, i: &ScrollToDocumentBoundaryIntent| {
        scroll_to_document_boundary(cx, handle, i.forward);
    })
}

fn clipboard_and_history_actions(a: Actions, handle: Handle, widget: &EditableText) -> Actions {
    // Copying a caret does nothing but still takes the key, as in Flutter
    // on desktop; an obscured field lets the key go on.
    let can_copy = !widget.obscure_text;
    let editable = !widget.read_only;
    a.action(
        CallbackAction::new(move |cx: &mut EventCx<'_>, i: &CopySelectionTextIntent| {
            copy_selection(cx, handle, i.cut);
        })
        .enabled(can_copy),
    )
    .action(
        CallbackAction::new(move |cx: &mut EventCx<'_>, _: &PasteTextIntent| paste(cx, handle))
            .enabled(editable),
    )
    .action(
        CallbackAction::new(move |cx: &mut EventCx<'_>, _: &UndoTextIntent| {
            let now = cx.owner().gesture_system().now();
            edit(cx, handle, Some(SelectionChangedCause::Keyboard), false, |e| {
                e.editor.undo(now);
            });
        })
        .enabled(editable),
    )
    .action(
        CallbackAction::new(move |cx: &mut EventCx<'_>, _: &RedoTextIntent| {
            let now = cx.owner().gesture_system().now();
            edit(cx, handle, Some(SelectionChangedCause::Keyboard), false, |e| {
                e.editor.redo(now);
            });
        })
        .enabled(editable),
    )
    .on(|_: &mut EventCx<'_>, _: &DoNothingAndStopPropagationTextIntent| {})
}

/// The actions of a field for every editing intent, around `child`.
pub(crate) fn editing_actions<M>(
    handle: Handle,
    widget: &EditableText,
    child: impl IntoWidget<M>,
) -> Actions {
    let a = Actions::new(child);
    let a = deleting_actions(a, handle, widget.read_only);
    let a = moving_actions(a, handle);
    clipboard_and_history_actions(a, handle, widget)
}
