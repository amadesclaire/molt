//! Unstyled `EditableText` fields in a column: a single line field, a
//! multiline one, an obscured (password) one and a read only one, with a
//! label that mirrors the single line field. Tab and Shift+Tab move
//! between the fields; the editing shortcuts (selection, clipboard, undo)
//! are the platform's.
//!
//! ```text
//! cargo run -p molt_shell --example text_field_demo
//! cargo run -p molt_shell --example text_field_demo -- --screenshot fields.png
//! ```

use molt_core::{Color, CrossAxisAlignment, EdgeInsets, Size};
use molt_paint::{Border, BorderSide, BoxDecoration};
use molt_shell::{ShellError, WindowConfig, run_or_screenshot};
use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, Column, Container, DefaultKeyboardActions, EditableText, FocusHandle, IntoWidget, Padding,
    State, StatefulWidget, Text, TextEditingController, Widget,
};

/// The window's logical size.
pub const SIZE: Size = Size::new(480.0, 400.0);

/// The background behind the app.
pub const BACKGROUND: Color = Color::from_rgba8(0xF8, 0xF7, 0xF4, 0xFF);

/// The text of the read only field.
pub const READ_ONLY_TEXT: &str = "Read only: select and copy me";

/// The prefix of the mirror label.
pub const MIRROR_PREFIX: &str = "Mirror: ";

const INK: Color = Color::from_rgba8(0x1F, 0x29, 0x37, 0xFF);
const MUTED: Color = Color::from_rgba8(0x6B, 0x72, 0x80, 0xFF);
const FIELD_FILL: Color = Color::WHITE;
const FIELD_BORDER: Color = Color::from_rgba8(0x9C, 0xA3, 0xAF, 0xFF);
const SELECTION: Color = Color::from_rgba8(0x93, 0xC5, 0xFD, 0xFF);

/// The demo widget.
pub struct TextFieldDemo;

/// The fields of the demo, in Tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fields {
    /// The single line field's controller.
    pub single: TextEditingController,
    /// The multiline field's controller.
    pub multiline: TextEditingController,
    /// The obscured field's controller.
    pub obscured: TextEditingController,
    /// The read only field's controller.
    pub read_only: TextEditingController,
    /// The focus nodes, in the order above.
    pub focus: [FocusHandle; 4],
}

/// The demo's state.
#[derive(Debug, Default)]
pub struct TextFieldDemoState {
    /// The controllers and focus nodes, made in `init_state`.
    pub fields: Option<Fields>,
    /// The single line field's text, as the mirror label shows it.
    pub mirror: String,
}

impl StatefulWidget for TextFieldDemo {
    type State = TextFieldDemoState;

    fn create_state(&self) -> TextFieldDemoState {
        TextFieldDemoState::default()
    }
}

/// A label above a field.
fn caption(text: &str) -> Widget {
    Text::new(text)
        .style(TextStyle::new().with_color(MUTED).with_font_size(12.0))
        .into_widget()
}

/// A field with a white fill and a gray border.
fn boxed(field: EditableText) -> Widget {
    Container::new()
        .padding(EdgeInsets::symmetric(8.0, 6.0))
        .decoration(
            BoxDecoration::new()
                .with_color(FIELD_FILL)
                .with_border(Border::all(BorderSide::new(FIELD_BORDER, 1.0))),
        )
        .child(
            field
                .style(TextStyle::new().with_color(INK))
                .cursor_color(INK)
                .selection_color(SELECTION),
        )
        .into_widget()
}

impl State<TextFieldDemo> for TextFieldDemoState {
    fn init_state(&mut self, _widget: &TextFieldDemo, cx: &mut BuildCx<'_>) {
        let focus = [
            cx.create_focus_node(Some("single line")),
            cx.create_focus_node(Some("multiline")),
            cx.create_focus_node(Some("obscured")),
            cx.create_focus_node(Some("read only")),
        ];
        self.fields = Some(Fields {
            single: cx.create_text_editing_controller(""),
            multiline: cx.create_text_editing_controller(""),
            obscured: cx.create_text_editing_controller(""),
            read_only: cx.create_text_editing_controller(READ_ONLY_TEXT),
            focus,
        });
    }

    fn build(&mut self, _widget: &TextFieldDemo, cx: &mut BuildCx<'_>) -> Widget {
        let Some(fields) = self.fields else {
            return Column::new(Vec::<Widget>::new()).into_widget();
        };
        let handle = cx.handle::<Self>();
        let [single_focus, multi_focus, obscured_focus, read_only_focus] = fields.focus;
        let column = Column::new([
            caption("Single line"),
            boxed(
                EditableText::new()
                    .controller(fields.single)
                    .focus_node(single_focus)
                    .on_changed(move |ecx, text| {
                        handle.set_state(ecx, |s| s.mirror = text);
                    }),
            ),
            Text::new(format!("{MIRROR_PREFIX}{}", self.mirror))
                .style(TextStyle::new().with_color(INK))
                .into_widget(),
            caption("Multiline"),
            boxed(
                EditableText::new()
                    .controller(fields.multiline)
                    .focus_node(multi_focus)
                    .multiline(Some(4))
                    .min_lines(Some(3)),
            ),
            caption("Password"),
            boxed(
                EditableText::new()
                    .controller(fields.obscured)
                    .focus_node(obscured_focus)
                    .obscure_text(true),
            ),
            caption("Read only"),
            boxed(
                EditableText::new()
                    .controller(fields.read_only)
                    .focus_node(read_only_focus)
                    .read_only(true),
            ),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(6.0);
        DefaultKeyboardActions::new(Padding::new(EdgeInsets::all(16.0)).child(column)).into_widget()
    }
}

/// The app's root widget.
pub fn app() -> Widget {
    TextFieldDemo.into_widget()
}

/// The window settings.
pub fn window_config() -> WindowConfig {
    WindowConfig {
        background: BACKGROUND,
        ..WindowConfig::new("molt text fields", SIZE)
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(app(), window_config())
}
