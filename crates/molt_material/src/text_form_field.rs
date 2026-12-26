//! Flutter's `TextFormField`: a [`TextField`] in a [`FormField`] of
//! `String`, showing the validation error in its decoration.

use std::fmt;
use std::rc::Rc;

use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, EventCx, FocusHandle, IntoWidget, State, StatefulWidget, TextEditingController, TextInputAction,
    TextInputType, ValueCallback, Widget,
};

use crate::form::{AutovalidateMode, FormField};
use crate::input_decorator::InputDecoration;
use crate::text_field::TextField;

/// Checks a [`TextFormField`]'s text, returning the error.
pub type TextValidator = Rc<dyn Fn(&str) -> Option<String>>;

/// Receives a [`TextFormField`]'s text on save.
pub type TextSaver = Rc<dyn Fn(&str)>;

/// A text field that is a form field. Flutter's `TextFormField`.
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextFormField {
    /// The text, owned by the field when `None`.
    pub controller: Option<TextEditingController>,
    /// The first text (and the text a reset restores) of the field's own
    /// controller.
    pub initial_value: Option<String>,
    /// The focus node.
    pub focus_node: Option<FocusHandle>,
    /// The decoration; the error comes from validation.
    pub decoration: InputDecoration,
    /// The text style.
    pub style: Option<TextStyle>,
    /// Checks the text, returning the error.
    pub validator: Option<TextValidator>,
    /// Receives the text on save.
    pub on_saved: Option<TextSaver>,
    /// Called with the text after each user edit.
    pub on_changed: Option<ValueCallback<String>>,
    /// Called with the text on submit.
    pub on_field_submitted: Option<ValueCallback<String>>,
    /// When the field validates on its own.
    pub autovalidate_mode: AutovalidateMode,
    /// Whether the field takes input.
    pub enabled: bool,
    /// Hides the text.
    pub obscure_text: bool,
    /// Refuses edits.
    pub read_only: bool,
    /// Takes focus when first built.
    pub autofocus: bool,
    /// Most lines.
    pub max_lines: Option<usize>,
    /// Most grapheme clusters.
    pub max_length: Option<usize>,
    /// The keyboard type.
    pub keyboard_type: Option<TextInputType>,
    /// The keyboard action.
    pub text_input_action: Option<TextInputAction>,
}

impl fmt::Debug for TextFormField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextFormField")
            .field("initial_value", &self.initial_value)
            .field("decoration", &self.decoration)
            .finish_non_exhaustive()
    }
}

impl Default for TextFormField {
    fn default() -> Self {
        Self::new()
    }
}

impl TextFormField {
    /// A form field with the default decoration.
    pub fn new() -> Self {
        Self {
            controller: None,
            initial_value: None,
            focus_node: None,
            decoration: InputDecoration::new(),
            style: None,
            validator: None,
            on_saved: None,
            on_changed: None,
            on_field_submitted: None,
            autovalidate_mode: AutovalidateMode::Disabled,
            enabled: true,
            obscure_text: false,
            read_only: false,
            autofocus: false,
            max_lines: Some(1),
            max_length: None,
            keyboard_type: None,
            text_input_action: None,
        }
    }

    /// Uses `controller`.
    #[must_use]
    pub fn controller(mut self, controller: TextEditingController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the initial text.
    #[must_use]
    pub fn initial_value(mut self, text: impl Into<String>) -> Self {
        self.initial_value = Some(text.into());
        self
    }

    /// Sets the decoration.
    #[must_use]
    pub fn decoration(mut self, decoration: InputDecoration) -> Self {
        self.decoration = decoration;
        self
    }

    /// Sets the validator.
    #[must_use]
    pub fn validator(mut self, f: impl Fn(&str) -> Option<String> + 'static) -> Self {
        self.validator = Some(Rc::new(f));
        self
    }

    /// Sets `on_saved`.
    #[must_use]
    pub fn on_saved(mut self, f: impl Fn(&str) + 'static) -> Self {
        self.on_saved = Some(Rc::new(f));
        self
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, String) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets the autovalidate mode.
    #[must_use]
    pub fn autovalidate_mode(mut self, mode: AutovalidateMode) -> Self {
        self.autovalidate_mode = mode;
        self
    }

    /// Enables or disables the field.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Hides the text.
    #[must_use]
    pub fn obscure_text(mut self, obscure: bool) -> Self {
        self.obscure_text = obscure;
        self
    }
}

/// The state of a [`TextFormField`]: its own controller, if any.
#[derive(Debug, Default)]
pub struct TextFormFieldState {
    own: Option<TextEditingController>,
}

impl TextFormFieldState {
    /// The controller in use.
    pub fn controller(&self, widget: &TextFormField) -> Option<TextEditingController> {
        widget.controller.or(self.own)
    }
}

impl StatefulWidget for TextFormField {
    type State = TextFormFieldState;

    fn create_state(&self) -> TextFormFieldState {
        TextFormFieldState::default()
    }
}

impl State<TextFormField> for TextFormFieldState {
    fn init_state(&mut self, widget: &TextFormField, cx: &mut BuildCx<'_>) {
        if widget.controller.is_none() {
            let text = widget.initial_value.clone().unwrap_or_default();
            self.own = Some(cx.create_text_editing_controller(text));
        }
    }

    fn did_update_widget_with_cx(&mut self, old: &TextFormField, new: &TextFormField, cx: &mut BuildCx<'_>) {
        if let (Some(old_controller), None) = (old.controller, new.controller)
            && self.own.is_none()
        {
            let text = old_controller.text(cx);
            self.own = Some(cx.create_text_editing_controller(text));
        }
    }

    fn build(&mut self, widget: &TextFormField, cx: &mut BuildCx<'_>) -> Widget {
        let Some(controller) = self.controller(widget) else {
            return molt_widgets::SizedBox::shrink().into_widget();
        };
        let initial = widget
            .initial_value
            .clone()
            .unwrap_or_else(|| controller.text(cx));
        let validator = widget.validator.clone();
        let on_saved = widget.on_saved.clone();
        let w = widget.clone();
        let mut field = FormField::<String>::new(move |_cx, state, handle| {
            let mut decoration = w.decoration.clone();
            if let Some(error) = state.error_text() {
                decoration.error_text = Some(error.to_owned());
            }
            let user_changed = w.on_changed.clone();
            let mut text_field = TextField::new()
                .controller(controller)
                .with_decoration(decoration)
                .enabled(w.enabled)
                .obscure_text(w.obscure_text)
                .read_only(w.read_only)
                .autofocus(w.autofocus)
                .max_lines(w.max_lines)
                .on_changed(move |cx, text| {
                    handle.did_change(cx, Some(text.clone()));
                    if let Some(f) = &user_changed {
                        f(cx, text);
                    }
                });
            text_field.style.clone_from(&w.style);
            text_field.focus_node = w.focus_node;
            text_field.max_length = w.max_length;
            text_field.keyboard_type = w.keyboard_type;
            text_field.text_input_action = w.text_input_action;
            text_field.on_submitted.clone_from(&w.on_field_submitted);
            text_field.into_widget()
        })
        .initial_value(initial)
        .autovalidate_mode(widget.autovalidate_mode)
        .enabled(widget.enabled)
        .on_reset(move |owner, value| controller.set_text(owner, value.cloned().unwrap_or_default()));
        if let Some(v) = validator {
            field = field.validator(move |value| v(value.map_or("", String::as_str)));
        }
        if let Some(s) = on_saved {
            field = field.on_saved(move |value| s(value.map_or("", String::as_str)));
        }
        field.into_widget()
    }
}
