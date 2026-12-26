//! [`EditableText`]: a basic text input field, the core of Flutter's
//! `editable_text.dart` without material styling.
//!
//! The field shows the value of a [`TextEditingController`] in a
//! [`RenderEditable`]. While focused it attaches to the
//! [`TextInput`](crate::TextInput) service, blinks its caret with a ticker,
//! types the text of key presses and input method commits, runs the
//! editing shortcuts of [`DefaultTextEditingShortcuts`](crate::DefaultTextEditingShortcuts)
//! through its actions, and scrolls its caret into view.
//!
//! Every edit goes through one path ([`edit`]): the editing operation runs
//! on the controller's [`TextEditor`] with the render object as layout,
//! text changes pass the input formatters (and the max length), a read
//! only field refuses them, the undo history records the result at the
//! gesture clock's time, the fields showing the controller rebuild, and
//! `on_changed` and `on_selection_changed` run.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{Color, Size};
use molt_render::RenderId;
use molt_render::objects::proxy;
use molt_semantics::{ActionArgs, SemanticsAction, SemanticsProperties};
use molt_text::{
    EditableConfig, LengthLimitingTextInputFormatter, RenderEditable, RenderEditableChange, TextAlign,
    TextDirection, TextEditingValue, TextEditor, TextInputFormatter, TextSelection, TextStyle,
};

use crate::context::{BuildCx, Callback, EventCx, OwnerContext, StateHandle, ValueCallback, owner_of_mut};
use crate::element::ElementId;
use crate::focus::{FocusHandle, UnfocusDisposition};
use crate::key::GlobalKey;
use crate::keyboard::{KeyEvent, KeyEventKind, KeyEventResult, LogicalKey};
use crate::listener::MouseCursor;
use crate::owner::BuildOwner;
use crate::platform::TargetPlatform;
use crate::semantics::SemanticsHandlers;
use crate::text::{DefaultTextStyle, Directionality};
use crate::text_editing_controller::TextEditingController;
use crate::text_input::{
    InsertionSource, TextInputAction, TextInputClient, TextInputConfiguration, TextInputConnection,
    TextInputEvent, TextInputType,
};
use crate::text_selection::PointerTracking;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget};
use crate::{Focus, MediaQuery};

/// How long the caret stays on, then off. Flutter's `_kCursorBlinkHalfPeriod`.
pub const CURSOR_BLINK_HALF_PERIOD: Duration = Duration::from_millis(500);

/// What caused a selection change. Flutter's `SelectionChangedCause`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SelectionChangedCause {
    /// A tap.
    Tap,
    /// A double tap.
    DoubleTap,
    /// A long press.
    LongPress,
    /// A force press.
    ForcePress,
    /// A key press or shortcut.
    Keyboard,
    /// The selection toolbar.
    Toolbar,
    /// A drag.
    Drag,
    /// Handwriting input.
    Scribble,
}

/// `on_selection_changed`: the new selection and its cause (`None` for
/// input method changes).
pub type SelectionChangedCallback =
    Rc<dyn Fn(&mut EventCx<'_>, TextSelection, Option<SelectionChangedCause>)>;

/// A basic text input field. Flutter's `EditableText`.
///
/// Without a [`controller`](Self::controller) or
/// [`focus_node`](Self::focus_node), the field makes its own. The style is
/// merged onto the enclosing [`DefaultTextStyle`]; the direction defaults
/// to the enclosing [`Directionality`].
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct EditableText {
    /// The value shown. `None` makes one owned by the field.
    pub controller: Option<TextEditingController>,
    /// The focus node. `None` makes one owned by the field.
    pub focus_node: Option<FocusHandle>,
    /// The text style, merged onto the default text style.
    pub style: TextStyle,
    /// The caret color. `None` keeps the render object's default (black).
    pub cursor_color: Option<Color>,
    /// The caret width. Default 2.
    pub cursor_width: f64,
    /// The caret height. `None` uses the line height.
    pub cursor_height: Option<f64>,
    /// The caret corner radius.
    pub cursor_radius: Option<f64>,
    /// The selection color. `None` keeps the render object's default.
    pub selection_color: Option<Color>,
    /// How lines are aligned.
    pub text_align: TextAlign,
    /// The text direction. `None` uses the enclosing [`Directionality`].
    pub text_direction: Option<TextDirection>,
    /// The text scale factor. `None` uses the [`MediaQuery`]'s.
    pub text_scale_factor: Option<f64>,
    /// The most lines: `Some(1)` (default) is a single line field.
    pub max_lines: Option<usize>,
    /// The fewest lines the field is tall.
    pub min_lines: Option<usize>,
    /// Whether to show bullets instead of the text. Copy and cut are
    /// refused.
    pub obscure_text: bool,
    /// The character shown for each grapheme when obscured.
    pub obscuring_character: char,
    /// Whether edits are refused. Selecting and copying keep working.
    pub read_only: bool,
    /// Whether to take focus when first built.
    pub autofocus: bool,
    /// Whether to show the caret. `None` shows it unless read only.
    pub show_cursor: Option<bool>,
    /// The kind of text, for the input method. `None`: multiline for a
    /// multiline field, text otherwise.
    pub keyboard_type: Option<TextInputType>,
    /// The input method action. `None`: newline for a multiline field,
    /// done otherwise.
    pub text_input_action: Option<TextInputAction>,
    /// Whether the input method may autocorrect.
    pub autocorrect: bool,
    /// Whether the input method may suggest words.
    pub enable_suggestions: bool,
    /// Formatters run on every text change, in order.
    pub input_formatters: Vec<Rc<dyn TextInputFormatter>>,
    /// The most grapheme clusters, enforced with a
    /// [`LengthLimitingTextInputFormatter`] after the other formatters.
    pub max_length: Option<usize>,
    /// Called with the new text after the user changed it.
    pub on_changed: Option<ValueCallback<String>>,
    /// Called with the text when the user submits (Enter on a single line
    /// field, or the input method's action).
    pub on_submitted: Option<ValueCallback<String>>,
    /// Called on submit instead of the default (ending composing and
    /// leaving the field).
    pub on_editing_complete: Option<Callback>,
    /// Called when the user changes the selection.
    pub on_selection_changed: Option<SelectionChangedCallback>,
    /// Whether the field takes focus, input and gestures at all.
    pub enabled: bool,
    /// Whether pointer gestures may select.
    pub enable_interactive_selection: bool,
    /// The mouse cursor over the field. Default the I-beam.
    pub mouse_cursor: MouseCursor,
    /// Called with the global anchor point when the user asks for a
    /// context menu: a secondary mouse click (which first moves the caret
    /// there unless it lands inside the selection) or the end of a touch
    /// long press. Flutter's `contextMenuBuilder` trigger; the design layer
    /// shows the menu.
    pub on_context_menu_request: Option<ValueCallback<molt_core::Offset>>,
    /// Sees every key event that reaches the focused field before the
    /// field's own handling, editing shortcuts and actions do. Returning
    /// [`KeyEventResult::Handled`] (or `SkipRemainingHandlers`) stops the
    /// event there; [`KeyEventResult::Ignored`] lets the field go on as
    /// usual. Without it the field's editing shortcuts consume arrows,
    /// Enter and the like before any ancestor `Focus` sees them, so this is
    /// how a design layer or app steals such keys (an autocomplete moving
    /// its highlight with the arrows, a chat box sending on Enter). Close to
    /// overriding the editing intents with Flutter's `Action.overridable`,
    /// at the level of keys instead of intents.
    pub on_key_event: Option<FieldKeyEventCallback>,
}

/// The callback type of [`EditableText::on_key_event`].
pub type FieldKeyEventCallback = Rc<dyn Fn(&mut EventCx<'_>, &KeyEvent) -> KeyEventResult>;

impl Default for EditableText {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for EditableText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditableText")
            .field("controller", &self.controller)
            .field("focus_node", &self.focus_node)
            .field("max_lines", &self.max_lines)
            .field("obscure_text", &self.obscure_text)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

macro_rules! setters {
    ($($(#[$doc:meta])* $name:ident: $ty:ty,)*) => {
        impl EditableText {
            $(
                $(#[$doc])*
                pub fn $name(mut self, value: $ty) -> Self {
                    self.$name = value;
                    self
                }
            )*
        }
    };
}

setters! {
    /// Sets [`style`](Self::style).
    style: TextStyle,
    /// Sets [`cursor_width`](Self::cursor_width).
    cursor_width: f64,
    /// Sets [`text_align`](Self::text_align).
    text_align: TextAlign,
    /// Sets [`max_lines`](Self::max_lines).
    max_lines: Option<usize>,
    /// Sets [`min_lines`](Self::min_lines).
    min_lines: Option<usize>,
    /// Sets [`obscure_text`](Self::obscure_text).
    obscure_text: bool,
    /// Sets [`read_only`](Self::read_only).
    read_only: bool,
    /// Sets [`autofocus`](Self::autofocus).
    autofocus: bool,
    /// Sets [`enabled`](Self::enabled).
    enabled: bool,
    /// Sets [`autocorrect`](Self::autocorrect).
    autocorrect: bool,
    /// Sets [`enable_interactive_selection`](Self::enable_interactive_selection).
    enable_interactive_selection: bool,
    /// Sets [`mouse_cursor`](Self::mouse_cursor).
    mouse_cursor: MouseCursor,
    /// Sets [`obscuring_character`](Self::obscuring_character).
    obscuring_character: char,
}

impl EditableText {
    /// A single line field with its own controller and focus node.
    pub fn new() -> Self {
        Self {
            controller: None,
            focus_node: None,
            style: TextStyle::new(),
            cursor_color: None,
            cursor_width: 2.0,
            cursor_height: None,
            cursor_radius: None,
            selection_color: None,
            text_align: TextAlign::Start,
            text_direction: None,
            text_scale_factor: None,
            max_lines: Some(1),
            min_lines: None,
            obscure_text: false,
            obscuring_character: molt_text::DEFAULT_OBSCURING_CHARACTER,
            read_only: false,
            autofocus: false,
            show_cursor: None,
            keyboard_type: None,
            text_input_action: None,
            autocorrect: true,
            enable_suggestions: true,
            input_formatters: Vec::new(),
            max_length: None,
            on_changed: None,
            on_submitted: None,
            on_editing_complete: None,
            on_selection_changed: None,
            enabled: true,
            enable_interactive_selection: true,
            mouse_cursor: MouseCursor::Text,
            on_context_menu_request: None,
            on_key_event: None,
        }
    }

    /// Shows `controller`.
    pub fn controller(mut self, controller: TextEditingController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Uses `node` for focus.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Sets the caret color.
    pub fn cursor_color(mut self, color: Color) -> Self {
        self.cursor_color = Some(color);
        self
    }

    /// Sets the caret corner radius.
    pub fn cursor_radius(mut self, radius: f64) -> Self {
        self.cursor_radius = Some(radius);
        self
    }

    /// Sets the caret height.
    pub fn cursor_height(mut self, height: f64) -> Self {
        self.cursor_height = Some(height);
        self
    }

    /// Sets the selection color.
    pub fn selection_color(mut self, color: Color) -> Self {
        self.selection_color = Some(color);
        self
    }

    /// Sets the text direction.
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    /// Sets the text scale factor.
    pub fn text_scale_factor(mut self, factor: f64) -> Self {
        self.text_scale_factor = Some(factor);
        self
    }

    /// Makes a multiline field growing to `max_lines` lines (`None`: no
    /// limit) before scrolling.
    pub fn multiline(mut self, max_lines: Option<usize>) -> Self {
        self.max_lines = max_lines;
        self
    }

    /// Shows or hides the caret.
    pub fn show_cursor(mut self, show: bool) -> Self {
        self.show_cursor = Some(show);
        self
    }

    /// Sets the kind of text.
    pub fn keyboard_type(mut self, kind: TextInputType) -> Self {
        self.keyboard_type = Some(kind);
        self
    }

    /// Sets the input method action.
    pub fn text_input_action(mut self, action: TextInputAction) -> Self {
        self.text_input_action = Some(action);
        self
    }

    /// Adds an input formatter.
    pub fn input_formatter(mut self, formatter: impl TextInputFormatter + 'static) -> Self {
        self.input_formatters.push(Rc::new(formatter));
        self
    }

    /// Limits the text to `max_length` grapheme clusters.
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.max_length = Some(max_length);
        self
    }

    /// Sets `on_changed`.
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, String) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets [`on_key_event`](Self::on_key_event).
    pub fn on_key_event(
        mut self,
        f: impl Fn(&mut EventCx<'_>, &KeyEvent) -> KeyEventResult + 'static,
    ) -> Self {
        self.on_key_event = Some(Rc::new(f));
        self
    }

    /// Sets `on_submitted`.
    pub fn on_submitted(mut self, f: impl Fn(&mut EventCx<'_>, String) + 'static) -> Self {
        self.on_submitted = Some(Rc::new(f));
        self
    }

    /// Sets `on_editing_complete`.
    pub fn on_editing_complete(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_editing_complete = Some(Rc::new(f));
        self
    }

    /// Sets `on_selection_changed`.
    pub fn on_selection_changed(
        mut self,
        f: impl Fn(&mut EventCx<'_>, TextSelection, Option<SelectionChangedCause>) + 'static,
    ) -> Self {
        self.on_selection_changed = Some(Rc::new(f));
        self
    }

    /// Whether the field has more than one line.
    pub fn is_multiline(&self) -> bool {
        self.max_lines != Some(1)
    }

    /// The input method action in effect.
    pub fn effective_action(&self) -> TextInputAction {
        self.text_input_action.unwrap_or(if self.is_multiline() {
            TextInputAction::Newline
        } else {
            TextInputAction::Done
        })
    }

    fn input_configuration(&self) -> TextInputConfiguration {
        TextInputConfiguration {
            input_type: self.keyboard_type.unwrap_or(if self.is_multiline() {
                TextInputType::Multiline
            } else {
                TextInputType::Text
            }),
            action: self.effective_action(),
            obscure_text: self.obscure_text,
            autocorrect: self.autocorrect && !self.obscure_text,
            enable_suggestions: self.enable_suggestions && !self.obscure_text,
        }
    }

    fn effective_show_cursor(&self) -> bool {
        self.show_cursor.unwrap_or(!self.read_only)
    }

    fn formatters(&self) -> Vec<Rc<dyn TextInputFormatter>> {
        let mut formatters = self.input_formatters.clone();
        if let Some(max) = self.max_length {
            formatters.push(Rc::new(LengthLimitingTextInputFormatter::new(Some(max))));
        }
        formatters
    }
}

/// The state of an [`EditableText`].
pub struct EditableTextState {
    /// The configuration of the last build, for event callbacks.
    pub(crate) widget: Option<EditableText>,
    own_controller: Option<TextEditingController>,
    own_focus: Option<FocusHandle>,
    /// Shown by the controller of the last build (as a dependent).
    shown: Option<TextEditingController>,
    pub(crate) render_key: GlobalKey,
    connection: Option<TextInputConnection>,
    cursor_on: bool,
    pub(crate) pointer: PointerTracking,
    /// The cause of the last selection change made through [`edit`].
    pub(crate) last_cause: Option<SelectionChangedCause>,
    /// The selection handle links and their points.
    pub(crate) handle_links: crate::editable_text_hooks::HandleLinks,
}

impl fmt::Debug for EditableTextState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditableTextState")
            .field("controller", &self.controller())
            .field("focus_node", &self.focus_node())
            .field("connection", &self.connection)
            .field("cursor_on", &self.cursor_on)
            .finish_non_exhaustive()
    }
}

impl EditableTextState {
    /// The controller in use.
    pub fn controller(&self) -> Option<TextEditingController> {
        self.widget
            .as_ref()
            .and_then(|w| w.controller)
            .or(self.own_controller)
    }

    /// The focus node in use.
    pub fn focus_node(&self) -> Option<FocusHandle> {
        self.widget.as_ref().and_then(|w| w.focus_node).or(self.own_focus)
    }

    /// Whether the caret is in the visible half of its blink.
    pub fn cursor_visible(&self) -> bool {
        self.cursor_on
    }

    /// The text input attachment while focused.
    pub fn connection(&self) -> Option<TextInputConnection> {
        self.connection
    }

    /// The render object showing the text.
    pub fn render_id(&self, cx: &impl OwnerContext) -> Option<RenderId> {
        crate::context::owner_of(cx).render_object_for(&self.render_key)
    }
}

impl StatefulWidget for EditableText {
    type State = EditableTextState;

    fn create_state(&self) -> EditableTextState {
        EditableTextState {
            widget: None,
            own_controller: None,
            own_focus: None,
            shown: None,
            render_key: GlobalKey::new(),
            connection: None,
            cursor_on: true,
            pointer: PointerTracking::default(),
            last_cause: None,
            handle_links: crate::editable_text_hooks::HandleLinks::default(),
        }
    }
}

impl State<EditableText> for EditableTextState {
    fn init_state(&mut self, widget: &EditableText, cx: &mut BuildCx<'_>) {
        self.ensure_own(widget, cx);
        let element = cx.element();
        owner_of_mut(cx).add_after_layout_hook(element, crate::editable_text_hooks::update_handle_points);
    }

    fn did_update_widget_with_cx(&mut self, _old: &EditableText, new: &EditableText, cx: &mut BuildCx<'_>) {
        self.ensure_own(new, cx);
        if let Some(connection) = self.connection {
            let configuration = new.input_configuration();
            owner_of_mut(cx)
                .text_input()
                .set_configuration(connection, configuration);
        }
    }

    fn on_tick(&mut self, widget: &EditableText, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let on = (elapsed.as_millis() / CURSOR_BLINK_HALF_PERIOD.as_millis()).is_multiple_of(2);
        if on == self.cursor_on {
            return;
        }
        self.cursor_on = on;
        let owner = owner_of_mut(cx);
        if let Some(id) = owner.render_object_for(&self.render_key) {
            RenderEditable::set_show_cursor_in(&mut owner.render, id, on && widget.effective_show_cursor());
        }
    }

    /// The caret only changes when its blink flips, so it asks for a tick
    /// at the next flip instead of every frame.
    fn next_tick_after(&self, elapsed: Duration) -> Option<Duration> {
        Some(next_blink_flip_after(elapsed))
    }

    fn build(&mut self, widget: &EditableText, cx: &mut BuildCx<'_>) -> Widget {
        self.ensure_own(widget, cx);
        self.widget = Some(widget.clone());
        let handle: StateHandle<Self> = cx.handle();
        let element = cx.element();
        let (Some(controller), Some(focus)) = (self.controller(), self.focus_node()) else {
            return crate::SizedBox::shrink().into_widget();
        };
        if self.shown != Some(controller) {
            let owner = owner_of_mut(cx);
            if let Some(old) = self.shown {
                old.remove_dependent(owner, element);
            }
            controller.add_dependent(owner, element);
            self.shown = Some(controller);
        }
        let focused = focus.has_focus(cx);
        let value = controller.value(cx);
        let leaf = self.leaf(widget, cx, &value, focused);
        let leaf = crate::editable_text_hooks::with_handle_targets(&self.handle_links, leaf);
        let platform = TargetPlatform::of(cx);
        let child = crate::text_selection::wrap_gestures(handle, widget, leaf);
        let user_keys = widget.on_key_event.clone();
        let child = Focus::new(child)
            .focus_node(focus)
            .autofocus(widget.autofocus && widget.enabled)
            .can_request_focus(widget.enabled)
            .on_key_event(move |cx, _node, event| {
                if let Some(first) = &user_keys {
                    let result = first(cx, event);
                    if result != KeyEventResult::Ignored {
                        return result;
                    }
                }
                handle_key_event(cx, handle, event)
            })
            .on_focus_change(move |cx, focused| focus_changed(cx, handle, focused))
            .debug_label("EditableText");
        let child = crate::text_editing_intents::editing_actions(handle, widget, child);
        let child = crate::text_editing_intents::text_editing_shortcuts(platform, child);
        EditableSemantics {
            properties: semantics_properties(widget, &value, focused),
            text_selection: focused.then_some(molt_semantics::TextSelection {
                base: value.selection.base,
                extent: value.selection.extent,
            }),
            handle,
            child: child.into_widget(),
        }
        .into_widget()
    }

    fn dispose(&mut self) {
        // The owner drops the controllers and focus nodes this element
        // created, and detaches its text input client, on unmount.
    }
}

impl EditableTextState {
    fn ensure_own(&mut self, widget: &EditableText, cx: &mut BuildCx<'_>) {
        if widget.controller.is_none() && self.own_controller.is_none() {
            self.own_controller = Some(cx.create_text_editing_controller(""));
        }
        if widget.focus_node.is_none() && self.own_focus.is_none() {
            self.own_focus = Some(cx.create_focus_node(Some("EditableText")));
        }
    }

    fn leaf(
        &self,
        widget: &EditableText,
        cx: &mut BuildCx<'_>,
        value: &TextEditingValue,
        focused: bool,
    ) -> Widget {
        let style = DefaultTextStyle::of(cx).style.merge(&widget.style);
        let direction = widget.text_direction.unwrap_or_else(|| Directionality::of(cx));
        let scale = widget
            .text_scale_factor
            .unwrap_or_else(|| MediaQuery::text_scale_factor_of(cx));
        let mut config = EditableConfig::new(value.text.clone())
            .with_style(style)
            .with_text_align(widget.text_align)
            .with_text_direction(direction)
            .with_max_lines(widget.max_lines)
            .with_min_lines(widget.min_lines)
            .with_obscure_text(widget.obscure_text)
            .with_composing(value.composing)
            .with_cursor_width(widget.cursor_width)
            .with_text_scale_factor(scale)
            .with_read_only(widget.read_only);
        config.obscuring_character = widget.obscuring_character;
        EditableLeaf {
            config,
            selection: focused.then_some(value.selection),
            show_cursor: focused && self.cursor_on && widget.effective_show_cursor() && widget.enabled,
            cursor_color: widget.cursor_color,
            cursor_radius: widget.cursor_radius,
            cursor_height: widget.cursor_height,
            selection_color: widget.selection_color,
        }
        .into_widget()
        .with_key(self.render_key)
    }
}

// ---------------------------------------------------------------------------
// Editing.

/// What an editing operation works with.
pub(crate) struct Editing<'a> {
    /// The controller's editor; its value is the field's value.
    pub(crate) editor: &'a mut TextEditor,
    /// The field's render object, the layout for moves.
    pub(crate) render: &'a RenderEditable,
    /// The render object's size.
    pub(crate) size: Size,
}

/// Everything about a field an event callback needs.
pub(crate) struct FieldRef {
    pub(crate) widget: EditableText,
    pub(crate) controller: TextEditingController,
    pub(crate) focus: Option<FocusHandle>,
    pub(crate) render: Option<RenderId>,
    pub(crate) element: ElementId,
}

pub(crate) fn field_ref(owner: &BuildOwner, handle: StateHandle<EditableTextState>) -> Option<FieldRef> {
    let element = handle.element();
    owner.with_state::<EditableTextState, _>(element, |s| {
        Some(FieldRef {
            widget: s.widget.clone()?,
            controller: s.controller()?,
            focus: s.focus_node(),
            render: owner.render_object_for(&s.render_key),
            element,
        })
    })?
}

/// Runs an editing operation on the field of `handle` (see the module
/// docs). Returns whether the value changed. `format` passes text changes
/// through the formatters (not for undo and redo).
pub(crate) fn edit(
    cx: &mut EventCx<'_>,
    handle: StateHandle<EditableTextState>,
    cause: Option<SelectionChangedCause>,
    format: bool,
    op: impl FnOnce(&mut Editing<'_>),
) -> bool {
    let owner = cx.owner_mut();
    let Some(field) = field_ref(owner, handle) else {
        return false;
    };
    let Some(id) = field.render else {
        return false;
    };
    let now = owner.gesture_system().now();
    let Some(entry) = owner.controller_entry_mut(field.controller) else {
        return false;
    };
    let mut editor = std::mem::take(&mut entry.editor);
    editor.obscured = field.widget.obscure_text;
    // The editor refuses text changes itself in a read only field; the
    // flag is the field's, so code changing the controller still can.
    let was_read_only = std::mem::replace(&mut editor.read_only, field.widget.read_only);
    if editor.history.is_empty() {
        editor.record_history(now);
    }
    let old = editor.value.clone();
    let size = owner.render.size(id).unwrap_or(Size::ZERO);
    if let Some(render) = owner.render.object::<RenderEditable>(id) {
        op(&mut Editing {
            editor: &mut editor,
            render,
            size,
        });
    }
    if editor.value.text != old.text {
        if field.widget.read_only {
            editor.value = old.clone();
        } else if format {
            let formatters = field.widget.formatters();
            if !formatters.is_empty() {
                let new = std::mem::replace(&mut editor.value, old.clone());
                let refs: Vec<&dyn TextInputFormatter> = formatters.iter().map(|f| &**f).collect();
                editor.apply_formatted(new, &refs);
            }
        }
    }
    editor.record_history(now);
    editor.read_only = was_read_only;
    let value = editor.value.clone();
    if let Some(entry) = owner.controller_entry_mut(field.controller) {
        entry.editor = editor;
    }
    if value == old {
        return false;
    }
    if value.selection != old.selection {
        owner.with_state_mut::<EditableTextState, _>(field.element, |s| s.last_cause = cause);
    }
    let listeners = owner.controller_changed(field.controller);
    for listener in listeners {
        listener(cx, field.controller);
    }
    if field.focus.is_some_and(|f| f.has_focus(cx)) {
        restart_blink(cx.owner_mut(), handle);
        cx.owner_mut().request_caret_reveal(id);
    }
    if value.text != old.text
        && let Some(on_changed) = &field.widget.on_changed
    {
        on_changed(cx, value.text.clone());
    }
    if value.selection != old.selection
        && let Some(on_selection_changed) = &field.widget.on_selection_changed
    {
        on_selection_changed(cx, value.selection, cause);
    }
    true
}

/// The time from `elapsed` (since the blink started) to the next flip of
/// the caret. Never zero, so a tick exactly on a flip asks for the one
/// after it.
fn next_blink_flip_after(elapsed: Duration) -> Duration {
    let half = CURSOR_BLINK_HALF_PERIOD.as_nanos();
    let into = elapsed.as_nanos() % half;
    let left = half - into;
    Duration::from_nanos(u64::try_from(left).unwrap_or(u64::MAX))
}

/// Shows the caret and starts its blink over, as after every edit.
pub(crate) fn restart_blink(owner: &mut BuildOwner, handle: StateHandle<EditableTextState>) {
    let element = handle.element();
    let deterministic = owner.deterministic_cursor();
    let key = owner.with_state_mut::<EditableTextState, _>(element, |s| {
        s.cursor_on = true;
        s.render_key
    });
    let Some(key) = key else {
        return;
    };
    owner.stop_ticker(element);
    if !deterministic {
        owner.start_ticker(element);
    }
    let show = owner
        .with_state::<EditableTextState, _>(element, |s| {
            s.widget.as_ref().is_some_and(EditableText::effective_show_cursor)
        })
        .unwrap_or(false);
    if let Some(id) = owner.render_object_for(&key) {
        RenderEditable::set_show_cursor_in(&mut owner.render, id, show);
    }
}

impl BuildOwner {
    /// Whether carets stop blinking (always shown, no ticker), Flutter's
    /// `EditableText.debugDeterministicCursor`. Tests that need
    /// [`pump_and_settle`](crate::testing::WidgetTester::pump_and_settle)
    /// while a field is focused turn it on.
    pub fn deterministic_cursor(&self) -> bool {
        self.text_registry().is_some_and(|r| r.deterministic_cursor)
    }

    /// Sets [`deterministic_cursor`](Self::deterministic_cursor).
    pub fn set_deterministic_cursor(&mut self, deterministic: bool) {
        self.text_registry_mut().deterministic_cursor = deterministic;
    }
}

// ---------------------------------------------------------------------------
// Keys, focus and the input method.

/// Whether `text` is something to type: not empty, no control characters.
fn is_typed_text(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(char::is_control)
}

/// The focused field's own key handling, before its shortcuts: typing
/// key text and Enter. See the module docs of [`crate::text_input`].
fn handle_key_event(
    cx: &mut EventCx<'_>,
    handle: StateHandle<EditableTextState>,
    event: &KeyEvent,
) -> KeyEventResult {
    if event.kind == KeyEventKind::Up {
        return KeyEventResult::Ignored;
    }
    let Some(field) = field_ref(cx.owner(), handle) else {
        return KeyEventResult::Ignored;
    };
    if field
        .controller
        .value(cx)
        .composing
        .is_some_and(|c| !c.is_collapsed())
    {
        // The input method owns the keys while it composes.
        return if event.logical.is_modifier() {
            KeyEventResult::Ignored
        } else {
            KeyEventResult::SkipRemainingHandlers
        };
    }
    let held = event.modifiers | cx.owner().hardware_keyboard().modifiers();
    if matches!(event.logical, LogicalKey::Enter | LogicalKey::NumpadEnter)
        && !held.control()
        && !held.meta()
        && !held.alt()
    {
        cx.owner_mut().text_input().break_echo();
        if field.widget.read_only {
            return KeyEventResult::Ignored;
        }
        if field.widget.is_multiline() {
            edit(cx, handle, Some(SelectionChangedCause::Keyboard), true, |e| {
                e.editor.insert_text("\n");
            });
        } else {
            perform_action(cx, handle, field.widget.effective_action());
        }
        return KeyEventResult::Handled;
    }
    let types = event.text.as_deref().filter(|t| is_typed_text(t));
    let command = (held.control() && !held.alt()) || held.meta();
    match types {
        Some(text) if !command => {
            if field.widget.read_only {
                return KeyEventResult::Ignored;
            }
            if cx
                .owner_mut()
                .text_input()
                .accept_insertion(InsertionSource::Key, text)
            {
                let text = text.to_owned();
                edit(cx, handle, Some(SelectionChangedCause::Keyboard), true, |e| {
                    e.editor.insert_text(&text);
                });
            }
            KeyEventResult::Handled
        }
        _ => {
            if !event.logical.is_modifier() {
                cx.owner_mut().text_input().break_echo();
            }
            KeyEventResult::Ignored
        }
    }
}

/// The input method's action, or Enter on a single line field. Flutter's
/// `performAction` and `_finalizeEditing`.
pub(crate) fn perform_action(
    cx: &mut EventCx<'_>,
    handle: StateHandle<EditableTextState>,
    action: TextInputAction,
) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    let unfocus = match action {
        TextInputAction::Newline => {
            if field.widget.is_multiline() {
                if !field.widget.read_only {
                    edit(cx, handle, Some(SelectionChangedCause::Keyboard), true, |e| {
                        e.editor.insert_text("\n");
                    });
                }
                return;
            }
            true
        }
        TextInputAction::Done
        | TextInputAction::Go
        | TextInputAction::Next
        | TextInputAction::Previous
        | TextInputAction::Search
        | TextInputAction::Send => true,
        _ => false,
    };
    if let Some(on_editing_complete) = &field.widget.on_editing_complete {
        on_editing_complete(cx);
    } else {
        edit(cx, handle, None, false, |e| e.editor.commit_composing());
        if unfocus && let Some(focus) = field.focus {
            match action {
                TextInputAction::Next => {
                    focus.next_focus(cx);
                }
                TextInputAction::Previous => {
                    focus.previous_focus(cx);
                }
                _ => focus.unfocus(cx, UnfocusDisposition::Scope),
            }
        }
    }
    if let Some(on_submitted) = &field.widget.on_submitted {
        let text = field.controller.text(cx);
        on_submitted(cx, text);
    }
}

fn focus_changed(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, focused: bool) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    let owner = cx.owner_mut();
    let element = field.element;
    if focused {
        let client: TextInputClient =
            Rc::new(move |cx: &mut EventCx<'_>, event| input_event(cx, handle, event));
        let input = owner.text_input();
        let connection = input.attach_with(Some(element), field.widget.input_configuration(), client);
        input.set_editable(connection, field.render);
        owner.with_state_mut::<EditableTextState, _>(element, |s| s.connection = Some(connection));
        let now = owner.gesture_system().now();
        if let Some(entry) = owner.controller_entry_mut(field.controller)
            && entry.editor.history.is_empty()
        {
            entry.editor.record_history(now);
        }
        restart_blink(owner, handle);
        if let Some(id) = field.render {
            owner.request_caret_reveal(id);
        }
    } else {
        let connection = owner
            .with_state_mut::<EditableTextState, _>(element, |s| s.connection.take())
            .flatten();
        if let Some(connection) = connection {
            owner.text_input().detach(connection);
        }
        owner.stop_ticker(element);
        edit(cx, handle, None, false, |e| e.editor.commit_composing());
    }
    cx.owner_mut().mark_needs_build(element);
}

/// The text input client of a focused field.
fn input_event(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, event: TextInputEvent) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    match event {
        TextInputEvent::Enabled => {}
        TextInputEvent::Preedit { text, cursor } => {
            cx.owner_mut().text_input().break_echo();
            if field.widget.read_only {
                return;
            }
            edit(cx, handle, None, true, |e| {
                if text.is_empty() {
                    e.editor.clear_composing();
                } else {
                    e.editor.set_composing_text(&text, cursor.map(|(start, _)| start));
                }
            });
        }
        TextInputEvent::Commit(text) => {
            if field.widget.read_only {
                return;
            }
            let composing = field.controller.value(cx).composing.is_some();
            let input = cx.owner_mut().text_input();
            let insert = if composing {
                input.break_echo();
                true
            } else {
                input.accept_insertion(InsertionSource::InputMethod, &text)
            };
            if insert {
                edit(cx, handle, None, true, |e| e.editor.commit_text(&text));
            }
        }
        TextInputEvent::Disabled => {
            edit(cx, handle, None, false, |e| e.editor.commit_composing());
        }
        TextInputEvent::UpdateEditingValue(deltas) => {
            cx.owner_mut().text_input().break_echo();
            edit(cx, handle, None, true, |e| {
                for delta in &deltas {
                    e.editor.apply_delta(delta);
                }
            });
        }
        TextInputEvent::PerformAction(action) => perform_action(cx, handle, action),
    }
}

// ---------------------------------------------------------------------------
// Semantics.

fn semantics_properties(
    widget: &EditableText,
    value: &TextEditingValue,
    focused: bool,
) -> SemanticsProperties {
    let mut properties = SemanticsProperties {
        text_field: Some(true),
        focusable: Some(widget.enabled),
        focused: Some(focused),
        enabled: Some(widget.enabled),
        read_only: Some(widget.read_only),
        obscured: Some(widget.obscure_text),
        multiline: Some(widget.is_multiline()),
        value: Some(if widget.obscure_text {
            widget
                .obscuring_character
                .to_string()
                .repeat(molt_text::grapheme_count(&value.text))
        } else {
            value.text.clone()
        }),
        text_direction: widget.text_direction,
        max_value_length: widget.max_length,
        current_value_length: widget.max_length.map(|_| molt_text::grapheme_count(&value.text)),
        ..SemanticsProperties::default()
    };
    if widget.enabled {
        let actions = &mut properties.actions;
        actions.insert(SemanticsAction::Tap);
        actions.insert(SemanticsAction::Focus);
        if focused {
            actions.insert(SemanticsAction::MoveCursorBackwardByCharacter);
            actions.insert(SemanticsAction::MoveCursorForwardByCharacter);
            actions.insert(SemanticsAction::MoveCursorBackwardByWord);
            actions.insert(SemanticsAction::MoveCursorForwardByWord);
            if !value.selection.is_collapsed() && !widget.obscure_text {
                actions.insert(SemanticsAction::Copy);
                if !widget.read_only {
                    actions.insert(SemanticsAction::Cut);
                }
            }
            if widget.enable_interactive_selection {
                actions.insert(SemanticsAction::SetSelection);
            }
            if !widget.read_only {
                actions.insert(SemanticsAction::Paste);
                actions.insert(SemanticsAction::SetText);
            }
        }
    }
    properties
}

/// An editing operation without captures.
type EditOp = fn(&mut Editing<'_>);

fn semantics_handlers(handle: StateHandle<EditableTextState>) -> SemanticsHandlers {
    let mut handlers = SemanticsHandlers::default();
    let focus: Callback = Rc::new(move |cx: &mut EventCx<'_>| {
        if let Some(focus) = field_ref(cx.owner(), handle).and_then(|f| f.focus) {
            focus.request_focus(cx);
        }
    });
    handlers.push(SemanticsAction::Tap, Rc::clone(&focus));
    handlers.push(SemanticsAction::Focus, focus);
    let moves: [(SemanticsAction, EditOp); 4] = [
        (SemanticsAction::MoveCursorBackwardByCharacter, |e| {
            e.editor.move_backward(false);
        }),
        (SemanticsAction::MoveCursorForwardByCharacter, |e| {
            e.editor.move_forward(false);
        }),
        (SemanticsAction::MoveCursorBackwardByWord, |e| {
            e.editor.move_word_backward(false);
        }),
        (SemanticsAction::MoveCursorForwardByWord, |e| {
            e.editor.move_word_forward(false);
        }),
    ];
    for (action, op) in moves {
        handlers.push(
            action,
            Rc::new(move |cx: &mut EventCx<'_>| {
                edit(cx, handle, Some(SelectionChangedCause::Keyboard), true, op);
            }),
        );
    }
    handlers.push(
        SemanticsAction::Copy,
        Rc::new(move |cx: &mut EventCx<'_>| crate::text_editing_intents::copy_selection(cx, handle, false)),
    );
    handlers.push(
        SemanticsAction::Cut,
        Rc::new(move |cx: &mut EventCx<'_>| crate::text_editing_intents::copy_selection(cx, handle, true)),
    );
    handlers.push(
        SemanticsAction::Paste,
        Rc::new(move |cx: &mut EventCx<'_>| crate::text_editing_intents::paste(cx, handle)),
    );
    handlers.push_with_args(
        SemanticsAction::SetSelection,
        Rc::new(move |cx: &mut EventCx<'_>, args: &ActionArgs| {
            if let ActionArgs::SetSelection(s) = args {
                let selection = TextSelection::new(s.base, s.extent);
                edit(cx, handle, Some(SelectionChangedCause::Keyboard), false, |e| {
                    e.editor.set_selection(selection);
                });
            }
        }),
    );
    handlers.push_with_args(
        SemanticsAction::SetText,
        Rc::new(move |cx: &mut EventCx<'_>, args: &ActionArgs| {
            if let ActionArgs::SetText(text) = args {
                let text = text.clone();
                edit(cx, handle, None, true, |e| {
                    let all = TextSelection::new(0, e.editor.value.text.len());
                    e.editor.set_selection(all);
                    e.editor.insert_text(&text);
                });
            }
        }),
    );
    handlers
}

/// The semantics node of a field: a text field with its value, its
/// selection while focused, and the actions it supports, routed to the
/// field.
struct EditableSemantics {
    properties: SemanticsProperties,
    text_selection: Option<molt_semantics::TextSelection>,
    handle: StateHandle<EditableTextState>,
    child: Widget,
}

impl EditableSemantics {
    fn render(&self) -> RenderEditableSemantics {
        RenderEditableSemantics {
            properties: self.properties.clone(),
            text_selection: self.text_selection,
        }
    }
}

impl RenderObjectWidget for EditableSemantics {
    type Render = RenderEditableSemantics;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> Self::Render {
        let element = cx.element();
        owner_of_mut(cx).set_semantics_handlers(element, semantics_handlers(self.handle));
        self.render()
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, Self::Render>) {
        let element = cx.element();
        owner_of_mut(cx).set_semantics_handlers(element, semantics_handlers(self.handle));
        let new = self.render();
        if render.get().is_some_and(|r| *r != new) {
            render.semantics(|r| *r = new);
        }
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}

/// A field's semantics node: a pass-through box like
/// [`RenderSemanticsAnnotations`](molt_render::RenderSemanticsAnnotations)
/// with its own node, that also reports the text selection
/// ([`SemanticsProperties`] has no field for it; Flutter's
/// `RenderEditable` sets `config.textSelection` itself).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RenderEditableSemantics {
    properties: SemanticsProperties,
    text_selection: Option<molt_semantics::TextSelection>,
}

impl molt_render::RenderObject for RenderEditableSemantics {
    fn perform_layout(
        &mut self,
        ctx: &mut molt_render::LayoutCtx<'_>,
        constraints: molt_core::BoxConstraints,
    ) -> Size {
        proxy::proxy_layout(ctx, constraints)
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut molt_render::IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut molt_render::IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut molt_render::IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut molt_render::IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(
        &self,
        ctx: &mut molt_render::IntrinsicCtx<'_>,
        constraints: molt_core::BoxConstraints,
    ) -> Size {
        proxy::proxy_dry_layout(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &molt_render::BaselineCtx<'_>,
        baseline: molt_render::TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }

    fn describe_semantics_configuration(&self, config: &mut molt_semantics::SemanticsConfiguration) {
        config.is_semantic_boundary = true;
        self.properties.apply_to(config);
        config.text_selection = self.text_selection;
    }

    fn debug_name(&self) -> &'static str {
        "RenderEditableSemantics"
    }
}

// ---------------------------------------------------------------------------
// The render object widget.

/// Creates and configures the field's [`RenderEditable`].
struct EditableLeaf {
    config: EditableConfig,
    selection: Option<TextSelection>,
    show_cursor: bool,
    cursor_color: Option<Color>,
    cursor_radius: Option<f64>,
    cursor_height: Option<f64>,
    selection_color: Option<Color>,
}

impl EditableLeaf {
    fn apply_paint(&self, r: &mut RenderEditable) {
        r.set_selection(self.selection);
        r.set_show_cursor(self.show_cursor);
        if let Some(color) = self.cursor_color {
            r.set_cursor_color(color);
        }
        r.set_cursor_radius(self.cursor_radius);
        r.set_cursor_height(self.cursor_height);
        if let Some(color) = self.selection_color {
            r.set_selection_color(color);
        }
    }

    fn paint_differs(&self, r: &RenderEditable) -> bool {
        r.selection() != self.selection
            || r.show_cursor() != self.show_cursor
            || self.cursor_color.is_some_and(|c| c != r.cursor_color())
            || r.cursor_radius() != self.cursor_radius
            || r.cursor_height() != self.cursor_height
            || self.selection_color.is_some_and(|c| c != r.selection_color())
    }
}

impl RenderObjectWidget for EditableLeaf {
    type Render = RenderEditable;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderEditable {
        let mut render = RenderEditable::new(self.config.clone());
        self.apply_paint(&mut render);
        render
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderEditable>) {
        match render.get().map(|r| r.compare(&self.config)) {
            Some(RenderEditableChange::Layout) => {
                let config = self.config.clone();
                render.layout(|r| {
                    r.update_from(config);
                });
            }
            Some(RenderEditableChange::Paint) => {
                let config = self.config.clone();
                let mut relayout = false;
                render.paint(|r| relayout = r.update_from(config) == RenderEditableChange::Layout);
                if relayout {
                    render.layout(|_| {});
                }
            }
            _ => {}
        }
        render.paint_if(|r| self.paint_differs(r), |r| self.apply_paint(r));
    }
}
