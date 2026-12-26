//! [`SelectableText`]: read only text the user can select and copy.
//! Flutter's `SelectableText`, minimal: an [`EditableText`] in read only
//! mode without a caret, sized to its text.

use molt_text::{TextAlign, TextStyle};

use crate::context::BuildCx;
use crate::editable_text::EditableText;
use crate::text_editing_controller::TextEditingController;
use crate::widget::{IntoWidget, State, StatefulWidget, Widget};

/// Read only, selectable text. Flutter's `SelectableText`.
///
/// Wraps like a paragraph (no line limit unless
/// [`max_lines`](Self::max_lines) is set). Selection uses the field
/// gestures; copy uses the editing shortcuts.
#[derive(Clone, Debug)]
pub struct SelectableText {
    /// The text.
    pub text: String,
    /// The style, merged onto the default text style.
    pub style: TextStyle,
    /// How lines are aligned.
    pub text_align: TextAlign,
    /// The most lines, `None` for no limit.
    pub max_lines: Option<usize>,
    /// Whether to show a caret when focused. Default false.
    pub show_cursor: bool,
}

impl SelectableText {
    /// Selectable `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: TextStyle::new(),
            text_align: TextAlign::Start,
            max_lines: None,
            show_cursor: false,
        }
    }

    /// Sets the style.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets the alignment.
    pub fn text_align(mut self, align: TextAlign) -> Self {
        self.text_align = align;
        self
    }

    /// Sets the line limit.
    pub fn max_lines(mut self, max_lines: Option<usize>) -> Self {
        self.max_lines = max_lines;
        self
    }
}

/// The state of a [`SelectableText`]: its controller.
#[derive(Debug, Default)]
pub struct SelectableTextState {
    controller: Option<TextEditingController>,
}

impl StatefulWidget for SelectableText {
    type State = SelectableTextState;

    fn create_state(&self) -> SelectableTextState {
        SelectableTextState::default()
    }
}

impl State<SelectableText> for SelectableTextState {
    fn init_state(&mut self, widget: &SelectableText, cx: &mut BuildCx<'_>) {
        let controller = cx.create_text_editing_controller(widget.text.clone());
        controller.set_selection(cx, molt_text::TextSelection::collapsed(0));
        self.controller = Some(controller);
    }

    fn did_update_widget_with_cx(
        &mut self,
        old: &SelectableText,
        new: &SelectableText,
        cx: &mut BuildCx<'_>,
    ) {
        if old.text != new.text
            && let Some(controller) = self.controller
        {
            controller.set_text(cx, new.text.clone());
        }
    }

    fn build(&mut self, widget: &SelectableText, _cx: &mut BuildCx<'_>) -> Widget {
        let mut field = EditableText::new()
            .read_only(true)
            .show_cursor(widget.show_cursor)
            .style(widget.style.clone())
            .text_align(widget.text_align)
            .multiline(widget.max_lines);
        field.controller = self.controller;
        field.into_widget()
    }
}
