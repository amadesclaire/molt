//! Flutter's `Drawer`, `NavigationDrawer`, `DrawerController` and the
//! [`Scaffold`]'s state: drawers, snack bars and banners placed by the
//! scaffold.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::AnimationController;
use molt_core::{Alignment, BorderRadius, Color, EdgeInsets, EdgeInsetsDirectional, Radius, TextDirection};
use molt_widgets::{
    Actions, Align, BuildCx, Callback, ColoredBox, ConstrainedBox, CustomMultiChildLayout, DefaultTextStyle,
    Directionality, DismissIntent, DragEndDetails, DragUpdateDetails, EventCx, FocusHandle, FocusScope,
    GestureDetector, GlobalKey, HitTestBehavior, InheritedWidget, IntoWidget, Key, LayoutId, ListView,
    MediaQuery, ModalRoute, OwnerContext, PaddingDirectional, PopScope, RepaintBoundary, Row, SizedBox,
    Stack, State, StateHandle, StatefulWidget, ValueCallback, Widget,
};

use crate::banner::BannerPresentationScope;
use crate::icon_button::IconButton;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::icons::{Icon, Icons};
use crate::ink::InkWell;
use crate::material::Material;
use crate::page_transitions::in_fullscreen_dialog;
use crate::scaffold::{Scaffold, ScaffoldLayout};
use crate::scaffold_messenger::ScaffoldMessengerScope;
use crate::shape::MaterialShape;
use crate::snack_bar::{SnackBarPresentation, SnackBarPresentationScope};
use crate::theme::Theme;

/// Width of a Material 3 drawer.
pub const DRAWER_WIDTH: f64 = 360.0;
/// Width of the strip along the edge that opens a closed drawer when
/// dragged, Flutter's `_kEdgeDragWidth`. The safe area padding on that
/// side is added.
pub const DRAWER_EDGE_DRAG_WIDTH: f64 = 20.0;
/// Fling speed (pixels per second) above which a released drawer follows
/// the fling instead of settling to the nearer side, Flutter's
/// `_kMinFlingVelocity`.
pub const DRAWER_MIN_FLING_VELOCITY: f64 = 365.0;
/// Duration of a drawer's animation, Flutter's `_kBaseSettleDuration`.
pub const DRAWER_SETTLE_DURATION: Duration = Duration::from_millis(246);
/// The scrim over the body while a drawer is open: black at 54 %.
pub const DRAWER_SCRIM_COLOR: Color = Color::from_argb32(0x8A00_0000);

/// Overrides for [`Drawer`]s. Flutter's `DrawerThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct DrawerThemeData {
    pub background_color: Option<Color>,
    pub scrim_color: Option<Color>,
    pub elevation: Option<f64>,
    pub shadow_color: Option<Color>,
    pub width: Option<f64>,
    pub shape: Option<MaterialShape>,
    pub end_shape: Option<MaterialShape>,
}

/// Which side a drawer comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawerAlignment {
    /// The start side (left in left-to-right text).
    Start,
    /// The end side.
    End,
}

impl DrawerAlignment {
    fn index(self) -> usize {
        match self {
            Self::Start => 0,
            Self::End => 1,
        }
    }

    /// Whether the drawer is on the left for `direction`.
    pub fn is_left(self, direction: TextDirection) -> bool {
        (self == Self::Start) == (direction == TextDirection::Ltr)
    }
}

/// Tells a [`Drawer`] which side it is on (for its rounded corners).
#[derive(Debug)]
struct DrawerSideScope {
    alignment: DrawerAlignment,
    child: Widget,
}

impl InheritedWidget for DrawerSideScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.alignment != old.alignment
    }
}

/// A Material 3 panel that slides in from the side of a [`Scaffold`].
/// Flutter's `Drawer`: 360 wide, surface container low, elevation 1
/// without shadow, the corners away from the screen edge rounded by 16.
#[derive(Clone, Debug, Default)]
pub struct Drawer {
    /// The content, usually a `ListView`.
    pub child: Option<Widget>,
    /// Fill; the theme's surface container low when unset.
    pub background_color: Option<Color>,
    /// Elevation; 1 when unset.
    pub elevation: Option<f64>,
    /// Width; 360 when unset.
    pub width: Option<f64>,
    /// Shape; rounded by 16 on the inner side when unset.
    pub shape: Option<MaterialShape>,
}

impl Drawer {
    /// An empty drawer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the content.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the width.
    #[must_use]
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }
}

impl molt_widgets::StatelessWidget for Drawer {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let dt = &theme.drawer_theme;
        let alignment = cx
            .depend_on::<DrawerSideScope>()
            .map_or(DrawerAlignment::Start, |s| s.alignment);
        let direction = Directionality::maybe_of(cx).unwrap_or(TextDirection::Ltr);
        let r = Radius::circular(16.0);
        let default_shape = if alignment.is_left(direction) {
            MaterialShape::RoundedRectangle(BorderRadius::horizontal(Radius::ZERO, r))
        } else {
            MaterialShape::RoundedRectangle(BorderRadius::horizontal(r, Radius::ZERO))
        };
        let side_shape = match alignment {
            DrawerAlignment::Start => dt.shape,
            DrawerAlignment::End => dt.end_shape,
        };
        let material = Material::new()
            .color(
                self.background_color
                    .or(dt.background_color)
                    .unwrap_or(theme.color_scheme.surface_container_low),
            )
            .elevation(self.elevation.or(dt.elevation).unwrap_or(1.0))
            .shadow_color(dt.shadow_color.unwrap_or(Color::TRANSPARENT))
            .shape(self.shape.or(side_shape).unwrap_or(default_shape))
            .child(
                self.child
                    .clone()
                    .unwrap_or_else(|| SizedBox::expand().into_widget()),
            );
        ConstrainedBox::new(molt_core::BoxConstraints::expand(
            Some(self.width.or(dt.width).unwrap_or(DRAWER_WIDTH)),
            None,
        ))
        .child(material)
        .into_widget()
    }
}

/// One entry of a [`NavigationDrawer`]. Flutter's
/// `NavigationDrawerDestination`.
#[derive(Clone, Debug)]
pub struct NavigationDrawerDestination {
    /// The icon.
    pub icon: Widget,
    /// The icon when selected; `icon` when unset.
    pub selected_icon: Option<Widget>,
    /// The label, usually a `Text`.
    pub label: Widget,
}

impl NavigationDrawerDestination {
    /// A destination with `icon` and `label`.
    pub fn new<M, N>(icon: impl IntoWidget<M>, label: impl IntoWidget<N>) -> Self {
        Self {
            icon: icon.into_widget(),
            selected_icon: None,
            label: label.into_widget(),
        }
    }

    /// Sets the selected icon.
    #[must_use]
    pub fn selected_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.selected_icon = Some(icon.into_widget());
        self
    }
}

/// A child of a [`NavigationDrawer`]: a destination or any other widget
/// (a heading, a divider).
#[derive(Clone, Debug)]
pub enum NavigationDrawerChild {
    /// A selectable destination.
    Destination(NavigationDrawerDestination),
    /// Anything else, shown as is.
    Other(Widget),
}

impl From<NavigationDrawerDestination> for NavigationDrawerChild {
    fn from(d: NavigationDrawerDestination) -> Self {
        Self::Destination(d)
    }
}

impl From<Widget> for NavigationDrawerChild {
    fn from(w: Widget) -> Self {
        Self::Other(w)
    }
}

/// Height of a navigation drawer destination.
pub const NAVIGATION_DRAWER_DESTINATION_HEIGHT: f64 = 56.0;

/// A Material 3 drawer listing destinations, one of them selected.
/// Flutter's `NavigationDrawer`: 56 tall stadium-shaped rows inset by 12,
/// the selected one on the secondary container color.
#[derive(Clone)]
pub struct NavigationDrawer {
    /// Destinations and other children, top to bottom.
    pub children: Vec<NavigationDrawerChild>,
    /// The index (among destinations) of the selected one.
    pub selected_index: Option<usize>,
    /// Called with the index of a tapped destination.
    pub on_destination_selected: Option<ValueCallback<usize>>,
    /// Fill; the drawer's when unset.
    pub background_color: Option<Color>,
}

impl fmt::Debug for NavigationDrawer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NavigationDrawer")
            .field("children", &self.children)
            .field("selected_index", &self.selected_index)
            .finish_non_exhaustive()
    }
}

impl NavigationDrawer {
    /// A drawer with `children`.
    pub fn new(children: impl IntoIterator<Item = NavigationDrawerChild>) -> Self {
        Self {
            children: children.into_iter().collect(),
            selected_index: None,
            on_destination_selected: None,
            background_color: None,
        }
    }

    /// Sets the selected destination.
    #[must_use]
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = Some(index);
        self
    }

    /// Sets the selection callback.
    #[must_use]
    pub fn on_destination_selected(mut self, f: impl Fn(&mut EventCx<'_>, usize) + 'static) -> Self {
        self.on_destination_selected = Some(Rc::new(f));
        self
    }

    fn destination(&self, cx: &mut BuildCx<'_>, index: usize, d: &NavigationDrawerDestination) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let selected = self.selected_index == Some(index);
        let (icon_color, label_color) = if selected {
            (scheme.on_secondary_container, scheme.on_secondary_container)
        } else {
            (scheme.on_surface_variant, scheme.on_surface_variant)
        };
        let icon = if selected {
            d.selected_icon.clone().unwrap_or_else(|| d.icon.clone())
        } else {
            d.icon.clone()
        };
        let row = PaddingDirectional::new(EdgeInsetsDirectional::from_steb(16.0, 0.0, 24.0, 0.0)).child(
            Row::new([
                IconTheme::merge(IconThemeData::new().with_color(icon_color).with_size(24.0), icon)
                    .into_widget(),
                SizedBox::new(12.0, 0.0).into_widget(),
                DefaultTextStyle::new(
                    theme.text_theme.label_large.clone().with_color(label_color),
                    d.label.clone(),
                )
                .into_widget(),
            ]),
        );
        let on_selected = self.on_destination_selected.clone();
        let mut ink = InkWell::new()
            .child(
                SizedBox::new(f64::INFINITY, NAVIGATION_DRAWER_DESTINATION_HEIGHT)
                    .child(Align::new(Alignment::CENTER_LEFT).child(row)),
            )
            .shape(MaterialShape::Stadium);
        if let Some(f) = on_selected {
            ink = ink.on_tap(move |cx| f(cx, index));
        }
        let material = Material::new()
            .color(if selected {
                scheme.secondary_container
            } else {
                Color::TRANSPARENT
            })
            .shape(MaterialShape::Stadium)
            .child(ink);
        PaddingDirectional::new(EdgeInsetsDirectional::from_steb(12.0, 0.0, 12.0, 0.0))
            .child(material)
            .into_widget()
    }
}

impl molt_widgets::StatelessWidget for NavigationDrawer {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let mut index = 0;
        let mut items = Vec::new();
        for child in &self.children {
            match child {
                NavigationDrawerChild::Destination(d) => {
                    items.push(self.destination(cx, index, d));
                    index += 1;
                }
                NavigationDrawerChild::Other(w) => items.push(w.clone()),
            }
        }
        let mut drawer = Drawer::new().child(ListView::new(items));
        drawer.background_color = self.background_color;
        drawer.into_widget()
    }
}

// ---------------------------------------------------------------------------
// Scaffold state.

/// One drawer's animation and bookkeeping.
struct DrawerSide {
    controller: AnimationController,
    key: GlobalKey,
    focus: Option<FocusHandle>,
    focus_requested: bool,
}

impl DrawerSide {
    fn new() -> Self {
        Self {
            controller: AnimationController::new(DRAWER_SETTLE_DURATION),
            key: GlobalKey::new(),
            focus: None,
            focus_requested: false,
        }
    }

    fn is_open(&self) -> bool {
        self.controller.value() > 0.0 || self.controller.is_animating()
    }
}

/// The state of a [`Scaffold`]: its drawers' animations. Get a handle to
/// it with [`Scaffold::of`].
pub struct ScaffoldState {
    sides: [DrawerSide; 2],
}

impl fmt::Debug for ScaffoldState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScaffoldState")
            .field("drawer", &self.sides[0].controller.value())
            .field("end_drawer", &self.sides[1].controller.value())
            .finish()
    }
}

impl ScaffoldState {
    pub(crate) fn new() -> Self {
        Self {
            sides: [DrawerSide::new(), DrawerSide::new()],
        }
    }

    /// The animation value of a drawer: 0 closed, 1 open.
    pub fn drawer_value(&self, alignment: DrawerAlignment) -> f64 {
        self.sides[alignment.index()].controller.value()
    }

    /// Whether a drawer is open or opening.
    pub fn is_open(&self, alignment: DrawerAlignment) -> bool {
        self.sides[alignment.index()].is_open()
    }

    fn animating(&self) -> bool {
        self.sides.iter().any(|s| s.controller.is_animating())
    }

    fn set_open(&mut self, alignment: DrawerAlignment, open: bool) {
        let side = &mut self.sides[alignment.index()];
        side.controller.fling(if open { 1.0 } else { -1.0 }, None);
    }

    fn drag_update(&mut self, alignment: DrawerAlignment, delta: f64, left: bool, width: f64) {
        let side = &mut self.sides[alignment.index()];
        let delta = if left { delta } else { -delta } / width.max(1.0);
        let value = (side.controller.value() + delta).clamp(0.0, 1.0);
        side.controller.stop();
        side.controller.set_value(value);
    }

    fn drag_end(&mut self, alignment: DrawerAlignment, velocity: f64, left: bool, width: f64) {
        let side = &mut self.sides[alignment.index()];
        if side.controller.is_dismissed() {
            return;
        }
        if velocity.abs() >= DRAWER_MIN_FLING_VELOCITY {
            let v = if left { velocity } else { -velocity } / width.max(1.0);
            side.controller.fling(v, None);
        } else if side.controller.value() < 0.5 {
            side.controller.fling(-1.0, None);
        } else {
            side.controller.fling(1.0, None);
        }
    }
}

impl StatefulWidget for Scaffold {
    type State = ScaffoldState;

    fn create_state(&self) -> ScaffoldState {
        ScaffoldState::new()
    }
}

impl State<Scaffold> for ScaffoldState {
    fn init_state(&mut self, _widget: &Scaffold, cx: &mut BuildCx<'_>) {
        for side in &mut self.sides {
            side.focus = Some(cx.create_focus_scope_node(Some("drawer")));
        }
    }

    fn on_tick(&mut self, _widget: &Scaffold, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let mut changed = false;
        for side in &mut self.sides {
            changed |= side.controller.tick(elapsed).changed;
        }
        if changed {
            cx.mark_needs_build();
        }
        if !self.animating() {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &Scaffold, cx: &mut BuildCx<'_>) -> Widget {
        build_scaffold(self, widget, cx)
    }
}

/// The scaffold's handle and what its app bar needs to know.
#[derive(Debug)]
pub(crate) struct ScaffoldScope {
    pub(crate) handle: ScaffoldHandle,
    pub(crate) has_drawer: bool,
    pub(crate) has_end_drawer: bool,
    child: Widget,
}

impl InheritedWidget for ScaffoldScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.handle != old.handle
            || self.has_drawer != old.has_drawer
            || self.has_end_drawer != old.has_end_drawer
    }
}

/// A copyable handle to a mounted [`Scaffold`]. Flutter's
/// `ScaffoldState` methods. Calls on an unmounted scaffold do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaffoldHandle {
    state: StateHandle<ScaffoldState>,
}

impl ScaffoldHandle {
    /// The scaffold's element.
    pub fn element(&self) -> molt_widgets::ElementId {
        self.state.element()
    }

    fn set_open(self, cx: &mut impl OwnerContext, alignment: DrawerAlignment, open: bool) {
        self.state.set_state(cx, |s| s.set_open(alignment, open));
        self.state.start_ticker(cx);
    }

    /// Opens the drawer. Flutter's `openDrawer`.
    pub fn open_drawer(&self, cx: &mut impl OwnerContext) {
        self.set_open(cx, DrawerAlignment::Start, true);
    }

    /// Closes the drawer. Flutter's `closeDrawer`.
    pub fn close_drawer(&self, cx: &mut impl OwnerContext) {
        self.set_open(cx, DrawerAlignment::Start, false);
    }

    /// Opens the end drawer. Flutter's `openEndDrawer`.
    pub fn open_end_drawer(&self, cx: &mut impl OwnerContext) {
        self.set_open(cx, DrawerAlignment::End, true);
    }

    /// Closes the end drawer. Flutter's `closeEndDrawer`.
    pub fn close_end_drawer(&self, cx: &mut impl OwnerContext) {
        self.set_open(cx, DrawerAlignment::End, false);
    }

    /// Whether the drawer is open or opening. Flutter's `isDrawerOpen`.
    pub fn is_drawer_open(&self, cx: &impl OwnerContext) -> bool {
        self.state
            .read(cx, |s| s.is_open(DrawerAlignment::Start))
            .unwrap_or(false)
    }

    /// Whether the end drawer is open or opening.
    pub fn is_end_drawer_open(&self, cx: &impl OwnerContext) -> bool {
        self.state
            .read(cx, |s| s.is_open(DrawerAlignment::End))
            .unwrap_or(false)
    }

    /// The animation value of a drawer: 0 closed, 1 open.
    pub fn drawer_value(&self, cx: &impl OwnerContext, alignment: DrawerAlignment) -> f64 {
        self.state.read(cx, |s| s.drawer_value(alignment)).unwrap_or(0.0)
    }
}

impl Scaffold {
    /// The handle of the nearest scaffold above the element being built.
    /// Flutter's `Scaffold.maybeOf`.
    pub fn of(cx: &mut BuildCx<'_>) -> Option<ScaffoldHandle> {
        cx.depend_on::<ScaffoldScope>().map(|s| s.handle)
    }

    /// The nearest scaffold at or above `element`. For callbacks and tests.
    pub fn of_element(
        owner: &molt_widgets::BuildOwner,
        element: molt_widgets::ElementId,
    ) -> Option<ScaffoldHandle> {
        let mut current = Some(element);
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<Scaffold>) {
                return Some(ScaffoldHandle {
                    state: StateHandle::new(e),
                });
            }
            current = owner.parent(e);
        }
        None
    }

    /// Whether the nearest scaffold has a drawer. Flutter's
    /// `Scaffold.hasDrawer`.
    pub fn has_drawer(cx: &mut BuildCx<'_>) -> bool {
        cx.depend_on::<ScaffoldScope>().is_some_and(|s| s.has_drawer)
    }
}

/// `child` under a media query without bottom padding, when `remove`.
fn without_bottom_padding(
    child: Widget,
    media: Option<&molt_widgets::MediaQueryData>,
    remove: bool,
) -> Widget {
    match media {
        Some(m) if remove && m.padding.bottom > 0.0 => {
            let mut data = *m;
            data.padding.bottom = 0.0;
            MediaQuery::new(data, child).into_widget()
        }
        _ => child,
    }
}

fn layout_slot(id: &'static str, w: Option<Widget>) -> Option<Widget> {
    w.map(|w| LayoutId::new(id, w).into_widget())
}

fn scaffold_snack_bar(messages: &ScaffoldMessengerScope, theme: &crate::ThemeData) -> Option<(Widget, bool)> {
    let s = messages.snack_bar.as_ref()?;
    let floating = s.snack_bar.effective_behavior(&theme.snack_bar_theme)
        == crate::snack_bar::SnackBarBehavior::Floating;
    let w = SnackBarPresentationScope {
        data: SnackBarPresentation {
            animation: s.animation,
            hiding: s.hiding,
            messenger: messages.handle,
        },
        child: s.snack_bar.clone().into_widget(),
    }
    .into_widget()
    .with_key(Key::value(("snack_bar", s.id)));
    Some((w, floating))
}

fn scaffold_banner(messages: &ScaffoldMessengerScope, theme: &crate::ThemeData) -> Option<(Widget, bool)> {
    let b = messages.banner.as_ref()?;
    let pushes = b.banner.elevation.or(theme.banner_theme.elevation).unwrap_or(0.0) <= 0.0;
    let w = BannerPresentationScope {
        animation: b.animation,
        child: b.banner.clone().into_widget(),
    }
    .into_widget()
    .with_key(Key::value(("banner", b.id)));
    Some((w, pushes))
}

fn build_scaffold(state: &mut ScaffoldState, widget: &Scaffold, cx: &mut BuildCx<'_>) -> Widget {
    let theme = Theme::of(cx);
    let text_direction = Directionality::maybe_of(cx).unwrap_or(TextDirection::Ltr);
    let media = MediaQuery::maybe_of(cx);
    let nested = cx.get_inherited::<ScaffoldScope>().is_some();
    let messages = if nested {
        None
    } else {
        cx.depend_on::<ScaffoldMessengerScope>()
    };
    let snack = messages.as_deref().and_then(|m| scaffold_snack_bar(m, &theme));
    let banner = messages.as_deref().and_then(|m| scaffold_banner(m, &theme));
    let footer = (!widget.persistent_footer_buttons.is_empty()).then(|| persistent_footer(cx, widget));
    let handle = ScaffoldHandle {
        state: cx.handle::<ScaffoldState>(),
    };
    let drawer = widget
        .drawer
        .clone()
        .map(|d| drawer_layer(state, widget, cx, DrawerAlignment::Start, d, handle));
    let end_drawer = widget
        .end_drawer
        .clone()
        .map(|d| drawer_layer(state, widget, cx, DrawerAlignment::End, d, handle));
    let banner_pushes = banner.as_ref().is_some_and(|b| b.1);
    // A fixed snack bar keeps its content out of the bottom safe area,
    // unless a bar below it already does (Flutter's `removeBottomPadding`).
    let remove_snack_padding =
        widget.bottom_navigation_bar.is_some() || !widget.persistent_footer_buttons.is_empty();
    let snack_floating = snack.as_ref().is_some_and(|s| s.1);
    let children = [
        layout_slot("body", widget.body.clone()),
        layout_slot("app_bar", widget.app_bar.clone()),
        layout_slot("banner", banner.map(|b| b.0)),
        layout_slot("persistent_footer", footer),
        layout_slot("bottom_navigation_bar", widget.bottom_navigation_bar.clone()),
        layout_slot("bottom_sheet", widget.bottom_sheet.clone()),
        layout_slot(
            "snack_bar",
            snack.map(|s| without_bottom_padding(s.0, media.as_ref(), remove_snack_padding)),
        ),
        layout_slot(
            "fab",
            Some(
                crate::fab::FloatingActionButtonTransition {
                    child: widget.floating_action_button.clone(),
                }
                .into_widget(),
            ),
        ),
        layout_slot("drawer", drawer),
        layout_slot("end_drawer", end_drawer),
    ];
    let layout = CustomMultiChildLayout::new(
        ScaffoldLayout {
            fab_location: widget.floating_action_button_location,
            text_direction,
            snack_bar_floating: snack_floating,
            banner_pushes_body: banner_pushes,
            bottom_view_inset: if widget.resize_to_avoid_bottom_inset {
                media.as_ref().map_or(0.0, |m| m.view_insets.bottom)
            } else {
                0.0
            },
            bottom_padding: media.as_ref().map_or(0.0, |m| m.padding.bottom),
        },
        children.into_iter().flatten(),
    );
    let any_open = state.sides.iter().any(DrawerSide::is_open);
    let scaffold = Material::new()
        .color(widget.background_color.unwrap_or(theme.scaffold_background_color))
        .child(layout);
    let scope = ScaffoldScope {
        handle,
        has_drawer: widget.drawer.is_some(),
        has_end_drawer: widget.end_drawer.is_some(),
        child: scaffold.into_widget(),
    };
    PopScope::new(!any_open, scope)
        .on_pop_invoked(move |cx, did_pop| {
            if !did_pop {
                handle.close_drawer(cx);
                handle.close_end_drawer(cx);
            }
        })
        .into_widget()
}

/// Flutter's persistent footer: the buttons in a row at the end, 8 px
/// padding, a 1 px divider on top.
fn persistent_footer(cx: &mut BuildCx<'_>, widget: &Scaffold) -> Widget {
    let theme = Theme::of(cx);
    let divider = theme.divider_color;
    molt_widgets::Column::new([
        ColoredBox::new(divider)
            .child(SizedBox::new(f64::INFINITY, 1.0))
            .into_widget(),
        molt_widgets::Padding::new(EdgeInsets::all(8.0))
            .child(
                Row::new(widget.persistent_footer_buttons.clone())
                    .main_axis_alignment(molt_core::MainAxisAlignment::End)
                    .spacing(8.0),
            )
            .into_widget(),
    ])
    .main_axis_size(molt_core::MainAxisSize::Min)
    .into_widget()
}

/// The scrim's color with the drawer `t` of the way open.
fn scrim_at(widget: &Scaffold, theme: &crate::theme::ThemeData, t: f64) -> Color {
    let scrim_color = widget
        .drawer_scrim_color
        .or(theme.drawer_theme.scrim_color)
        .unwrap_or(DRAWER_SCRIM_COLOR);
    #[allow(clippy::cast_possible_truncation)]
    Color::lerp(Color::TRANSPARENT, scrim_color, t as f32)
}

/// The strip along the edge that opens a closed drawer by dragging.
fn edge_strip(detector: GestureDetector, edge_align: Alignment, width: f64) -> Widget {
    detector
        .child(Stack::new([Align::new(edge_align)
            .child(SizedBox::new(width, f64::INFINITY).child(ColoredBox::new(Color::TRANSPARENT)))
            .into_widget()]))
        .into_widget()
}

/// A drawer, its scrim and its drag handling: Flutter's
/// `DrawerController`. Closed, only the edge strip that opens it by
/// dragging is there.
fn drawer_layer(
    state: &mut ScaffoldState,
    widget: &Scaffold,
    cx: &mut BuildCx<'_>,
    alignment: DrawerAlignment,
    drawer: Widget,
    handle: ScaffoldHandle,
) -> Widget {
    let theme = Theme::of(cx);
    let direction = Directionality::maybe_of(cx).unwrap_or(TextDirection::Ltr);
    let left = alignment.is_left(direction);
    let media = MediaQuery::maybe_of(cx);
    let side = &mut state.sides[alignment.index()];
    let t = side.controller.value();
    let open = side.is_open();
    let key = side.key;
    let enabled = match alignment {
        DrawerAlignment::Start => widget.drawer_enable_open_drag_gesture,
        DrawerAlignment::End => widget.end_drawer_enable_open_drag_gesture,
    };
    let width_of = {
        move |cx: &EventCx<'_>| {
            cx.owner()
                .render_object_for(&key)
                .and_then(|id| cx.owner().render_tree().size(id))
                .map_or(DRAWER_WIDTH, |s| s.width)
        }
    };
    let state_handle = handle.state;
    let update = {
        move |cx: &mut EventCx<'_>, d: &DragUpdateDetails| {
            let width = width_of(cx);
            let delta = d.primary_delta.unwrap_or(d.delta.dx);
            state_handle.set_state(cx, |s| s.drag_update(alignment, delta, left, width));
        }
    };
    let end = move |cx: &mut EventCx<'_>, d: &DragEndDetails| {
        let width = width_of(cx);
        let v = d.primary_velocity.unwrap_or(d.velocity.pixels_per_second.dx);
        state_handle.set_state(cx, |s| s.drag_end(alignment, v, left, width));
        state_handle.start_ticker(cx);
    };
    let cancel = move |cx: &mut EventCx<'_>| {
        state_handle.set_state(cx, |s| s.drag_end(alignment, 0.0, left, DRAWER_WIDTH));
        state_handle.start_ticker(cx);
    };
    let edge_align = if left {
        Alignment::CENTER_LEFT
    } else {
        Alignment::CENTER_RIGHT
    };
    let detector = GestureDetector::new()
        .behavior(HitTestBehavior::DeferToChild)
        .on_horizontal_drag_update(update)
        .on_horizontal_drag_end(end)
        .on_horizontal_drag_cancel(cancel);
    if !open {
        side.focus_requested = false;
        if !enabled {
            return SizedBox::shrink().into_widget();
        }
        let padding = media
            .as_ref()
            .map_or(0.0, |m| if left { m.padding.left } else { m.padding.right });
        let strip = widget
            .drawer_edge_drag_width
            .unwrap_or(DRAWER_EDGE_DRAG_WIDTH + padding);
        return edge_strip(detector, edge_align, strip);
    }
    let focus = side.focus;
    if let Some(focus) = focus
        && !side.focus_requested
    {
        side.focus_requested = true;
        cx.add_post_build_callback(move |cx| focus.request_focus(cx));
    }
    let scrim = scrim_at(widget, &theme, t);
    let close: Callback = Rc::new(move |cx: &mut EventCx<'_>| handle.set_open(cx, alignment, false));
    let close_tap = Rc::clone(&close);
    let mut scope = FocusScope::new(DrawerSideScope {
        alignment,
        child: drawer.with_key(key),
    });
    if let Some(focus) = focus {
        scope = scope.focus_node(focus);
    }
    let panel = Actions::new(scope).on::<DismissIntent>(move |cx, _| close(cx));
    let sliding_panel = Align::new(edge_align).child(
        Align::new(if left {
            Alignment::CENTER_RIGHT
        } else {
            Alignment::CENTER_LEFT
        })
        .factors(Some(t), None)
        .child(RepaintBoundary::new(panel)),
    );
    detector
        .child(Stack::new([
            GestureDetector::new()
                .on_tap(move |cx| close_tap(cx))
                .child(ColoredBox::new(scrim).child(SizedBox::expand()))
                .into_widget(),
            sliding_panel.into_widget(),
        ]))
        .into_widget()
}

/// The menu button that opens the scaffold's drawer. Flutter's
/// `DrawerButton`.
fn drawer_button(handle: ScaffoldHandle, end: bool) -> Widget {
    IconButton::new(Icon::new(Icons::menu()))
        .on_pressed(move |cx| {
            if end {
                handle.open_end_drawer(cx);
            } else {
                handle.open_drawer(cx);
            }
        })
        .into_widget()
}

/// The leading widget an [`AppBar`](crate::AppBar) shows when it has none
/// and `automatically_imply_leading` is on: a menu button when the
/// scaffold has a drawer, else a back button (a close button in a
/// fullscreen dialog) when the route can be popped. Flutter's
/// `AppBar` leading logic.
pub(crate) fn implied_leading(cx: &mut BuildCx<'_>) -> Option<Widget> {
    if let Some(scope) = cx.depend_on::<ScaffoldScope>()
        && scope.has_drawer
    {
        return Some(drawer_button(scope.handle, false));
    }
    let route = ModalRoute::of(cx)?;
    let routes = route.navigator.routes(cx);
    let below = match routes.iter().position(|r| r.id == route.route) {
        Some(i) => i > 0,
        // A popping route is no longer listed; the ones below it are.
        None => !routes.is_empty(),
    };
    if !below {
        return None;
    }
    let navigator = route.navigator;
    let icon = if in_fullscreen_dialog(cx) {
        Icons::close()
    } else {
        Icons::arrow_back()
    };
    Some(
        IconButton::new(Icon::new(icon))
            .on_pressed(move |cx| {
                navigator.maybe_pop(cx);
            })
            .into_widget(),
    )
}

/// The end drawer button an [`AppBar`](crate::AppBar) adds when it has no
/// actions and the scaffold has an end drawer.
pub(crate) fn implied_end_action(cx: &mut BuildCx<'_>) -> Option<Widget> {
    let scope = cx.depend_on::<ScaffoldScope>()?;
    scope.has_end_drawer.then(|| drawer_button(scope.handle, true))
}
