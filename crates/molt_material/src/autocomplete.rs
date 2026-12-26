//! Flutter's Material `Autocomplete` (over `RawAutocomplete`): a text field
//! with a list of matching options below it, keyboard highlighting and
//! selection.

use std::fmt;
use std::rc::Rc;

use molt_core::{Alignment, BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, Rect};
use molt_text::TextSelection;
use molt_widgets::{
    BuildCx, Column, CompositedTransformFollower, CompositedTransformTarget, ConstrainedBox, EventCx, Focus,
    FocusHandle, GlobalKey, HitTestBehavior, IntoWidget, KeyEvent, KeyEventKind, KeyEventResult, LayerLink,
    Listener, LogicalKey, OverlayPortal, OverlayPortalController, Padding, Positioned, SingleChildScrollView,
    SizedBox, Stack, State, StateHandle, StatefulWidget, Text, TextEditingController, Widget,
};

use crate::dropdown::keyed_rect;
use crate::ink::InkWell;
use crate::input_decorator::InputDecoration;
use crate::material::Material;
use crate::text_field::TextField;
use crate::theme::Theme;

/// The most height of the options list. Flutter's `Autocomplete.optionsMaxHeight`.
pub const AUTOCOMPLETE_OPTIONS_MAX_HEIGHT: f64 = 200.0;

/// Builds the options for the field's text.
pub type OptionsBuilder<T> = Rc<dyn Fn(&str) -> Vec<T>>;
/// Turns an option into the text shown and put in the field.
pub type DisplayStringForOption<T> = Rc<dyn Fn(&T) -> String>;
/// Called with the chosen option.
pub type OptionSelected<T> = Rc<dyn Fn(&mut EventCx<'_>, T)>;

/// A text field suggesting options as the user types. Flutter's
/// `Autocomplete`.
pub struct Autocomplete<T: Clone + 'static> {
    /// The options for a text.
    pub options_builder: OptionsBuilder<T>,
    /// The text of an option.
    pub display_string_for_option: DisplayStringForOption<T>,
    /// Called with the chosen option.
    pub on_selected: Option<OptionSelected<T>>,
    /// The field's decoration.
    pub decoration: InputDecoration,
    /// The most height of the options list.
    pub options_max_height: f64,
    /// The field's first text.
    pub initial_value: Option<String>,
}

impl<T: Clone + 'static> Clone for Autocomplete<T> {
    fn clone(&self) -> Self {
        Self {
            options_builder: Rc::clone(&self.options_builder),
            display_string_for_option: Rc::clone(&self.display_string_for_option),
            on_selected: self.on_selected.clone(),
            decoration: self.decoration.clone(),
            options_max_height: self.options_max_height,
            initial_value: self.initial_value.clone(),
        }
    }
}

impl<T: Clone + 'static> fmt::Debug for Autocomplete<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Autocomplete")
            .field("decoration", &self.decoration)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + fmt::Display + 'static> Autocomplete<T> {
    /// An autocomplete showing options with their `Display` text.
    pub fn new(options_builder: impl Fn(&str) -> Vec<T> + 'static) -> Self {
        Self::with_display(options_builder, ToString::to_string)
    }
}

impl<T: Clone + 'static> Autocomplete<T> {
    /// An autocomplete showing options with `display`.
    pub fn with_display(
        options_builder: impl Fn(&str) -> Vec<T> + 'static,
        display: impl Fn(&T) -> String + 'static,
    ) -> Self {
        Self {
            options_builder: Rc::new(options_builder),
            display_string_for_option: Rc::new(display),
            on_selected: None,
            decoration: InputDecoration::new(),
            options_max_height: AUTOCOMPLETE_OPTIONS_MAX_HEIGHT,
            initial_value: None,
        }
    }

    /// Sets `on_selected`.
    #[must_use]
    pub fn on_selected(mut self, f: impl Fn(&mut EventCx<'_>, T) + 'static) -> Self {
        self.on_selected = Some(Rc::new(f));
        self
    }

    /// Sets the field's decoration.
    #[must_use]
    pub fn decoration(mut self, decoration: InputDecoration) -> Self {
        self.decoration = decoration;
        self
    }

    /// Sets the field's first text.
    #[must_use]
    pub fn initial_value(mut self, text: impl Into<String>) -> Self {
        self.initial_value = Some(text.into());
        self
    }
}

/// The state of an [`Autocomplete`].
#[derive(Debug)]
pub struct AutocompleteState {
    controller: Option<TextEditingController>,
    focus: Option<FocusHandle>,
    portal: OverlayPortalController,
    link: LayerLink,
    key: GlobalKey,
    highlighted: usize,
    hidden: bool,
    focused: bool,
    width: f64,
    arrow_down_seen: bool,
}

impl AutocompleteState {
    /// The highlighted option's index.
    pub fn highlighted(&self) -> usize {
        self.highlighted
    }

    /// The field's controller.
    pub fn controller(&self) -> Option<TextEditingController> {
        self.controller
    }

    /// Whether the options would show (focused, not dismissed).
    pub fn options_visible(&self) -> bool {
        self.focused && !self.hidden
    }
}

impl<T: Clone + 'static> StatefulWidget for Autocomplete<T> {
    type State = AutocompleteState;

    fn create_state(&self) -> AutocompleteState {
        AutocompleteState {
            controller: None,
            focus: None,
            portal: OverlayPortalController::new(),
            link: LayerLink::new(),
            key: GlobalKey::new(),
            highlighted: 0,
            hidden: false,
            focused: false,
            width: 0.0,
            arrow_down_seen: false,
        }
    }
}

type Handle = StateHandle<AutocompleteState>;

fn widget_of<T: Clone + 'static>(cx: &EventCx<'_>, handle: Handle) -> Option<Autocomplete<T>> {
    cx.owner()
        .widget(handle.element())?
        .downcast_ref::<Autocomplete<T>>()
        .cloned()
}

fn options<T: Clone + 'static>(cx: &EventCx<'_>, handle: Handle, widget: &Autocomplete<T>) -> Vec<T> {
    let text = handle
        .read(cx, |s| s.controller.map(|c| c.text(cx)))
        .flatten()
        .unwrap_or_default();
    (widget.options_builder)(&text)
}

/// Shows or hides the options to match the state and the option count.
fn sync<T: Clone + 'static>(cx: &mut EventCx<'_>, handle: Handle) {
    let Some(widget) = widget_of::<T>(cx, handle) else {
        return;
    };
    let count = options(cx, handle, &widget).len();
    let Some((visible, key, portal)) = handle.read(cx, |s| (s.options_visible(), s.key, s.portal)) else {
        return;
    };
    if visible && count > 0 {
        let width = keyed_rect(cx, key).map_or(0.0, Rect::width);
        handle.set_state(cx, |s| {
            s.width = width;
            s.highlighted = s.highlighted.min(count - 1);
        });
        portal.show(cx);
    } else {
        portal.hide(cx);
    }
}

fn choose<T: Clone + 'static>(cx: &mut EventCx<'_>, handle: Handle, index: usize) {
    let Some(widget) = widget_of::<T>(cx, handle) else {
        return;
    };
    let Some(option) = options(cx, handle, &widget).into_iter().nth(index) else {
        return;
    };
    let text = (widget.display_string_for_option)(&option);
    if let Some(Some(controller)) = handle.read(cx, |s| s.controller) {
        let end = text.len();
        controller.set_text(cx, text);
        controller.set_selection(cx, TextSelection::collapsed(end));
    }
    handle.set_state(cx, |s| s.hidden = true);
    sync::<T>(cx, handle);
    if let Some(f) = &widget.on_selected {
        f(cx, option);
    }
}

fn step<T: Clone + 'static>(cx: &mut EventCx<'_>, handle: Handle, delta: isize) {
    let Some(widget) = widget_of::<T>(cx, handle) else {
        return;
    };
    let count = options(cx, handle, &widget).len();
    if count == 0 {
        return;
    }
    let len = isize::try_from(count).unwrap_or(isize::MAX);
    handle.set_state(cx, |s| {
        let current = isize::try_from(s.highlighted).unwrap_or(0);
        s.highlighted = usize::try_from((current + delta).rem_euclid(len)).unwrap_or(0);
        s.hidden = false;
    });
    sync::<T>(cx, handle);
}

/// Arrow keys move the highlight and Escape hides the options. As in
/// [`DropdownMenu`](crate::DropdownMenu), an arrow press the field's
/// editing shortcuts took acts on its release.
fn on_key<T: Clone + 'static>(cx: &mut EventCx<'_>, handle: Handle, event: &KeyEvent) -> KeyEventResult {
    let delta = match event.logical {
        LogicalKey::ArrowDown => 1,
        LogicalKey::ArrowUp => -1,
        LogicalKey::Escape => {
            let visible = handle
                .read(cx, AutocompleteState::options_visible)
                .unwrap_or(false);
            if event.kind == KeyEventKind::Down && visible {
                handle.set_state(cx, |s| s.hidden = true);
                sync::<T>(cx, handle);
                return KeyEventResult::Handled;
            }
            return KeyEventResult::Ignored;
        }
        _ => return KeyEventResult::Ignored,
    };
    match event.kind {
        KeyEventKind::Down | KeyEventKind::Repeat => {
            handle.set_state(cx, |s| s.arrow_down_seen = true);
            step::<T>(cx, handle, delta);
        }
        KeyEventKind::Up => {
            let seen = handle.read(cx, |s| s.arrow_down_seen).unwrap_or(false);
            handle.set_state(cx, |s| s.arrow_down_seen = false);
            if !seen {
                step::<T>(cx, handle, delta);
            }
        }
    }
    KeyEventResult::Handled
}

impl<T: Clone + 'static> State<Autocomplete<T>> for AutocompleteState {
    fn init_state(&mut self, widget: &Autocomplete<T>, cx: &mut BuildCx<'_>) {
        let text = widget.initial_value.clone().unwrap_or_default();
        self.controller = Some(cx.create_text_editing_controller(text));
        self.focus = Some(cx.create_focus_node(Some("Autocomplete")));
    }

    fn build(&mut self, widget: &Autocomplete<T>, cx: &mut BuildCx<'_>) -> Widget {
        let handle: Handle = cx.handle();
        let (Some(controller), Some(focus)) = (self.controller, self.focus) else {
            return SizedBox::shrink().into_widget();
        };
        let field = TextField::new()
            .controller(controller)
            .focus_node(focus)
            .with_decoration(widget.decoration.clone())
            .on_changed(move |cx, _| {
                handle.set_state(cx, |s| {
                    s.hidden = false;
                    s.highlighted = 0;
                });
                sync::<T>(cx, handle);
            })
            .on_editing_complete(move |cx| {
                let index = handle.read(cx, |s| s.highlighted).unwrap_or(0);
                let visible = handle
                    .read(cx, AutocompleteState::options_visible)
                    .unwrap_or(false);
                if visible {
                    choose::<T>(cx, handle, index);
                }
            });
        let target = CompositedTransformTarget::new(self.link).child(field.into_widget().with_key(self.key));
        let w = widget.clone();
        let portal = OverlayPortal::new(self.portal, move |cx| options_view(cx, handle, &w), target);
        Focus::new(portal)
            .can_request_focus(false)
            .skip_traversal(true)
            .on_key_event(move |cx, _, event| on_key::<T>(cx, handle, event))
            .on_focus_change(move |cx, focused| {
                handle.set_state(cx, |s| {
                    s.focused = focused;
                    if focused {
                        s.hidden = false;
                    }
                });
                sync::<T>(cx, handle);
            })
            .into_widget()
    }
}

/// The options list: elevation 4 Material below the field, as wide as the
/// field, at most `options_max_height` high. Flutter's
/// `_AutocompleteOptions`.
fn options_view<T: Clone + 'static>(
    cx: &mut BuildCx<'_>,
    handle: Handle,
    widget: &Autocomplete<T>,
) -> Widget {
    let Some((controller, highlighted, width, link)) =
        handle.read(cx, |s| (s.controller, s.highlighted, s.width, s.link))
    else {
        return SizedBox::shrink().into_widget();
    };
    let text = controller.map(|c| c.text(cx)).unwrap_or_default();
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let style = theme.text_theme.body_large.clone().with_color(scheme.on_surface);
    let rows: Vec<Widget> = (widget.options_builder)(&text)
        .iter()
        .enumerate()
        .map(|(i, option)| {
            let label = (widget.display_string_for_option)(option);
            let background = if i == highlighted {
                scheme.on_surface.scale_alpha(0.12)
            } else {
                Color::TRANSPARENT
            };
            let row = InkWell::new()
                .on_tap(move |cx| choose::<T>(cx, handle, i))
                .child(Padding::new(EdgeInsets::all(16.0)).child(Text::new(label).style(style.clone())));
            Material::new().color(background).child(row).into_widget()
        })
        .collect();
    let list = Material::new().elevation(4.0).color(scheme.surface).child(
        ConstrainedBox::new(BoxConstraints::new(
            0.0,
            f64::INFINITY,
            0.0,
            widget.options_max_height,
        ))
        .child(SingleChildScrollView::new(
            Column::new(rows).cross_axis_alignment(CrossAxisAlignment::Stretch),
        )),
    );
    let follower = CompositedTransformFollower::new(link)
        .anchors(Alignment::BOTTOM_LEFT, Alignment::TOP_LEFT)
        .show_when_unlinked(false)
        .child(SizedBox::from_options(Some(width), None).child(list));
    let barrier = Listener::new()
        .behavior(HitTestBehavior::Translucent)
        .on_pointer_down(move |cx, e| {
            let inside = handle
                .read(cx, |s| s.key)
                .and_then(|key| keyed_rect(cx, key))
                .is_some_and(|r| r.contains(e.position));
            if !inside {
                handle.set_state(cx, |s| s.hidden = true);
                sync::<T>(cx, handle);
            }
        });
    Stack::new([Positioned::fill(barrier).into_widget(), follower.into_widget()]).into_widget()
}
