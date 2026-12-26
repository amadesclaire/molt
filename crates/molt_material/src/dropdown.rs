//! Flutter's Material 3 `DropdownMenu` (a text field anchoring a menu of
//! entries, with filtering, search highlighting and keyboard navigation)
//! and the classic `DropdownButton` with `DropdownButtonFormField`.

use std::fmt;
use std::rc::Rc;

use molt_core::{
    Alignment, BorderRadius, BoxConstraints, Clip, Color, CrossAxisAlignment, EdgeInsets, Offset, Rect,
};
use molt_paint::Path;
use molt_text::TextOverflow;
use molt_widgets::{
    BuildCx, Column, CompositedTransformFollower, CompositedTransformTarget, ConstrainedBox,
    DefaultTextStyle, ElementId, EventCx, Focus, GlobalKey, HitTestBehavior, IgnorePointer, IntoWidget,
    IntrinsicWidth, KeyEvent, KeyEventKind, KeyEventResult, LayerLink, Listener, LogicalKey, Opacity,
    OverlayPortal, OverlayPortalController, Padding, Positioned, Row, SingleChildScrollView, SizedBox, Stack,
    State, StateHandle, StatefulWidget, Text, TextEditingController, Widget,
};

use crate::form::{AutovalidateMode, FormField};
use crate::icons::{Icon, IconData};
use crate::ink::InkWell;
use crate::input_decorator::{InputDecoration, InputDecorator};
use crate::material::{Material, MaterialType};
use crate::shape::MaterialShape;
use crate::text_field::TextField;
use crate::theme::Theme;

/// Height of a menu item. Flutter's `kMinInteractiveDimension` for
/// `MenuItemButton`.
pub const DROPDOWN_MENU_ITEM_HEIGHT: f64 = 48.0;

/// Vertical padding of a menu. Flutter's `_MenuDefaultsM3.padding`.
pub const MENU_VERTICAL_PADDING: f64 = 8.0;

/// The filled triangle pointing down. Material's `Icons.arrow_drop_down`.
pub fn arrow_drop_down() -> IconData {
    let mut path = Path::new();
    path.move_to(Offset::new(7.0, 10.0));
    path.line_to(Offset::new(12.0, 15.0));
    path.line_to(Offset::new(17.0, 10.0));
    path.close();
    IconData::filled(path)
}

/// The filled triangle pointing up. Material's `Icons.arrow_drop_up`.
pub fn arrow_drop_up() -> IconData {
    let mut path = Path::new();
    path.move_to(Offset::new(7.0, 14.0));
    path.line_to(Offset::new(12.0, 9.0));
    path.line_to(Offset::new(17.0, 14.0));
    path.close();
    IconData::filled(path)
}

/// One choice of a [`DropdownMenu`]. Flutter's `DropdownMenuEntry`.
#[derive(Clone)]
pub struct DropdownMenuEntry<T> {
    /// The value chosen.
    pub value: T,
    /// The text shown in the menu and, once chosen, in the field.
    pub label: String,
    /// An icon before the label.
    pub leading_icon: Option<Widget>,
    /// An icon after the label.
    pub trailing_icon: Option<Widget>,
    /// Whether it can be chosen.
    pub enabled: bool,
}

impl<T: fmt::Debug> fmt::Debug for DropdownMenuEntry<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DropdownMenuEntry")
            .field("value", &self.value)
            .field("label", &self.label)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl<T> DropdownMenuEntry<T> {
    /// An enabled entry.
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            leading_icon: None,
            trailing_icon: None,
            enabled: true,
        }
    }

    /// Sets the leading icon.
    #[must_use]
    pub fn leading_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.leading_icon = Some(icon.into_widget());
        self
    }

    /// Enables or disables the entry.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Called with the chosen value.
pub type SelectedCallback<T> = Rc<dyn Fn(&mut EventCx<'_>, Option<T>)>;

/// A Material 3 dropdown menu: a text field showing the choice, with a menu
/// of entries below it. Flutter's `DropdownMenu`.
#[allow(clippy::struct_excessive_bools, reason = "Flutter's flags")]
pub struct DropdownMenu<T: Clone + PartialEq + 'static> {
    /// The choices.
    pub entries: Vec<DropdownMenuEntry<T>>,
    /// The entry chosen at first.
    pub initial_selection: Option<T>,
    /// The field's text, owned by the menu when `None`.
    pub controller: Option<TextEditingController>,
    /// The field's label.
    pub label: Option<String>,
    /// The field's hint.
    pub hint_text: Option<String>,
    /// The field's helper text.
    pub helper_text: Option<String>,
    /// The field's error text.
    pub error_text: Option<String>,
    /// The field's width; the widest entry when `None`.
    pub width: Option<f64>,
    /// The menu's most height; the room below the field when `None`.
    pub menu_height: Option<f64>,
    /// An icon at the start of the field.
    pub leading_icon: Option<Widget>,
    /// Shows only the entries whose label contains the typed text.
    pub enable_filter: bool,
    /// Highlights the first entry whose label contains the typed text.
    pub enable_search: bool,
    /// Whether the menu can be used.
    pub enabled: bool,
    /// A filled field instead of an outlined one.
    pub filled: bool,
    /// Called with the chosen value.
    pub on_selected: Option<SelectedCallback<T>>,
}

impl<T: Clone + PartialEq + 'static> Clone for DropdownMenu<T> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            initial_selection: self.initial_selection.clone(),
            controller: self.controller,
            label: self.label.clone(),
            hint_text: self.hint_text.clone(),
            helper_text: self.helper_text.clone(),
            error_text: self.error_text.clone(),
            width: self.width,
            menu_height: self.menu_height,
            leading_icon: self.leading_icon.clone(),
            enable_filter: self.enable_filter,
            enable_search: self.enable_search,
            enabled: self.enabled,
            filled: self.filled,
            on_selected: self.on_selected.clone(),
        }
    }
}

impl<T: Clone + PartialEq + 'static> fmt::Debug for DropdownMenu<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DropdownMenu")
            .field("entries", &self.entries.len())
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> DropdownMenu<T> {
    /// A menu of `entries`.
    pub fn new(entries: Vec<DropdownMenuEntry<T>>) -> Self {
        Self {
            entries,
            initial_selection: None,
            controller: None,
            label: None,
            hint_text: None,
            helper_text: None,
            error_text: None,
            width: None,
            menu_height: None,
            leading_icon: None,
            enable_filter: false,
            enable_search: true,
            enabled: true,
            filled: false,
            on_selected: None,
        }
    }

    /// Sets the first choice.
    #[must_use]
    pub fn initial_selection(mut self, value: T) -> Self {
        self.initial_selection = Some(value);
        self
    }

    /// Uses `controller` for the field's text.
    #[must_use]
    pub fn controller(mut self, controller: TextEditingController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the label.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the hint.
    #[must_use]
    pub fn hint_text(mut self, hint: impl Into<String>) -> Self {
        self.hint_text = Some(hint.into());
        self
    }

    /// Sets the width.
    #[must_use]
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets the menu's most height.
    #[must_use]
    pub fn menu_height(mut self, height: f64) -> Self {
        self.menu_height = Some(height);
        self
    }

    /// Turns filtering on or off.
    #[must_use]
    pub fn enable_filter(mut self, enable: bool) -> Self {
        self.enable_filter = enable;
        self
    }

    /// Turns search highlighting on or off.
    #[must_use]
    pub fn enable_search(mut self, enable: bool) -> Self {
        self.enable_search = enable;
        self
    }

    /// Enables or disables the menu.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Uses a filled field.
    #[must_use]
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// Sets the leading icon.
    #[must_use]
    pub fn leading_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.leading_icon = Some(icon.into_widget());
        self
    }

    /// Sets `on_selected`.
    #[must_use]
    pub fn on_selected(mut self, f: impl Fn(&mut EventCx<'_>, Option<T>) + 'static) -> Self {
        self.on_selected = Some(Rc::new(f));
        self
    }
}

/// The state of a [`DropdownMenu`].
#[derive(Debug)]
pub struct DropdownMenuState<T> {
    own: Option<TextEditingController>,
    portal: OverlayPortalController,
    link: LayerLink,
    field_key: GlobalKey,
    open: bool,
    highlighted: Option<usize>,
    filter: Option<String>,
    selected: Option<T>,
    field_rect: Rect,
    menu_max_height: f64,
    arrow_down_seen: bool,
}

impl<T> DropdownMenuState<T> {
    /// Whether the menu is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The index (in the shown entries) of the highlighted entry.
    pub fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }

    /// The chosen value.
    pub fn selected(&self) -> Option<&T> {
        self.selected.as_ref()
    }
}

impl<T: Clone + PartialEq + 'static> StatefulWidget for DropdownMenu<T> {
    type State = DropdownMenuState<T>;

    fn create_state(&self) -> DropdownMenuState<T> {
        DropdownMenuState {
            own: None,
            portal: OverlayPortalController::new(),
            link: LayerLink::new(),
            field_key: GlobalKey::new(),
            open: false,
            highlighted: None,
            filter: None,
            selected: self.initial_selection.clone(),
            field_rect: Rect::ZERO,
            menu_max_height: f64::INFINITY,
            arrow_down_seen: false,
        }
    }
}

type MenuHandle<T> = StateHandle<DropdownMenuState<T>>;

fn widget_of<T: Clone + PartialEq + 'static>(
    cx: &EventCx<'_>,
    handle: MenuHandle<T>,
) -> Option<DropdownMenu<T>> {
    cx.owner()
        .widget(handle.element())?
        .downcast_ref::<DropdownMenu<T>>()
        .cloned()
}

/// The global rect of the element carrying `key`.
pub(crate) fn keyed_rect(cx: &EventCx<'_>, key: GlobalKey) -> Option<Rect> {
    let owner = cx.owner();
    let element = owner.element_for(&key)?;
    let id = owner.render_object_of(element)?;
    owner.render_tree().global_rect(id)
}

/// The global rect of the screen (the root render object).
pub(crate) fn screen_rect(cx: &EventCx<'_>, element: ElementId) -> Rect {
    let owner = cx.owner();
    let mut root = element;
    while let Some(parent) = owner.parent(root) {
        root = parent;
    }
    owner
        .render_object_of(root)
        .and_then(|id| owner.render_tree().global_rect(id))
        .unwrap_or(Rect::from_ltrb(0.0, 0.0, f64::INFINITY, f64::INFINITY))
}

/// The entries shown for the current filter, with their index in
/// `entries`.
fn shown<T: Clone + PartialEq + 'static>(widget: &DropdownMenu<T>, filter: Option<&str>) -> Vec<usize> {
    let query = filter.filter(|_| widget.enable_filter).map(str::to_lowercase);
    widget
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            query
                .as_ref()
                .is_none_or(|q| e.label.to_lowercase().contains(q.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

fn controller_of<T: Clone + PartialEq + 'static>(
    widget: &DropdownMenu<T>,
    state: &DropdownMenuState<T>,
) -> Option<TextEditingController> {
    widget.controller.or(state.own)
}

fn open_menu<T: Clone + PartialEq + 'static>(cx: &mut EventCx<'_>, handle: MenuHandle<T>) {
    let Some(widget) = widget_of(cx, handle) else {
        return;
    };
    if !widget.enabled {
        return;
    }
    let Some((key, portal)) = handle.read(cx, |s| (s.field_key, s.portal)) else {
        return;
    };
    let rect = keyed_rect(cx, key).unwrap_or(Rect::ZERO);
    let screen = screen_rect(cx, handle.element());
    let room = (screen.bottom - rect.bottom - MENU_VERTICAL_PADDING).max(DROPDOWN_MENU_ITEM_HEIGHT);
    let max_height = widget.menu_height.unwrap_or(room);
    // Like Flutter's build-time search: the entry matching the field's
    // text (the current selection, usually) opens highlighted.
    let text = handle
        .read(cx, |s| controller_of(&widget, s))
        .flatten()
        .map(|c| c.text(cx).to_lowercase())
        .unwrap_or_default();
    let highlighted = (widget.enable_search && !text.is_empty())
        .then(|| {
            widget
                .entries
                .iter()
                .position(|e| e.label.to_lowercase().contains(&text))
        })
        .flatten();
    handle.set_state(cx, |s| {
        s.open = true;
        s.field_rect = rect;
        s.menu_max_height = max_height;
        s.highlighted = highlighted;
    });
    portal.show(cx);
}

fn close_menu<T: Clone + PartialEq + 'static>(cx: &mut EventCx<'_>, handle: MenuHandle<T>) {
    let Some(portal) = handle.read(cx, |s| s.portal) else {
        return;
    };
    handle.set_state(cx, |s| {
        s.open = false;
        s.highlighted = None;
        s.filter = None;
    });
    portal.hide(cx);
}

fn select<T: Clone + PartialEq + 'static>(cx: &mut EventCx<'_>, handle: MenuHandle<T>, index: usize) {
    let Some(widget) = widget_of(cx, handle) else {
        return;
    };
    let Some(entry) = widget.entries.get(index).filter(|e| e.enabled) else {
        return;
    };
    let Some(Some(controller)) = handle.read(cx, |s| controller_of(&widget, s)) else {
        return;
    };
    controller.set_text(cx, entry.label.clone());
    let end = entry.label.len();
    controller.set_selection(cx, molt_text::TextSelection::collapsed(end));
    let value = entry.value.clone();
    handle.set_state(cx, |s| s.selected = Some(value.clone()));
    close_menu(cx, handle);
    if let Some(f) = &widget.on_selected {
        f(cx, Some(value));
    }
}

/// Moves the highlight by `step` over the enabled shown entries, opening
/// the menu first.
fn move_highlight<T: Clone + PartialEq + 'static>(cx: &mut EventCx<'_>, handle: MenuHandle<T>, step: isize) {
    let Some(widget) = widget_of(cx, handle) else {
        return;
    };
    if !handle.read(cx, |s| s.open).unwrap_or(false) {
        open_menu(cx, handle);
    }
    let Some((filter, current)) = handle.read(cx, |s| (s.filter.clone(), s.highlighted)) else {
        return;
    };
    let shown = shown(&widget, filter.as_deref());
    let enabled: Vec<usize> = (0..shown.len())
        .filter(|&i| widget.entries[shown[i]].enabled)
        .collect();
    if enabled.is_empty() {
        return;
    }
    let position = current.and_then(|c| enabled.iter().position(|&i| i == c));
    let len = isize::try_from(enabled.len()).unwrap_or(isize::MAX);
    let next = match position {
        None if step > 0 => 0,
        None => enabled.len() - 1,
        Some(p) => usize::try_from((isize::try_from(p).unwrap_or(0) + step).rem_euclid(len)).unwrap_or(0),
    };
    let index = enabled[next];
    handle.set_state(cx, |s| s.highlighted = Some(index));
    // Flutter shows the highlighted label in the field.
    if let Some(Some(controller)) = handle.read(cx, |s| controller_of(&widget, s)) {
        let label = widget.entries[shown[index]].label.clone();
        let end = label.len();
        controller.set_text(cx, label);
        controller.set_selection(cx, molt_text::TextSelection::collapsed(end));
    }
}

fn on_text_changed<T: Clone + PartialEq + 'static>(cx: &mut EventCx<'_>, handle: MenuHandle<T>, text: &str) {
    let Some(widget) = widget_of(cx, handle) else {
        return;
    };
    let query = text.to_lowercase();
    let filter = Some(text.to_owned());
    let shown = shown(&widget, filter.as_deref());
    let highlighted = if widget.enable_search && !query.is_empty() {
        shown
            .iter()
            .position(|&i| widget.entries[i].label.to_lowercase().contains(&query))
    } else {
        None
    };
    handle.set_state(cx, |s| {
        s.filter = filter;
        s.highlighted = highlighted;
    });
    if !handle.read(cx, |s| s.open).unwrap_or(false) {
        open_menu(cx, handle);
    }
}

fn on_submit<T: Clone + PartialEq + 'static>(cx: &mut EventCx<'_>, handle: MenuHandle<T>) {
    let Some(widget) = widget_of(cx, handle) else {
        return;
    };
    let Some((open, highlighted, filter)) = handle.read(cx, |s| (s.open, s.highlighted, s.filter.clone()))
    else {
        return;
    };
    if open && let Some(h) = highlighted {
        let shown = shown(&widget, filter.as_deref());
        if let Some(&index) = shown.get(h) {
            select(cx, handle, index);
            return;
        }
    }
    close_menu(cx, handle);
}

/// Arrow keys and Escape. The field's editing shortcuts consume arrow key
/// presses (molt has no `Action.overridable`), so an arrow whose press the
/// field took acts on its release.
fn on_key<T: Clone + PartialEq + 'static>(
    cx: &mut EventCx<'_>,
    handle: MenuHandle<T>,
    event: &KeyEvent,
) -> KeyEventResult {
    let step = match event.logical {
        LogicalKey::ArrowDown => 1,
        LogicalKey::ArrowUp => -1,
        LogicalKey::Escape => {
            if event.kind == KeyEventKind::Down && handle.read(cx, |s| s.open).unwrap_or(false) {
                close_menu(cx, handle);
                return KeyEventResult::Handled;
            }
            return KeyEventResult::Ignored;
        }
        _ => return KeyEventResult::Ignored,
    };
    match event.kind {
        KeyEventKind::Down | KeyEventKind::Repeat => {
            handle.set_state(cx, |s| s.arrow_down_seen = true);
            move_highlight(cx, handle, step);
            KeyEventResult::Handled
        }
        KeyEventKind::Up => {
            let seen = handle.read(cx, |s| s.arrow_down_seen).unwrap_or(false);
            handle.set_state(cx, |s| s.arrow_down_seen = false);
            if !seen {
                move_highlight(cx, handle, step);
            }
            KeyEventResult::Handled
        }
    }
}

impl<T: Clone + PartialEq + 'static> State<DropdownMenu<T>> for DropdownMenuState<T> {
    fn init_state(&mut self, widget: &DropdownMenu<T>, cx: &mut BuildCx<'_>) {
        let label = widget
            .initial_selection
            .as_ref()
            .and_then(|v| widget.entries.iter().find(|e| &e.value == v))
            .map(|e| e.label.clone())
            .unwrap_or_default();
        match widget.controller {
            Some(c) => {
                if !label.is_empty() {
                    c.set_text(cx, label);
                }
            }
            None => self.own = Some(cx.create_text_editing_controller(label)),
        }
    }

    fn build(&mut self, widget: &DropdownMenu<T>, cx: &mut BuildCx<'_>) -> Widget {
        let handle: MenuHandle<T> = cx.handle();
        let Some(controller) = controller_of(widget, self) else {
            return SizedBox::shrink().into_widget();
        };
        let field = menu_field(widget, self, handle, controller);
        let sized = match widget.width {
            Some(w) => SizedBox::from_options(Some(w), None).child(field).into_widget(),
            None => intrinsic_width(widget, field),
        };
        let target = CompositedTransformTarget::new(self.link).child(sized);
        let w = widget.clone();
        let portal = OverlayPortal::new(self.portal, move |cx| menu_overlay(cx, handle, &w), target);
        Focus::new(portal)
            .can_request_focus(false)
            .skip_traversal(true)
            .on_key_event(move |cx, _, event| on_key(cx, handle, event))
            .on_focus_change(move |cx, focused| {
                if !focused {
                    close_menu(cx, handle);
                }
            })
            .into_widget()
    }
}

fn menu_field<T: Clone + PartialEq + 'static>(
    widget: &DropdownMenu<T>,
    state: &DropdownMenuState<T>,
    handle: MenuHandle<T>,
    controller: TextEditingController,
) -> Widget {
    let arrow = if state.open {
        arrow_drop_up()
    } else {
        arrow_drop_down()
    };
    let mut decoration = if widget.filled {
        InputDecoration::filled_variant()
    } else {
        InputDecoration::outlined()
    }
    .suffix_icon(Icon::new(arrow));
    decoration.label_text.clone_from(&widget.label);
    decoration.hint_text.clone_from(&widget.hint_text);
    decoration.helper_text.clone_from(&widget.helper_text);
    decoration.error_text.clone_from(&widget.error_text);
    decoration.prefix_icon.clone_from(&widget.leading_icon);
    let editable = widget.enable_filter || widget.enable_search;
    let mut field = TextField::new()
        .controller(controller)
        .with_decoration(decoration)
        .enabled(widget.enabled)
        .read_only(!editable)
        .on_tap(move |cx| {
            if handle.read(cx, |s| s.open).unwrap_or(false) {
                close_menu(cx, handle);
            } else {
                open_menu(cx, handle);
            }
        })
        .on_changed(move |cx, text| on_text_changed(cx, handle, &text))
        .on_editing_complete(move |cx| on_submit(cx, handle));
    field.enable_interactive_selection = editable;
    field.into_widget().with_key(state.field_key)
}

/// Sizes the field to its widest entry: the field and hidden, zero high
/// copies of each label (with room for the padding and the arrow) in an
/// intrinsic width column.
fn intrinsic_width<T: Clone + PartialEq + 'static>(widget: &DropdownMenu<T>, field: Widget) -> Widget {
    let lead = if widget.leading_icon.is_some() { 52.0 } else { 16.0 };
    let mut children = vec![field];
    for entry in &widget.entries {
        let row = Row::new([
            SizedBox::new(lead, 0.0).into_widget(),
            DefaultTextStyle::new(
                molt_text::TextStyle::new()
                    .with_font_size(16.0)
                    .with_letter_spacing(0.5),
                Text::new(entry.label.clone()).max_lines(1),
            )
            .into_widget(),
            SizedBox::new(48.0, 0.0).into_widget(),
        ]);
        children.push(
            SizedBox::from_options(None, Some(0.0))
                .child(Opacity::new(0.0).child(IgnorePointer {
                    ignoring: true,
                    child: Some(row.into_widget()),
                }))
                .into_widget(),
        );
    }
    IntrinsicWidth::new()
        .child(
            Column::new(children)
                .main_axis_size(molt_core::MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .into_widget()
}

/// The open menu: a barrier closing it on presses outside the field and
/// the menu, and the entries below the field.
fn menu_overlay<T: Clone + PartialEq + 'static>(
    cx: &mut BuildCx<'_>,
    handle: MenuHandle<T>,
    widget: &DropdownMenu<T>,
) -> Widget {
    let Some((field_rect, max_height, highlighted, filter, link)) = handle.read(cx, |s| {
        (
            s.field_rect,
            s.menu_max_height,
            s.highlighted,
            s.filter.clone(),
            s.link,
        )
    }) else {
        return SizedBox::shrink().into_widget();
    };
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let barrier = Listener::new()
        .behavior(HitTestBehavior::Translucent)
        .on_pointer_down(move |cx, e| {
            if !field_rect.contains(e.position) {
                close_menu(cx, handle);
            }
        });
    let style = theme.text_theme.label_large.clone().with_color(scheme.on_surface);
    let items: Vec<Widget> = shown(widget, filter.as_deref())
        .into_iter()
        .enumerate()
        .map(|(position, index)| {
            let entry = &widget.entries[index];
            menu_item(
                entry.label.clone(),
                entry.leading_icon.clone(),
                entry.trailing_icon.clone(),
                entry.enabled,
                highlighted == Some(position),
                style.clone(),
                scheme.on_surface,
                move |cx| select(cx, handle, index),
            )
        })
        .collect();
    let menu = menu_surface(&theme, field_rect.width(), max_height, items);
    let follower = CompositedTransformFollower::new(link)
        .anchors(Alignment::BOTTOM_LEFT, Alignment::TOP_LEFT)
        .show_when_unlinked(false)
        .child(menu);
    Stack::new([Positioned::fill(barrier).into_widget(), follower.into_widget()]).into_widget()
}

/// The menu's Material: surface container, elevation 3, radius 4, 8 above
/// and below the items, scrolling past `max_height`. Flutter's
/// `_MenuDefaultsM3`.
pub(crate) fn menu_surface(
    theme: &crate::theme::ThemeData,
    width: f64,
    max_height: f64,
    items: Vec<Widget>,
) -> Widget {
    let column = Column::new(items).cross_axis_alignment(CrossAxisAlignment::Stretch);
    SizedBox::from_options(Some(width), None)
        .child(
            Material::of_type(MaterialType::Card)
                .color(theme.color_scheme.surface_container)
                .elevation(3.0)
                .shape(MaterialShape::RoundedRectangle(BorderRadius::circular(4.0)))
                .clip_behavior(Clip::AntiAlias)
                .child(
                    ConstrainedBox::new(BoxConstraints::new(0.0, f64::INFINITY, 0.0, max_height)).child(
                        SingleChildScrollView::new(
                            Padding::new(EdgeInsets::symmetric(0.0, MENU_VERTICAL_PADDING)).child(column),
                        ),
                    ),
                ),
        )
        .into_widget()
}

/// One 48 high menu row. Flutter's `MenuItemButton` with the M3 defaults
/// (12 side padding, label large, on surface; the keyboard highlight is an
/// on surface 12% layer).
#[allow(clippy::too_many_arguments)]
pub(crate) fn menu_item(
    label: String,
    leading: Option<Widget>,
    trailing: Option<Widget>,
    enabled: bool,
    highlighted: bool,
    style: molt_text::TextStyle,
    on_surface: Color,
    on_tap: impl Fn(&mut EventCx<'_>) + 'static,
) -> Widget {
    let color = if enabled {
        on_surface
    } else {
        on_surface.scale_alpha(0.38)
    };
    let mut row: Vec<Widget> = Vec::new();
    let icon_theme = crate::icon_theme::IconThemeData::new()
        .with_color(color)
        .with_size(24.0);
    if let Some(icon) = leading {
        row.push(crate::icon_theme::IconTheme::merge(icon_theme, icon).into_widget());
        row.push(SizedBox::new(12.0, 0.0).into_widget());
    }
    row.push(
        molt_widgets::Expanded::new(
            Text::new(label)
                .style(style.with_color(color))
                .max_lines(1)
                .overflow(TextOverflow::Ellipsis),
        )
        .into_widget(),
    );
    if let Some(icon) = trailing {
        row.push(SizedBox::new(12.0, 0.0).into_widget());
        row.push(crate::icon_theme::IconTheme::merge(icon_theme, icon).into_widget());
    }
    let content = SizedBox::from_options(None, Some(DROPDOWN_MENU_ITEM_HEIGHT)).child(
        Padding::new(EdgeInsets::symmetric(12.0, 0.0))
            .child(Row::new(row).cross_axis_alignment(CrossAxisAlignment::Center)),
    );
    let background = if highlighted {
        on_surface.scale_alpha(0.12)
    } else {
        Color::TRANSPARENT
    };
    let ink = InkWell::new()
        .overlay_color(crate::buttons::state_layer(on_surface))
        .child(content);
    let ink = if enabled { ink.on_tap(on_tap) } else { ink };
    Material::new().color(background).child(ink).into_widget()
}

// ---------------------------------------------------------------------------
// Classic DropdownButton.

/// One item of a [`DropdownButton`]. Flutter's `DropdownMenuItem`.
#[derive(Clone)]
pub struct DropdownMenuItem<T> {
    /// The value chosen.
    pub value: T,
    /// What the item shows.
    pub child: Widget,
    /// Whether it can be chosen.
    pub enabled: bool,
}

impl<T: fmt::Debug> fmt::Debug for DropdownMenuItem<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DropdownMenuItem")
            .field("value", &self.value)
            .finish_non_exhaustive()
    }
}

impl<T> DropdownMenuItem<T> {
    /// An item showing `child`.
    pub fn new<M>(value: T, child: impl IntoWidget<M>) -> Self {
        Self {
            value,
            child: child.into_widget(),
            enabled: true,
        }
    }
}

/// The classic dropdown: the selected item and an arrow; a tap opens a menu
/// of the items below it. Flutter's `DropdownButton` (the menu opens below
/// the button instead of over it, see the crate notes).
pub struct DropdownButton<T: Clone + PartialEq + 'static> {
    /// The items.
    pub items: Vec<DropdownMenuItem<T>>,
    /// The selected value.
    pub value: Option<T>,
    /// Shown when nothing is selected.
    pub hint: Option<Widget>,
    /// Called with the chosen value; `None` disables the button.
    pub on_changed: Option<SelectedCallback<T>>,
    /// Draws the underline (Flutter's default); off inside a decorator.
    pub underline: bool,
    /// Stretches to the parent's width.
    pub is_expanded: bool,
}

impl<T: Clone + PartialEq + 'static> Clone for DropdownButton<T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            value: self.value.clone(),
            hint: self.hint.clone(),
            on_changed: self.on_changed.clone(),
            underline: self.underline,
            is_expanded: self.is_expanded,
        }
    }
}

impl<T: Clone + PartialEq + 'static> fmt::Debug for DropdownButton<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DropdownButton")
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> DropdownButton<T> {
    /// A button over `items` showing `value`.
    pub fn new(items: Vec<DropdownMenuItem<T>>, value: Option<T>) -> Self {
        Self {
            items,
            value,
            hint: None,
            on_changed: None,
            underline: true,
            is_expanded: false,
        }
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, Option<T>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets the hint.
    #[must_use]
    pub fn hint<M>(mut self, hint: impl IntoWidget<M>) -> Self {
        self.hint = Some(hint.into_widget());
        self
    }
}

/// The state of a [`DropdownButton`].
#[derive(Debug)]
pub struct DropdownButtonState {
    portal: OverlayPortalController,
    link: LayerLink,
    key: GlobalKey,
    rect: Rect,
}

impl DropdownButtonState {
    /// Whether the menu is open.
    pub fn is_open(&self, cx: &impl molt_widgets::OwnerContext) -> bool {
        self.portal.is_showing(cx)
    }
}

impl<T: Clone + PartialEq + 'static> StatefulWidget for DropdownButton<T> {
    type State = DropdownButtonState;

    fn create_state(&self) -> DropdownButtonState {
        DropdownButtonState {
            portal: OverlayPortalController::new(),
            link: LayerLink::new(),
            key: GlobalKey::new(),
            rect: Rect::ZERO,
        }
    }
}

impl<T: Clone + PartialEq + 'static> State<DropdownButton<T>> for DropdownButtonState {
    fn build(&mut self, widget: &DropdownButton<T>, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = theme.color_scheme;
        let handle: StateHandle<DropdownButtonState> = cx.handle();
        let enabled = widget.on_changed.is_some();
        let shown = widget
            .value
            .as_ref()
            .and_then(|v| widget.items.iter().find(|i| &i.value == v))
            .map(|i| i.child.clone())
            .or_else(|| widget.hint.clone())
            .unwrap_or_else(|| SizedBox::shrink().into_widget());
        let color = if enabled {
            scheme.on_surface
        } else {
            scheme.on_surface.scale_alpha(0.38)
        };
        let icon_color = if enabled {
            scheme.on_surface_variant
        } else {
            scheme.on_surface.scale_alpha(0.38)
        };
        let label: Widget = if widget.is_expanded {
            molt_widgets::Expanded::new(shown).into_widget()
        } else {
            shown
        };
        let content = DefaultTextStyle::new(
            theme.text_theme.body_large.clone().with_color(color),
            SizedBox::from_options(None, Some(DROPDOWN_MENU_ITEM_HEIGHT)).child(
                Row::new([
                    label,
                    Icon::new(arrow_drop_down()).color(icon_color).into_widget(),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Center),
            ),
        );
        let underline = widget.underline;
        let decorated: Widget = if underline {
            // Flutter's default underline: 1 px at the bottom.
            Column::new([
                content.into_widget(),
                molt_widgets::ColoredBox::new(scheme.outline_variant)
                    .child(SizedBox::from_options(None, Some(1.0)))
                    .into_widget(),
            ])
            .main_axis_size(molt_core::MainAxisSize::Min)
            .into_widget()
        } else {
            content.into_widget()
        };
        let key = self.key;
        let ink = InkWell::new().child(decorated);
        let ink = if enabled {
            ink.on_tap(move |cx| {
                let rect = keyed_rect(cx, key).unwrap_or(Rect::ZERO);
                handle.set_state(cx, |s| s.rect = rect);
                if let Some(p) = handle.read(cx, |s| s.portal) {
                    p.show(cx);
                }
            })
        } else {
            ink
        };
        let target = CompositedTransformTarget::new(self.link).child(ink.into_widget().with_key(self.key));
        let w = widget.clone();
        OverlayPortal::new(self.portal, move |cx| button_menu(cx, handle, &w), target).into_widget()
    }
}

fn button_menu<T: Clone + PartialEq + 'static>(
    cx: &mut BuildCx<'_>,
    handle: StateHandle<DropdownButtonState>,
    widget: &DropdownButton<T>,
) -> Widget {
    let Some((rect, link, portal)) = handle.read(cx, |s| (s.rect, s.link, s.portal)) else {
        return SizedBox::shrink().into_widget();
    };
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let barrier = Listener::new()
        .behavior(HitTestBehavior::Translucent)
        .on_pointer_down(move |cx, _| portal.hide(cx));
    let style = theme.text_theme.body_large.clone().with_color(scheme.on_surface);
    let items: Vec<Widget> = widget
        .items
        .iter()
        .map(|item| {
            let value = item.value.clone();
            let on_changed = widget.on_changed.clone();
            let selected = widget.value.as_ref() == Some(&item.value);
            let content = DefaultTextStyle::new(
                style.clone(),
                SizedBox::from_options(None, Some(DROPDOWN_MENU_ITEM_HEIGHT)).child(
                    Padding::new(EdgeInsets::symmetric(12.0, 0.0)).child(Align::left(item.child.clone())),
                ),
            );
            let background = if selected {
                scheme.on_surface.scale_alpha(0.12)
            } else {
                Color::TRANSPARENT
            };
            let well = InkWell::new().child(content);
            let well = if item.enabled {
                well.on_tap(move |cx| {
                    portal.hide(cx);
                    if let Some(f) = &on_changed {
                        f(cx, Some(value.clone()));
                    }
                })
            } else {
                well
            };
            Material::new().color(background).child(well).into_widget()
        })
        .collect();
    let menu = menu_surface(&theme, rect.width().max(112.0), f64::INFINITY, items);
    let follower = CompositedTransformFollower::new(link)
        .anchors(Alignment::BOTTOM_LEFT, Alignment::TOP_LEFT)
        .show_when_unlinked(false)
        .child(menu);
    Stack::new([Positioned::fill(barrier).into_widget(), follower.into_widget()]).into_widget()
}

/// Aligns a child at the start, vertically centered.
struct Align;

impl Align {
    fn left(child: Widget) -> Widget {
        molt_widgets::Align::new(Alignment::CENTER_LEFT)
            .child(child)
            .into_widget()
    }
}

/// A [`DropdownButton`] in an [`InputDecorator`], as a form field of `T`.
/// Flutter's `DropdownButtonFormField`.
pub struct DropdownButtonFormField<T: Clone + PartialEq + 'static> {
    /// The items.
    pub items: Vec<DropdownMenuItem<T>>,
    /// The first value.
    pub initial_value: Option<T>,
    /// The decoration; the error comes from validation.
    pub decoration: InputDecoration,
    /// Called with the chosen value.
    pub on_changed: Option<SelectedCallback<T>>,
    /// Checks the value.
    pub validator: Option<crate::form::FormFieldValidator<T>>,
    /// Receives the value on save.
    pub on_saved: Option<crate::form::FormFieldSetter<T>>,
    /// When the field validates on its own.
    pub autovalidate_mode: AutovalidateMode,
}

impl<T: Clone + PartialEq + 'static> Clone for DropdownButtonFormField<T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            initial_value: self.initial_value.clone(),
            decoration: self.decoration.clone(),
            on_changed: self.on_changed.clone(),
            validator: self.validator.clone(),
            on_saved: self.on_saved.clone(),
            autovalidate_mode: self.autovalidate_mode,
        }
    }
}

impl<T: Clone + PartialEq + 'static> fmt::Debug for DropdownButtonFormField<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DropdownButtonFormField")
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> DropdownButtonFormField<T> {
    /// A form field over `items`.
    pub fn new(items: Vec<DropdownMenuItem<T>>) -> Self {
        Self {
            items,
            initial_value: None,
            decoration: InputDecoration::new(),
            on_changed: None,
            validator: None,
            on_saved: None,
            autovalidate_mode: AutovalidateMode::Disabled,
        }
    }

    /// Sets the first value.
    #[must_use]
    pub fn initial_value(mut self, value: T) -> Self {
        self.initial_value = Some(value);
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
    pub fn validator(mut self, f: impl Fn(Option<&T>) -> Option<String> + 'static) -> Self {
        self.validator = Some(Rc::new(f));
        self
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, Option<T>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets `on_saved`.
    #[must_use]
    pub fn on_saved(mut self, f: impl Fn(Option<&T>) + 'static) -> Self {
        self.on_saved = Some(Rc::new(f));
        self
    }

    /// The form field this builds.
    fn form_field(&self) -> FormField<T> {
        let items = self.items.clone();
        let decoration = self.decoration.clone();
        let on_changed = self.on_changed.clone();
        let mut field = FormField::<T>::new(move |_cx, state, handle| {
            let mut decoration = decoration.clone();
            if let Some(error) = state.error_text() {
                decoration.error_text = Some(error.to_owned());
            }
            let user = on_changed.clone();
            let mut button =
                DropdownButton::new(items.clone(), state.value().cloned()).on_changed(move |cx, v| {
                    handle.did_change(cx, v.clone());
                    if let Some(f) = &user {
                        f(cx, v);
                    }
                });
            button.underline = false;
            button.is_expanded = true;
            InputDecorator::new(decoration, button)
                .empty(state.value().is_none())
                .into_widget()
        })
        .autovalidate_mode(self.autovalidate_mode);
        if let Some(v) = &self.initial_value {
            field = field.initial_value(v.clone());
        }
        field.validator.clone_from(&self.validator);
        field.on_saved.clone_from(&self.on_saved);
        field
    }
}

impl<T: Clone + PartialEq + 'static> molt_widgets::StatelessWidget for DropdownButtonFormField<T> {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.form_field().into_widget()
    }
}
