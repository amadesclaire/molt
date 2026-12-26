//! Flutter's Material `TextField`: an [`EditableText`] inside an
//! [`InputDecorator`], with the Material selection handles, the floating
//! toolbar for touch and the context menu for the mouse.

use std::rc::Rc;
use std::time::Duration;

use molt_core::{Color, Offset};
use molt_gestures::{PointerButtons, PointerDeviceKind, PointerEvent};
use molt_text::{TextAlign, TextInputFormatter, TextSelection, TextStyle};
use molt_widgets::{
    BuildCx, Callback, EditableText, EditableTextState, EventCx, Focus, FocusHandle, GlobalKey,
    HitTestBehavior, IgnorePointer, IntoWidget, KeyEventKind, KeyEventResult, Listener, LogicalKey,
    MouseCursor, MouseRegion, Overlay, OverlayPortal, OverlayPortalController, Positioned,
    SelectionChangedCause, Stack, State, StateHandle, StatefulWidget, TextEditingController, TextInputAction,
    TextInputType, ValueCallback, Widget,
};

use crate::input_decorator::{InputDecoration, InputDecorator};
use crate::selection_handles::{SelectionHandleType, selection_handle};
use crate::text_selection_toolbar::{
    ContextMenuButtonItem, ContextMenuButtonType, DesktopTextSelectionToolbar, TextSelectionToolbar,
    toolbar_anchors,
};
use crate::theme::Theme;

/// Pointer travel under which a press still counts as a tap. Flutter's
/// `kTouchSlop`.
const TAP_SLOP: f64 = 18.0;
/// Hold time after which a touch press is a long press. Flutter's
/// `kLongPressTimeout`.
const LONG_PRESS: Duration = Duration::from_millis(500);

/// A Material text field. Flutter's `TextField`.
///
/// Uses `controller` and `focus_node` when given, else owns its own. The
/// decoration defaults to [`InputDecoration::new`]; pass `None` with
/// [`decoration`](Self::decoration) for a bare field.
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextField {
    /// The text, owned by the field when `None`.
    pub controller: Option<TextEditingController>,
    /// The first text of the field's own controller (ignored with
    /// `controller`). A molt convenience; Flutter's `TextField` has none.
    pub initial_text: Option<String>,
    /// The focus node, owned by the field when `None`.
    pub focus_node: Option<FocusHandle>,
    /// The decoration around the text, none when `None`.
    pub decoration: Option<InputDecoration>,
    /// The text style, merged over the theme's `body_large` in `on_surface`.
    pub style: Option<TextStyle>,
    /// Horizontal text alignment.
    pub text_align: TextAlign,
    /// Vertical alignment of the input in a taller decorator, -1 (top) to 1.
    pub text_align_vertical: Option<f64>,
    /// The keyboard to ask the platform for.
    pub keyboard_type: Option<TextInputType>,
    /// The action button of the keyboard.
    pub text_input_action: Option<TextInputAction>,
    /// Hides the text behind bullets.
    pub obscure_text: bool,
    /// Refuses edits (selection and copy still work).
    pub read_only: bool,
    /// Whether the field takes input. `None` takes the decoration's
    /// `enabled`.
    pub enabled: Option<bool>,
    /// Takes focus when first built.
    pub autofocus: bool,
    /// Most lines shown, `None` for unlimited. Default 1.
    pub max_lines: Option<usize>,
    /// Fewest lines shown.
    pub min_lines: Option<usize>,
    /// Fills the parent's height.
    pub expands: bool,
    /// Most grapheme clusters, enforced, with a "n/max" counter.
    pub max_length: Option<usize>,
    /// Caret color, the theme's primary (error with an error) when `None`.
    pub cursor_color: Option<Color>,
    /// Caret width. Default 2.
    pub cursor_width: f64,
    /// Caret height, the line height when `None`.
    pub cursor_height: Option<f64>,
    /// Caret corner radius.
    pub cursor_radius: Option<f64>,
    /// Edits applied before each change lands.
    pub input_formatters: Vec<Rc<dyn TextInputFormatter>>,
    /// Called with the text after each user edit.
    pub on_changed: Option<ValueCallback<String>>,
    /// Called with the text when the user submits.
    pub on_submitted: Option<ValueCallback<String>>,
    /// Called when the user submits, before `on_submitted`.
    pub on_editing_complete: Option<Callback>,
    /// Called on each tap on the field.
    pub on_tap: Option<Callback>,
    /// The mouse cursor, the I-beam when `None` (basic when disabled).
    pub mouse_cursor: Option<MouseCursor>,
    /// Whether pointer gestures select, and the toolbar and handles show.
    pub enable_interactive_selection: bool,
}

impl std::fmt::Debug for TextField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextField")
            .field("decoration", &self.decoration)
            .field("obscure_text", &self.obscure_text)
            .field("read_only", &self.read_only)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl Default for TextField {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! field_setters {
    ($($(#[$doc:meta])* $name:ident: $ty:ty),* $(,)?) => {
        impl TextField {
            $(
                $(#[$doc])*
                #[must_use]
                pub fn $name(mut self, value: $ty) -> Self {
                    self.$name = value;
                    self
                }
            )*
        }
    };
}

field_setters! {
    /// Sets [`text_align`](Self::text_align).
    text_align: TextAlign,
    /// Sets [`obscure_text`](Self::obscure_text).
    obscure_text: bool,
    /// Sets [`read_only`](Self::read_only).
    read_only: bool,
    /// Sets [`autofocus`](Self::autofocus).
    autofocus: bool,
    /// Sets [`max_lines`](Self::max_lines).
    max_lines: Option<usize>,
    /// Sets [`expands`](Self::expands).
    expands: bool,
    /// Sets [`cursor_width`](Self::cursor_width).
    cursor_width: f64,
    /// Sets [`enable_interactive_selection`](Self::enable_interactive_selection).
    enable_interactive_selection: bool,
    /// Sets the decoration; `None` for a bare field.
    decoration: Option<InputDecoration>,
}

impl TextField {
    /// A single line field with the default decoration.
    pub fn new() -> Self {
        Self {
            controller: None,
            initial_text: None,
            focus_node: None,
            decoration: Some(InputDecoration::new()),
            style: None,
            text_align: TextAlign::Start,
            text_align_vertical: None,
            keyboard_type: None,
            text_input_action: None,
            obscure_text: false,
            read_only: false,
            enabled: None,
            autofocus: false,
            max_lines: Some(1),
            min_lines: None,
            expands: false,
            max_length: None,
            cursor_color: None,
            cursor_width: 2.0,
            cursor_height: None,
            cursor_radius: None,
            input_formatters: Vec::new(),
            on_changed: None,
            on_submitted: None,
            on_editing_complete: None,
            on_tap: None,
            mouse_cursor: None,
            enable_interactive_selection: true,
        }
    }

    /// Uses `controller` for the text.
    #[must_use]
    pub fn controller(mut self, controller: TextEditingController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Starts the field's own controller with `text`.
    #[must_use]
    pub fn controller_text(mut self, text: impl Into<String>) -> Self {
        self.initial_text = Some(text.into());
        self
    }

    /// Uses `node` for focus.
    #[must_use]
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Sets the decoration.
    #[must_use]
    pub fn with_decoration(mut self, decoration: InputDecoration) -> Self {
        self.decoration = Some(decoration);
        self
    }

    /// Sets the text style.
    #[must_use]
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Enables or disables the field.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = Some(enabled);
        self
    }

    /// Sets the line limits for a multiline field.
    #[must_use]
    pub fn lines(mut self, min_lines: Option<usize>, max_lines: Option<usize>) -> Self {
        self.min_lines = min_lines;
        self.max_lines = max_lines;
        self
    }

    /// Limits the text to `max_length` grapheme clusters, with a counter.
    #[must_use]
    pub fn max_length(mut self, max_length: usize) -> Self {
        self.max_length = Some(max_length);
        self
    }

    /// Sets the keyboard type.
    #[must_use]
    pub fn keyboard_type(mut self, kind: TextInputType) -> Self {
        self.keyboard_type = Some(kind);
        self
    }

    /// Sets the keyboard action.
    #[must_use]
    pub fn text_input_action(mut self, action: TextInputAction) -> Self {
        self.text_input_action = Some(action);
        self
    }

    /// Sets the caret color.
    #[must_use]
    pub fn cursor_color(mut self, color: Color) -> Self {
        self.cursor_color = Some(color);
        self
    }

    /// Adds an input formatter.
    #[must_use]
    pub fn input_formatter(mut self, formatter: impl TextInputFormatter + 'static) -> Self {
        self.input_formatters.push(Rc::new(formatter));
        self
    }

    /// Sets the mouse cursor.
    #[must_use]
    pub fn mouse_cursor(mut self, cursor: MouseCursor) -> Self {
        self.mouse_cursor = Some(cursor);
        self
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, String) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets `on_submitted`.
    #[must_use]
    pub fn on_submitted(mut self, f: impl Fn(&mut EventCx<'_>, String) + 'static) -> Self {
        self.on_submitted = Some(Rc::new(f));
        self
    }

    /// Sets `on_editing_complete`.
    #[must_use]
    pub fn on_editing_complete(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_editing_complete = Some(Rc::new(f));
        self
    }

    /// Sets `on_tap`.
    #[must_use]
    pub fn on_tap(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_tap = Some(Rc::new(f));
        self
    }

    /// Whether the field takes input: `enabled`, else the decoration's.
    pub fn is_enabled(&self) -> bool {
        self.enabled
            .unwrap_or_else(|| self.decoration.as_ref().is_none_or(|d| d.enabled))
    }
}

/// Which toolbar is showing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolbarKind {
    /// The floating toolbar above or below the selection (touch).
    Mobile,
    /// The context menu at a global pointer position (mouse).
    Desktop(Offset),
}

/// A handle drag in progress: which end moves, the endpoint and the
/// pointer when it started.
#[derive(Clone, Copy, Debug)]
struct HandleDrag {
    start_handle: bool,
    endpoint: Offset,
    pointer: Offset,
}

/// The state of a [`TextField`].
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools, reason = "independent interaction flags")]
pub struct TextFieldState {
    controller: Option<TextEditingController>,
    focus: Option<FocusHandle>,
    own_controller: Option<TextEditingController>,
    own_focus: Option<FocusHandle>,
    listening: Option<(TextEditingController, u64)>,
    editable_key: GlobalKey,
    portal: OverlayPortalController,
    focused: bool,
    hovering: bool,
    toolbar: Option<ToolbarKind>,
    handles: bool,
    last_device: PointerDeviceKind,
    down: Option<(Offset, Duration)>,
    overlay_origin: Offset,
    clipboard_has_text: bool,
    drag: Option<HandleDrag>,
}

impl TextFieldState {
    /// The controller in use.
    pub fn controller(&self) -> Option<TextEditingController> {
        self.controller
    }

    /// The focus node in use.
    pub fn focus_node(&self) -> Option<FocusHandle> {
        self.focus
    }

    /// Whether the field has focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether the pointer is over the field.
    pub fn is_hovering(&self) -> bool {
        self.hovering
    }

    /// The toolbar showing, if any.
    pub fn toolbar(&self) -> Option<ToolbarKind> {
        self.toolbar
    }

    /// Whether the selection handles show.
    pub fn handles_visible(&self) -> bool {
        self.handles
    }

    /// The key on the inner [`EditableText`].
    pub fn editable_key(&self) -> GlobalKey {
        self.editable_key
    }
}

impl StatefulWidget for TextField {
    type State = TextFieldState;

    fn create_state(&self) -> TextFieldState {
        TextFieldState {
            controller: None,
            focus: None,
            own_controller: None,
            own_focus: None,
            listening: None,
            editable_key: GlobalKey::new(),
            portal: OverlayPortalController::new(),
            focused: false,
            hovering: false,
            toolbar: None,
            handles: false,
            last_device: PointerDeviceKind::Touch,
            down: None,
            overlay_origin: Offset::ZERO,
            clipboard_has_text: false,
            drag: None,
        }
    }
}

type Handle = StateHandle<TextFieldState>;

/// The field's editable state handle.
fn editable(cx: &impl molt_widgets::OwnerContext, key: GlobalKey) -> Option<StateHandle<EditableTextState>> {
    EditableTextState::handle_of(cx, &key)
}

/// Shows or hides the overlay portal to match the toolbar and handles.
fn sync_portal(cx: &mut EventCx<'_>, handle: Handle) {
    let Some((portal, show)) = handle.read(cx, |s| (s.portal, s.toolbar.is_some() || s.handles)) else {
        return;
    };
    if show {
        portal.show(cx);
    } else {
        portal.hide(cx);
    }
}

/// Hides the toolbar and, with `handles`, the handles.
fn hide(cx: &mut EventCx<'_>, handle: Handle, handles: bool) {
    let changed = handle
        .read(cx, |s| s.toolbar.is_some() || (handles && s.handles))
        .unwrap_or(false);
    if changed {
        handle.set_state(cx, |s| {
            s.toolbar = None;
            if handles {
                s.handles = false;
            }
        });
        sync_portal(cx, handle);
    }
}

/// The global offset of the overlay the toolbar shows in.
fn overlay_origin(cx: &EventCx<'_>, handle: Handle) -> Offset {
    let Some(overlay) = Overlay::of_element(cx, handle.element()) else {
        return Offset::ZERO;
    };
    let owner = cx.owner();
    owner
        .render_object_of(overlay.element())
        .map_or(Offset::ZERO, |id| {
            owner.render_tree().local_to_global(id, Offset::ZERO)
        })
}

/// Shows `kind` of toolbar, with the handles for touch.
fn show_toolbar(cx: &mut EventCx<'_>, handle: Handle, kind: ToolbarKind) {
    let origin = overlay_origin(cx, handle);
    let has_text = cx
        .owner_mut()
        .clipboard()
        .get_text()
        .ok()
        .flatten()
        .is_some_and(|t| !t.is_empty());
    handle.set_state(cx, |s| {
        s.toolbar = Some(kind);
        s.handles = kind == ToolbarKind::Mobile;
        s.overlay_origin = origin;
        s.clipboard_has_text = has_text;
    });
    sync_portal(cx, handle);
}

fn on_pointer_down(cx: &mut EventCx<'_>, handle: Handle, event: &PointerEvent) {
    let mouse = event.device == PointerDeviceKind::Mouse;
    handle.set_state(cx, |s| {
        s.last_device = event.device;
        s.down = Some((event.position, event.time_stamp));
    });
    if mouse && event.buttons.contains(PointerButtons::SECONDARY) {
        // The field opens the context menu itself (`on_context_menu_request`).
        return;
    }
    hide(cx, handle, true);
}

fn on_pointer_up(cx: &mut EventCx<'_>, handle: Handle, widget: &TextField, event: &PointerEvent) {
    let Some(Some((at, time))) = handle.read(cx, |s| s.down) else {
        return;
    };
    handle.set_state(cx, |s| s.down = None);
    let held = event.time_stamp.saturating_sub(time);
    if (event.position - at).distance() > TAP_SLOP
        || (event.device != PointerDeviceKind::Mouse && held >= LONG_PRESS)
    {
        return;
    }
    if event.device == PointerDeviceKind::Mouse && !event.buttons.is_empty() {
        return;
    }
    if let Some(Some(focus)) = handle.read(cx, |s| s.focus)
        && !focus.has_focus(cx)
    {
        focus.request_focus(cx);
    }
    let touch = event.device != PointerDeviceKind::Mouse;
    let has_text = handle
        .read(cx, |s| s.controller.map(|c| !c.text(cx).is_empty()))
        .flatten()
        .unwrap_or(false);
    if touch && has_text && widget.enable_interactive_selection && !widget.read_only {
        // Flutter shows the caret handle after a touch tap on text.
        let origin = overlay_origin(cx, handle);
        handle.set_state(cx, |s| {
            s.handles = true;
            s.overlay_origin = origin;
        });
        sync_portal(cx, handle);
    }
    if let Some(on_tap) = &widget.on_tap {
        on_tap(cx);
    }
}

fn on_selection_changed(cx: &mut EventCx<'_>, handle: Handle, cause: Option<SelectionChangedCause>) {
    match cause {
        Some(SelectionChangedCause::LongPress) => {
            let touch = handle
                .read(cx, |s| s.last_device != PointerDeviceKind::Mouse)
                .unwrap_or(false);
            if touch {
                let origin = overlay_origin(cx, handle);
                handle.set_state(cx, |s| {
                    s.handles = true;
                    s.overlay_origin = origin;
                });
                sync_portal(cx, handle);
            }
        }
        Some(SelectionChangedCause::Keyboard) => hide(cx, handle, true),
        _ => {}
    }
}

/// The editable's render object and the text position under `global`,
/// when `global` lies in the decorator but outside the editable text
/// (inside it, the editable handles its own gestures).
fn position_outside_editable(
    cx: &EventCx<'_>,
    key: GlobalKey,
    global: Offset,
) -> Option<(StateHandle<EditableTextState>, molt_text::TextPosition)> {
    let editable = EditableTextState::handle_of(cx, &key)?;
    let id = editable.read(cx, |s| s.render_id(cx)).flatten()?;
    let tree = cx.owner().render_tree();
    if tree.global_rect(id)?.contains(global) {
        return None;
    }
    let local = tree.global_to_local(id, global)?;
    let position = tree
        .object::<molt_text::RenderEditable>(id)?
        .position_for_point(local);
    Some((editable, position))
}

/// Tap and long press recognizers over the whole decorated field, so the
/// padding, label and affixes act as part of the text: a tap there puts the
/// caret at the nearest text position, a touch long press selects the
/// nearest word and opens the toolbar. Flutter wraps the decorator in its
/// `TextSelectionGestureDetector` the same way.
fn decorator_gestures(handle: Handle, widget: &TextField, key: GlobalKey, child: Widget) -> Widget {
    use molt_gestures::{GestureEvent, LongPressGestureRecognizer, TapGestureRecognizer};
    use molt_widgets::{RawGestureDetector, RecognizerFactory};
    if !widget.is_enabled() {
        return child;
    }
    let tap = RecognizerFactory::new(
        TapGestureRecognizer::new,
        |_: &mut TapGestureRecognizer| {},
        move |cx, event| {
            let GestureEvent::TapUp { details, .. } = event else {
                return false;
            };
            let Some((editable, position)) = position_outside_editable(cx, key, details.global_position)
            else {
                return false;
            };
            let selection = TextSelection::collapsed(position.offset).with_affinity(position.affinity);
            editable.set_selection(cx, selection, SelectionChangedCause::Tap);
            true
        },
    );
    let selectable = widget.enable_interactive_selection;
    let obscured = widget.obscure_text;
    let long_press = RecognizerFactory::new(
        LongPressGestureRecognizer::new,
        |r: &mut LongPressGestureRecognizer| {
            r.settings.supported_devices = Some(vec![
                PointerDeviceKind::Touch,
                PointerDeviceKind::Stylus,
                PointerDeviceKind::InvertedStylus,
                PointerDeviceKind::Unknown,
            ]);
        },
        move |cx, event| {
            if !selectable {
                return false;
            }
            match event {
                GestureEvent::LongPressStart { details, .. } => {
                    let Some((editable, position)) =
                        position_outside_editable(cx, key, details.global_position)
                    else {
                        return false;
                    };
                    let Some(text) = editable
                        .read(cx, EditableTextState::controller)
                        .flatten()
                        .map(|c| c.text(cx))
                    else {
                        return false;
                    };
                    let range = if obscured {
                        0..text.len()
                    } else {
                        molt_text::word_segment_at(&text, position.offset)
                    };
                    editable.set_selection(
                        cx,
                        TextSelection::new(range.start, range.end),
                        SelectionChangedCause::LongPress,
                    );
                    true
                }
                GestureEvent::LongPressEnd { details, .. } => {
                    if position_outside_editable(cx, key, details.global_position).is_some() {
                        on_context_menu(cx, handle, details.global_position);
                    }
                    true
                }
                _ => false,
            }
        },
    );
    RawGestureDetector::new()
        .behavior(HitTestBehavior::Opaque)
        .recognizer(tap)
        .recognizer(long_press)
        .child(child)
        .into_widget()
}

fn on_context_menu(cx: &mut EventCx<'_>, handle: Handle, global: Offset) {
    let mouse = handle
        .read(cx, |s| s.last_device == PointerDeviceKind::Mouse)
        .unwrap_or(false);
    let kind = if mouse {
        ToolbarKind::Desktop(global)
    } else {
        ToolbarKind::Mobile
    };
    show_toolbar(cx, handle, kind);
}

/// The toolbar's buttons for the current value. Flutter's
/// `EditableTextState.contextMenuButtonItems` (cut, copy, paste, select
/// all).
fn toolbar_items(
    cx: &BuildCx<'_>,
    handle: Handle,
    key: GlobalKey,
    read_only: bool,
    obscure: bool,
) -> Vec<ContextMenuButtonItem> {
    let Some(Some(controller)) = handle.read(cx, |s| s.controller) else {
        return Vec::new();
    };
    let value = controller.value(cx);
    let clipboard = handle.read(cx, |s| s.clipboard_has_text).unwrap_or(false);
    let collapsed = value.selection.is_collapsed();
    let all = value.selection.start() == 0 && value.selection.end() == value.text.len();
    let mut items = Vec::new();
    let action = move |kind: ContextMenuButtonType| {
        ContextMenuButtonItem::new(kind, move |cx| {
            let Some(field) = editable(cx, key) else {
                return;
            };
            match kind {
                ContextMenuButtonType::Cut => field.cut_selection(cx),
                ContextMenuButtonType::Copy => field.copy_selection(cx),
                ContextMenuButtonType::Paste => field.paste(cx),
                ContextMenuButtonType::SelectAll => {
                    field.select_all(cx, SelectionChangedCause::Toolbar);
                    return;
                }
            }
            hide(cx, handle, kind != ContextMenuButtonType::Copy);
        })
    };
    if !read_only && !obscure && !collapsed {
        items.push(action(ContextMenuButtonType::Cut));
    }
    if !obscure && !collapsed {
        items.push(action(ContextMenuButtonType::Copy));
    }
    if !read_only && clipboard {
        items.push(action(ContextMenuButtonType::Paste));
    }
    if !value.text.is_empty() && !all {
        items.push(action(ContextMenuButtonType::SelectAll));
    }
    items
}

/// What the overlay portal shows: a barrier that hides everything on a
/// press elsewhere, the handles and the toolbar.
fn overlay_child(cx: &mut BuildCx<'_>, handle: Handle, config: &OverlayConfig) -> Widget {
    let Some((toolbar, handles, origin)) = handle.read(cx, |s| (s.toolbar, s.handles, s.overlay_origin))
    else {
        return molt_widgets::SizedBox::shrink().into_widget();
    };
    let key = config.key;
    let barrier = Listener::new()
        .behavior(HitTestBehavior::Translucent)
        .on_pointer_down(move |cx, _| hide(cx, handle, true));
    let mut children = vec![Positioned::fill(barrier).into_widget()];
    if handles && let Some(field) = editable(cx, key) {
        children.extend(handle_widgets(cx, handle, field, config));
    }
    if let Some(kind) = toolbar {
        let items = toolbar_items(cx, handle, key, config.read_only, config.obscure);
        if !items.is_empty() {
            let bar = match kind {
                ToolbarKind::Desktop(at) => {
                    DesktopTextSelectionToolbar::new(at - origin, items).into_widget()
                }
                ToolbarKind::Mobile => {
                    let points = editable(cx, key)
                        .map(|f| f.selection_endpoints(cx))
                        .unwrap_or_default();
                    let start = points.first().map_or(Offset::ZERO, |p| p.point) - origin;
                    let end = points.last().map_or(Offset::ZERO, |p| p.point) - origin;
                    let (above, below) = toolbar_anchors(start, end, config.line_height);
                    TextSelectionToolbar::new(above, below, items).into_widget()
                }
            };
            children.push(Positioned::fill(bar).into_widget());
        }
    }
    Stack::new(children).into_widget()
}

/// The handles for the current selection: two for a range, one for a caret.
fn handle_widgets(
    cx: &BuildCx<'_>,
    handle: Handle,
    field: StateHandle<EditableTextState>,
    config: &OverlayConfig,
) -> Vec<Widget> {
    let (Some(start), Some(end)) = (field.start_handle_layer_link(cx), field.end_handle_layer_link(cx))
    else {
        return Vec::new();
    };
    let Some(Some(controller)) = handle.read(cx, |s| s.controller) else {
        return Vec::new();
    };
    let selection = controller.selection(cx);
    let color = config.handle_color;
    let line = config.line_height;
    let make = move |link, kind, start_handle: bool| {
        selection_handle(
            link,
            kind,
            color,
            move |cx, pointer| begin_drag(cx, handle, start_handle, pointer),
            move |cx, pointer| update_drag(cx, handle, pointer, line),
            move |cx| {
                handle.set_state(cx, |s| s.drag = None);
            },
        )
    };
    if selection.is_collapsed() {
        if config.read_only {
            return Vec::new();
        }
        return vec![make(end, SelectionHandleType::Collapsed, false)];
    }
    vec![
        make(start, SelectionHandleType::Left, true),
        make(end, SelectionHandleType::Right, false),
    ]
}

fn begin_drag(cx: &mut EventCx<'_>, handle: Handle, start_handle: bool, pointer: Offset) {
    let Some(key) = handle.read(cx, |s| s.editable_key) else {
        return;
    };
    let Some(field) = editable(cx, key) else {
        return;
    };
    let points = field.selection_endpoints(cx);
    let endpoint = if start_handle {
        points.first()
    } else {
        points.last()
    };
    let Some(endpoint) = endpoint.map(|p| p.point) else {
        return;
    };
    handle.set_state(cx, |s| {
        s.drag = Some(HandleDrag {
            start_handle,
            endpoint,
            pointer,
        });
        s.toolbar = None;
    });
}

/// Moves the dragged end to the text position half a line above the
/// handle's endpoint, moved by the pointer. The handles never cross: a
/// move that would collapse or invert the selection is refused.
fn update_drag(cx: &mut EventCx<'_>, handle: Handle, pointer: Offset, line_height: f64) {
    let Some((Some(drag), key, Some(controller))) =
        handle.read(cx, |s| (s.drag, s.editable_key, s.controller))
    else {
        return;
    };
    let Some(field) = editable(cx, key) else {
        return;
    };
    let target = drag.endpoint + (pointer - drag.pointer) - Offset::new(0.0, line_height / 2.0);
    let old = controller.selection(cx);
    let collapsed = old.is_collapsed();
    // Base and extent in visual order: the start handle moves the smaller.
    let moves_base = if collapsed {
        false
    } else {
        (old.base <= old.extent) == drag.start_handle
    };
    let changed = if moves_base {
        field.move_selection_base_to(cx, target)
    } else {
        field.move_selection_extent_to(cx, target)
    };
    if !changed || collapsed {
        if collapsed && changed {
            // A caret handle moves the caret.
            let sel = controller.selection(cx);
            field.set_selection(
                cx,
                TextSelection::collapsed(sel.extent),
                SelectionChangedCause::Drag,
            );
        }
        return;
    }
    let new = controller.selection(cx);
    let crossed = new.is_collapsed() || ((new.base <= new.extent) != (old.base <= old.extent));
    if crossed {
        field.set_selection(cx, old, SelectionChangedCause::Drag);
    }
}

/// What the overlay builder needs from the widget.
#[derive(Clone, Copy, Debug)]
struct OverlayConfig {
    key: GlobalKey,
    read_only: bool,
    obscure: bool,
    handle_color: Color,
    line_height: f64,
}

impl TextFieldState {
    fn listen(&mut self, cx: &mut BuildCx<'_>) {
        let Some(controller) = self.controller else {
            return;
        };
        if self.listening.is_some_and(|(c, _)| c == controller) {
            return;
        }
        if let Some((old, id)) = self.listening.take() {
            old.remove_listener(cx, id);
        }
        let handle: Handle = cx.handle();
        let id = controller.add_listener(cx, move |cx, _| {
            handle.set_state(cx, |_| {});
        });
        self.listening = Some((controller, id));
    }

    /// Picks the widget's controller and focus node, or owned ones.
    fn adopt(&mut self, widget: &TextField, cx: &mut BuildCx<'_>) {
        self.controller = Some(widget.controller.unwrap_or_else(|| {
            let text = widget.initial_text.clone().unwrap_or_default();
            *self
                .own_controller
                .get_or_insert_with(|| cx.create_text_editing_controller(text))
        }));
        self.focus = match widget.focus_node {
            Some(f) => Some(f),
            None => Some(
                *self
                    .own_focus
                    .get_or_insert_with(|| cx.create_focus_node(Some("TextField"))),
            ),
        };
        self.listen(cx);
    }
}

impl State<TextField> for TextFieldState {
    fn init_state(&mut self, widget: &TextField, cx: &mut BuildCx<'_>) {
        self.adopt(widget, cx);
    }

    fn did_update_widget_with_cx(&mut self, old: &TextField, new: &TextField, cx: &mut BuildCx<'_>) {
        if let (Some(old_controller), None) = (old.controller, new.controller)
            && self.own_controller.is_none()
        {
            // Flutter keeps the text in a new local controller.
            let text = old_controller.text(cx);
            self.own_controller = Some(cx.create_text_editing_controller(text));
        }
        self.adopt(new, cx);
        if !new.is_enabled() {
            self.toolbar = None;
            self.handles = false;
            self.portal.hide(cx);
        }
    }

    fn build(&mut self, widget: &TextField, cx: &mut BuildCx<'_>) -> Widget {
        build_field(self, widget, cx)
    }
}

/// The field's text style and line height.
fn text_style(widget: &TextField, theme: &crate::theme::ThemeData, enabled: bool) -> TextStyle {
    let scheme = &theme.color_scheme;
    let color = if enabled {
        scheme.on_surface
    } else {
        scheme.on_surface.scale_alpha(0.38)
    };
    let base = theme.text_theme.body_large.clone().with_color(color);
    match &widget.style {
        Some(style) => base.merge(style),
        None => base,
    }
}

#[allow(clippy::too_many_lines)]
fn build_field(state: &TextFieldState, widget: &TextField, cx: &mut BuildCx<'_>) -> Widget {
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let enabled = widget.is_enabled();
    let handle: Handle = cx.handle();
    let Some(controller) = state.controller else {
        return molt_widgets::SizedBox::shrink().into_widget();
    };
    let value = controller.value(cx);
    let style = text_style(widget, &theme, enabled);
    let line_height = style.font_size.unwrap_or(14.0) * style.height.unwrap_or(1.2);
    let has_error = widget.decoration.as_ref().is_some_and(InputDecoration::has_error);
    let cursor = widget
        .cursor_color
        .unwrap_or(if has_error { scheme.error } else { scheme.primary });

    let mut editable = EditableText::new()
        .controller(controller)
        .cursor_color(cursor)
        .selection_color(scheme.primary.scale_alpha(0.4))
        .multiline(widget.max_lines)
        .on_context_menu_request(move |cx, at| on_context_menu(cx, handle, at))
        .on_selection_changed(move |cx, _, cause| on_selection_changed(cx, handle, cause));
    if let Some(focus) = state.focus {
        editable = editable.focus_node(focus);
    }
    editable.style = style.clone();
    editable.text_align = widget.text_align;
    editable.min_lines = widget.min_lines;
    editable.obscure_text = widget.obscure_text;
    editable.read_only = widget.read_only;
    editable.autofocus = widget.autofocus;
    editable.keyboard_type = widget.keyboard_type;
    editable.text_input_action = widget.text_input_action;
    editable.max_length = widget.max_length;
    editable.input_formatters.clone_from(&widget.input_formatters);
    editable.cursor_width = widget.cursor_width;
    editable.cursor_height = widget.cursor_height;
    editable.cursor_radius = widget.cursor_radius;
    editable.enabled = enabled;
    editable.enable_interactive_selection = widget.enable_interactive_selection;
    editable.mouse_cursor = widget.mouse_cursor.unwrap_or(if enabled {
        MouseCursor::Text
    } else {
        MouseCursor::Basic
    });
    let user_changed = widget.on_changed.clone();
    editable.on_changed = Some(Rc::new(move |cx: &mut EventCx<'_>, text: String| {
        hide(cx, handle, true);
        if let Some(f) = &user_changed {
            f(cx, text);
        }
    }));
    editable.on_submitted.clone_from(&widget.on_submitted);
    editable
        .on_editing_complete
        .clone_from(&widget.on_editing_complete);
    let field: Widget = editable.into_widget().with_key(state.editable_key);

    let decorated = match &widget.decoration {
        Some(decoration) => {
            let mut decoration = decoration.clone();
            if !enabled {
                decoration.enabled = false;
            }
            if let Some(max) = widget.max_length
                && decoration.counter_text.is_none()
                && decoration.counter.is_none()
            {
                decoration.counter_text = Some(format!("{}/{max}", molt_text::grapheme_count(&value.text)));
            }
            let mut decorator = InputDecorator::new(decoration, field)
                .focused(state.focused)
                .hovering(state.hovering && enabled)
                .empty(value.text.is_empty());
            decorator.base_style = Some(style.clone());
            decorator.text_align_vertical = widget.text_align_vertical;
            decorator.expands = widget.expands;
            decorator.into_widget()
        }
        None => field,
    };

    let config = OverlayConfig {
        key: state.editable_key,
        read_only: widget.read_only,
        obscure: widget.obscure_text,
        handle_color: scheme.primary,
        line_height,
    };
    let decorated = decorator_gestures(handle, widget, state.editable_key, decorated);
    let portal = OverlayPortal::new(
        state.portal,
        move |cx| overlay_child(cx, handle, &config),
        decorated,
    );
    let focus = Focus::new(portal)
        .can_request_focus(false)
        .skip_traversal(true)
        .on_focus_change(move |cx, focused| {
            handle.set_state(cx, |s| s.focused = focused);
            if !focused {
                hide(cx, handle, true);
            }
        })
        .on_key_event(move |cx, _, event| {
            let showing = handle.read(cx, |s| s.toolbar.is_some()).unwrap_or(false);
            if showing && event.kind == KeyEventKind::Down && event.logical == LogicalKey::Escape {
                hide(cx, handle, false);
                return KeyEventResult::Handled;
            }
            KeyEventResult::Ignored
        });
    let ignore = IgnorePointer {
        ignoring: !enabled,
        child: Some(focus.into_widget()),
    };
    let tap_widget = widget.clone();
    let pre_listener = Listener::new()
        .behavior(HitTestBehavior::Translucent)
        .on_pointer_down(move |cx, e| {
            if tap_widget.is_enabled() {
                on_pointer_down(cx, handle, e);
            }
        });
    let tap_widget = widget.clone();
    let up_listener = Listener::new()
        .behavior(HitTestBehavior::Translucent)
        .on_pointer_up(move |cx, e| {
            if tap_widget.is_enabled() {
                on_pointer_up(cx, handle, &tap_widget, e);
            }
        });
    let stacked = Stack::new([ignore.into_widget(), Positioned::fill(pre_listener).into_widget()])
        .fit(molt_core::StackFit::Passthrough);
    let mouse = MouseRegion::new()
        .cursor(if enabled {
            MouseCursor::Text
        } else {
            MouseCursor::Defer
        })
        .on_enter(move |cx, _| {
            handle.set_state(cx, |s| s.hovering = true);
        })
        .on_exit(move |cx, _| {
            handle.set_state(cx, |s| s.hovering = false);
        })
        .child(stacked);
    up_listener.child(mouse).into_widget()
}
