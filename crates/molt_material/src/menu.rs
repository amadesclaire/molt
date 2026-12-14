//! Flutter's popup menus, Material 3: `PopupMenuButton`, `PopupMenuItem`,
//! `CheckedPopupMenuItem`, `PopupMenuDivider` and `showMenu`.

use std::any::Any;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Curve, Interval};
use molt_core::{Alignment, BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, MainAxisSize, Offset};
use molt_widgets::{
    Align, BuildCx, Column, ConstrainedBox, CustomSingleChildLayout, DefaultTextStyle, Directionality,
    EventCx, IntoWidget, IntrinsicWidth, MediaQuery, ModalRoute, Navigator, NavigatorHandle, Opacity,
    OwnerContext, Padding, PopupMenuLayout, RelativeRect, Route, RouteId, RouteResultCallback, RouteSettings,
    Row, SingleChildScrollView, SizedBox, StatelessWidget, ValueCallback, Widget,
};

use crate::divider::Divider;
use crate::icon_button::IconButton;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::icons::{Icon, Icons};
use crate::ink::InkWell;
use crate::material::Material;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// How long a popup menu takes to open and to close, Flutter's
/// `_kMenuDuration`.
pub const MENU_DURATION: Duration = Duration::from_millis(300);
/// Height of a popup menu item, Flutter's `kMinInteractiveDimension`.
pub const MENU_ITEM_HEIGHT: f64 = 48.0;
/// Height of a popup menu divider, Flutter's `_kMenuDividerHeight`.
pub const MENU_DIVIDER_HEIGHT: f64 = 16.0;
/// Horizontal padding of a popup menu item, Material 3.
pub const MENU_HORIZONTAL_PADDING: f64 = 12.0;
/// The narrowest a popup menu gets, Flutter's `_kMenuMinWidth`.
pub const MENU_MIN_WIDTH: f64 = 112.0;
/// The widest a popup menu gets, Flutter's `_kMenuMaxWidth`.
pub const MENU_MAX_WIDTH: f64 = 280.0;
/// A popup menu's width is a multiple of this, Flutter's
/// `_kMenuWidthStep`.
pub const MENU_WIDTH_STEP: f64 = 56.0;
/// The part of the closing animation used by a closing menu, Flutter's
/// `_kMenuCloseIntervalEnd`.
pub const MENU_CLOSE_INTERVAL_END: f64 = 2.0 / 3.0;

/// Overrides for popup menus. Flutter's `PopupMenuThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct PopupMenuThemeData {
    pub color: Option<Color>,
    pub shape: Option<MaterialShape>,
    pub elevation: Option<f64>,
    pub shadow_color: Option<Color>,
    pub text_style: Option<molt_text::TextStyle>,
}

/// A choice in a popup menu. Flutter's `PopupMenuItem`. Tapping it (or
/// Enter while it has focus) closes the menu with its value.
#[derive(Clone)]
pub struct PopupMenuItem<T> {
    /// The value the menu closes with.
    pub value: T,
    /// The content, usually a `Text`.
    pub child: Widget,
    /// Whether it can be chosen.
    pub enabled: bool,
    /// Its height; 48 when unset.
    pub height: f64,
    /// Padding across; 12 when unset.
    pub padding: Option<EdgeInsets>,
    /// With a value, a check mark shows before the content when true
    /// (and its space stays when false). See [`CheckedPopupMenuItem`].
    pub checked: Option<bool>,
}

impl<T> fmt::Debug for PopupMenuItem<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopupMenuItem")
            .field("child", &self.child)
            .field("enabled", &self.enabled)
            .field("checked", &self.checked)
            .finish_non_exhaustive()
    }
}

impl<T> PopupMenuItem<T> {
    /// An item showing `child` that closes the menu with `value`.
    pub fn new<M>(value: T, child: impl IntoWidget<M>) -> Self {
        Self {
            value,
            child: child.into_widget(),
            enabled: true,
            height: MENU_ITEM_HEIGHT,
            padding: None,
            checked: None,
        }
    }

    /// Sets whether it can be chosen.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Sets its height.
    #[must_use]
    pub fn height(mut self, height: f64) -> Self {
        self.height = height;
        self
    }
}

/// A popup menu item with a check mark. Flutter's
/// `CheckedPopupMenuItem`; it builds a [`PopupMenuItem`] whose content is
/// a check mark (or its space) and the child, 12 apart.
#[derive(Debug)]
pub struct CheckedPopupMenuItem;

impl CheckedPopupMenuItem {
    /// An item showing a check mark when `checked`, then `child`.
    #[allow(clippy::new_ret_no_self)]
    pub fn new<T, M>(value: T, checked: bool, child: impl IntoWidget<M>) -> PopupMenuItem<T> {
        PopupMenuItem {
            checked: Some(checked),
            ..PopupMenuItem::new(value, child)
        }
    }
}

/// An entry of a popup menu.
#[derive(Clone, Debug)]
pub enum PopupMenuEntry<T> {
    /// A choice.
    Item(PopupMenuItem<T>),
    /// A horizontal line, 16 tall. Flutter's `PopupMenuDivider`.
    Divider,
}

impl<T> PopupMenuEntry<T> {
    /// The entry's height.
    pub fn height(&self) -> f64 {
        match self {
            Self::Item(item) => item.height,
            Self::Divider => MENU_DIVIDER_HEIGHT,
        }
    }
}

impl<T> From<PopupMenuItem<T>> for PopupMenuEntry<T> {
    fn from(item: PopupMenuItem<T>) -> Self {
        Self::Item(item)
    }
}

/// A divider entry. Flutter's `PopupMenuDivider`.
#[derive(Debug)]
pub struct PopupMenuDivider;

impl PopupMenuDivider {
    /// A 16 tall divider entry.
    #[allow(clippy::new_ret_no_self)]
    pub fn new<T>() -> PopupMenuEntry<T> {
        PopupMenuEntry::Divider
    }
}

/// The opacity, width factor and height factor of a popup menu with `n`
/// entries at animation value `t`, and the opacity of entry `i` (from
/// `item_opacity`). The menu fades in over the first third, grows across
/// in the first `1 / (n + 1.5)` and down over `n / (n + 1.5)`; entry `i`
/// fades in from `(i + 1) / (n + 1.5)` over `1.5 / (n + 1.5)`. A closing
/// menu runs the first two thirds of this backwards. Flutter's
/// `_PopupMenu` animation.
pub fn popup_menu_transition_values(n: usize, t: f64, closing: bool) -> (f64, f64, f64) {
    let t = if closing {
        Interval::new(0.0, MENU_CLOSE_INTERVAL_END).transform(t)
    } else {
        t
    };
    let unit = unit_for(n);
    let opacity = Interval::new(0.0, 1.0 / 3.0).transform(t);
    let width = Interval::new(0.0, unit).transform(t);
    #[allow(clippy::cast_precision_loss, reason = "menus have a handful of entries")]
    let height = Interval::new(0.0, unit * n as f64).transform(t);
    (opacity, width, height)
}

#[allow(clippy::cast_precision_loss, reason = "menus have a handful of entries")]
fn unit_for(n: usize) -> f64 {
    1.0 / (n as f64 + 1.5)
}

/// The opacity of entry `i` of `n` at `t`; see
/// [`popup_menu_transition_values`].
#[allow(clippy::cast_precision_loss, reason = "menus have a handful of entries")]
pub fn popup_menu_item_opacity(n: usize, i: usize, t: f64, closing: bool) -> f64 {
    let t = if closing {
        Interval::new(0.0, MENU_CLOSE_INTERVAL_END).transform(t)
    } else {
        t
    };
    let unit = unit_for(n);
    let start = ((i + 1) as f64 * unit).min(1.0);
    let end = (start + 1.5 * unit).clamp(0.0, 1.0);
    Interval::new(start, end).transform(t)
}

/// The route of a popup menu. Flutter's `_PopupMenuRoute`: no barrier
/// color, dismissed by a tap outside or Escape, placed by
/// [`PopupMenuLayout`] around `position`, closing with the chosen value.
pub struct PopupMenuRoute<T> {
    position: RelativeRect,
    items: Rc<Vec<PopupMenuEntry<T>>>,
    initial_value: Option<T>,
    settings: RouteSettings,
}

impl<T> fmt::Debug for PopupMenuRoute<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopupMenuRoute")
            .field("position", &self.position)
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> PopupMenuRoute<T> {
    /// A menu of `items` opened at `position` (the button's rectangle
    /// within the overlay).
    pub fn new(position: RelativeRect, items: Vec<PopupMenuEntry<T>>) -> Self {
        Self {
            position,
            items: Rc::new(items),
            initial_value: None,
            settings: RouteSettings::default(),
        }
    }

    /// Puts the item with `value` over the button and focuses it.
    #[must_use]
    pub fn initial_value(mut self, value: T) -> Self {
        self.initial_value = Some(value);
        self
    }

    fn selected_index(&self) -> Option<usize> {
        let value = self.initial_value.as_ref()?;
        self.items
            .iter()
            .position(|e| matches!(e, PopupMenuEntry::Item(item) if item.value == *value))
    }
}

impl<T: Clone + PartialEq + 'static> Route for PopupMenuRoute<T> {
    fn settings(&self) -> RouteSettings {
        self.settings.clone()
    }

    fn opaque(&self) -> bool {
        false
    }

    fn transition_duration(&self) -> Duration {
        MENU_DURATION
    }

    fn barrier_dismissible(&self) -> bool {
        true
    }

    fn barrier_label(&self) -> Option<String> {
        Some("Dismiss menu".to_owned())
    }

    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget {
        let media = MediaQuery::maybe_of(cx);
        let layout = PopupMenuLayout {
            position: self.position,
            item_heights: self.items.iter().map(PopupMenuEntry::height).collect(),
            selected_index: self.selected_index(),
            text_direction: Directionality::maybe_of(cx).unwrap_or(molt_core::TextDirection::Ltr),
            padding: media.map_or(EdgeInsets::ZERO, |m| m.padding),
        };
        CustomSingleChildLayout::new(layout)
            .child(PopupMenu {
                items: Rc::clone(&self.items),
                selected_index: self.selected_index(),
            })
            .into_widget()
    }

    fn build_transitions(
        &self,
        _cx: &mut BuildCx<'_>,
        _animation: f64,
        _secondary: f64,
        child: Widget,
    ) -> Widget {
        child
    }
}

/// The menu panel of a [`PopupMenuRoute`].
struct PopupMenu<T> {
    items: Rc<Vec<PopupMenuEntry<T>>>,
    selected_index: Option<usize>,
}

impl<T> fmt::Debug for PopupMenu<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopupMenu")
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> PopupMenu<T> {
    fn item(
        cx: &mut BuildCx<'_>,
        item: &PopupMenuItem<T>,
        navigator: Option<NavigatorHandle>,
        autofocus: bool,
    ) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let color = if item.enabled {
            scheme.on_surface
        } else {
            scheme.on_surface.scale_alpha(0.38)
        };
        let style = theme
            .popup_menu_theme
            .text_style
            .clone()
            .unwrap_or_else(|| theme.text_theme.label_large.clone())
            .with_color(color);
        let mut content = DefaultTextStyle::new(style, item.child.clone()).into_widget();
        if let Some(checked) = item.checked {
            content = Row::new([
                Opacity::new(if checked { 1.0 } else { 0.0 })
                    .child(IconTheme::merge(
                        IconThemeData::new().with_color(color).with_size(24.0),
                        Icon::new(Icons::check()),
                    ))
                    .into_widget(),
                SizedBox::new(12.0, 0.0).into_widget(),
                content,
            ])
            .into_widget();
        }
        let body = ConstrainedBox::new(BoxConstraints::new(
            0.0,
            f64::INFINITY,
            item.height,
            f64::INFINITY,
        ))
        .child(
            Padding::new(
                item.padding
                    .unwrap_or(EdgeInsets::symmetric(MENU_HORIZONTAL_PADDING, 0.0)),
            )
            .child(
                Align::new(Alignment::CENTER_LEFT)
                    .factors(Some(1.0), None)
                    .child(content),
            ),
        );
        let mut ink = InkWell::new().child(body).autofocus(autofocus);
        if item.enabled {
            let value = item.value.clone();
            ink = ink.on_tap(move |cx| {
                if let Some(nav) = navigator {
                    nav.pop_with(cx, value.clone());
                }
            });
        }
        ink.into_widget()
    }
}

impl<T: Clone + PartialEq + 'static> StatelessWidget for PopupMenu<T> {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let pt = &theme.popup_menu_theme;
        let scheme = &theme.color_scheme;
        let route = ModalRoute::of(cx);
        let t = route.as_ref().map_or(1.0, |r| r.animation);
        let closing = route.as_ref().is_some_and(|r| !r.is_active);
        let navigator = route.as_ref().map(|r| r.navigator);
        let n = self.items.len();
        let (opacity, width, height) = popup_menu_transition_values(n, t, closing);
        let mut children = Vec::new();
        for (i, entry) in self.items.iter().enumerate() {
            let built = match entry {
                PopupMenuEntry::Item(item) => Self::item(cx, item, navigator, self.selected_index == Some(i)),
                PopupMenuEntry::Divider => Divider::new().height(MENU_DIVIDER_HEIGHT).into_widget(),
            };
            children.push(
                Opacity::new(popup_menu_item_opacity(n, i, t, closing))
                    .child(built)
                    .into_widget(),
            );
        }
        let list = ConstrainedBox::new(BoxConstraints::new(
            MENU_MIN_WIDTH,
            MENU_MAX_WIDTH,
            0.0,
            f64::INFINITY,
        ))
        .child(IntrinsicWidth {
            step_width: Some(MENU_WIDTH_STEP),
            step_height: None,
            child: Some(
                SingleChildScrollView::new(
                    Padding::new(EdgeInsets::symmetric(0.0, molt_widgets::MENU_VERTICAL_PADDING)).child(
                        Column::new(children)
                            .main_axis_size(MainAxisSize::Min)
                            .cross_axis_alignment(CrossAxisAlignment::Stretch),
                    ),
                )
                .into_widget(),
            ),
        });
        Opacity::new(opacity)
            .child(
                Material::new()
                    .color(pt.color.unwrap_or(scheme.surface_container))
                    .elevation(pt.elevation.unwrap_or(3.0))
                    .shadow_color(pt.shadow_color.unwrap_or(scheme.shadow))
                    .shape(pt.shape.unwrap_or(MaterialShape::rounded(4.0)))
                    .child(
                        Align::new(Alignment::TOP_LEFT)
                            .factors(Some(width), Some(height))
                            .child(list),
                    ),
            )
            .into_widget()
    }
}

/// Opens a popup menu of `items` at `position` (a rectangle within the
/// navigator's overlay, usually the button's) on `navigator`. Flutter's
/// `showMenu`. `on_result` gets the chosen value as an `Rc<dyn Any>`
/// holding a `T`, or `None` when the menu is dismissed.
pub fn show_menu<T: Clone + PartialEq + 'static>(
    cx: &mut impl OwnerContext,
    navigator: NavigatorHandle,
    position: RelativeRect,
    items: Vec<PopupMenuEntry<T>>,
    initial_value: Option<T>,
    on_result: Option<RouteResultCallback>,
) -> Option<RouteId> {
    let mut route = PopupMenuRoute::new(position, items);
    route.initial_value = initial_value;
    navigator.push(cx, route, on_result)
}

/// The rectangle of `element` relative to the overlay of `navigator`.
pub fn relative_rect_in_overlay(
    cx: &EventCx<'_>,
    navigator: NavigatorHandle,
    element: molt_widgets::ElementId,
) -> Option<RelativeRect> {
    let owner = cx.owner();
    let tree = owner.render_tree();
    let button = tree.global_rect(owner.render_object_of(element)?)?;
    let overlay = navigator
        .overlay(cx)
        .and_then(|o| owner.render_object_of(o.element()))
        .and_then(|id| tree.global_rect(id))
        .or_else(|| {
            owner
                .root()
                .and_then(|r| owner.render_object_of(r))
                .and_then(|id| tree.global_rect(id))
        })
        .unwrap_or(button);
    Some(RelativeRect::from_ltrb(
        button.left - overlay.left,
        button.top - overlay.top,
        overlay.right - button.right,
        overlay.bottom - button.bottom,
    ))
}

/// Builds the entries of a [`PopupMenuButton`] each time it opens.
pub type PopupMenuItemBuilder<T> = Rc<dyn Fn() -> Vec<PopupMenuEntry<T>>>;

/// A button that opens a popup menu over itself. Flutter's
/// `PopupMenuButton`: a "more" icon button unless a child is given; the
/// menu opens with its top left corner on the button's (moved by
/// `offset`), or with the `initial_value` item over the button, and
/// arrows, Enter and Escape work in it.
pub struct PopupMenuButton<T> {
    /// Builds the entries.
    pub item_builder: PopupMenuItemBuilder<T>,
    /// Called with the chosen value.
    pub on_selected: Option<ValueCallback<T>>,
    /// Called when the menu is dismissed without a choice.
    pub on_canceled: Option<molt_widgets::Callback>,
    /// The value whose item is put over the button.
    pub initial_value: Option<T>,
    /// The button's content instead of the icon button.
    pub child: Option<Widget>,
    /// The icon of the icon button; "more" when unset.
    pub icon: Option<Widget>,
    /// Moves the menu from the button.
    pub offset: Offset,
    /// Whether the button opens the menu.
    pub enabled: bool,
}

impl<T> Clone for PopupMenuButton<T>
where
    T: Clone,
{
    fn clone(&self) -> Self {
        Self {
            item_builder: Rc::clone(&self.item_builder),
            on_selected: self.on_selected.clone(),
            on_canceled: self.on_canceled.clone(),
            initial_value: self.initial_value.clone(),
            child: self.child.clone(),
            icon: self.icon.clone(),
            offset: self.offset,
            enabled: self.enabled,
        }
    }
}

impl<T> fmt::Debug for PopupMenuButton<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopupMenuButton")
            .field("offset", &self.offset)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> PopupMenuButton<T> {
    /// A button whose menu `item_builder` builds.
    pub fn new(item_builder: impl Fn() -> Vec<PopupMenuEntry<T>> + 'static) -> Self {
        Self {
            item_builder: Rc::new(item_builder),
            on_selected: None,
            on_canceled: None,
            initial_value: None,
            child: None,
            icon: None,
            offset: Offset::ZERO,
            enabled: true,
        }
    }

    /// Sets the selection callback.
    #[must_use]
    pub fn on_selected(mut self, f: impl Fn(&mut EventCx<'_>, T) + 'static) -> Self {
        self.on_selected = Some(Rc::new(f));
        self
    }

    /// Sets the cancel callback.
    #[must_use]
    pub fn on_canceled(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_canceled = Some(Rc::new(f));
        self
    }

    /// Sets the initial value.
    #[must_use]
    pub fn initial_value(mut self, value: T) -> Self {
        self.initial_value = Some(value);
        self
    }

    /// Sets the button's content.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the menu's offset from the button.
    #[must_use]
    pub fn offset(mut self, offset: Offset) -> Self {
        self.offset = offset;
        self
    }

    fn open(&self, cx: &mut EventCx<'_>, element: molt_widgets::ElementId) {
        let Some(navigator) = Navigator::of_element(cx, element) else {
            return;
        };
        let Some(mut position) = relative_rect_in_overlay(cx, navigator, element) else {
            return;
        };
        position.left += self.offset.dx;
        position.right -= self.offset.dx;
        position.top += self.offset.dy;
        position.bottom -= self.offset.dy;
        let items = (self.item_builder)();
        if items.is_empty() {
            return;
        }
        let on_selected = self.on_selected.clone();
        let on_canceled = self.on_canceled.clone();
        let on_result: RouteResultCallback =
            Rc::new(move |cx: &mut EventCx<'_>, value: Option<Rc<dyn Any>>| {
                match value.as_ref().and_then(|v| v.downcast_ref::<T>()) {
                    Some(v) => {
                        if let Some(f) = &on_selected {
                            f(cx, v.clone());
                        }
                    }
                    None => {
                        if let Some(f) = &on_canceled {
                            f(cx);
                        }
                    }
                }
            });
        show_menu(
            cx,
            navigator,
            position,
            items,
            self.initial_value.clone(),
            Some(on_result),
        );
    }
}

impl<T: Clone + PartialEq + 'static> StatelessWidget for PopupMenuButton<T> {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        let this = self.clone();
        let open = move |cx: &mut EventCx<'_>| this.open(cx, element);
        if let Some(child) = &self.child {
            let mut ink = InkWell::new().child(child.clone());
            if self.enabled {
                ink = ink.on_tap(open);
            }
            ink.into_widget()
        } else {
            let icon = self
                .icon
                .clone()
                .unwrap_or_else(|| Icon::new(Icons::more_vert()).into_widget());
            let mut button = IconButton::new(icon);
            if self.enabled {
                button = button.on_pressed(open);
            }
            button.into_widget()
        }
    }
}
