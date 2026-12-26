//! Flutter's tabs, Material 3: `TabController` (a copyable handle owned by
//! a `DefaultTabController`), `Tab`, `TabBar` (primary and secondary,
//! fixed and scrollable) and `TabBarView`.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{Axis, BorderRadius, BoxConstraints, Color, MainAxisSize, Offset, Radius, Rect, Size};
use molt_paint::Paint;
use molt_render::{HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderObject};
use molt_widgets::{
    Align, BuildCx, Children, Column, DefaultTextStyle, ElementId, EventCx, IgnorePointer, InheritedWidget,
    IntoWidget, NotificationListener, OwnerContext, PageController, PageView, RenderMut, RenderObjectWidget,
    ScrollNotification, SingleChildScrollView, SizedBox, State, StateHandle, StatefulWidget, Text,
    ValueCallback, Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::theme::Theme;

/// Height of a tab with text or an icon, Flutter's `_kTabHeight`.
pub const TAB_HEIGHT: f64 = 46.0;
/// Height of a tab with text and an icon, Flutter's
/// `_kTextAndIconTabHeight`.
pub const TAB_TEXT_AND_ICON_HEIGHT: f64 = 72.0;
/// Space the tab bar adds below the tabs for the indicator, Flutter's
/// default `indicatorWeight`.
pub const TAB_INDICATOR_WEIGHT: f64 = 2.0;
/// Padding on each side of a tab's label, Flutter's `kTabLabelPadding`.
pub const TAB_LABEL_PADDING: f64 = 16.0;
/// Space before the first tab of a scrollable tab bar, Flutter's
/// `kTabScrollableStartOffset` (Material 3 `TabAlignment.start`).
pub const TAB_SCROLLABLE_START_OFFSET: f64 = 52.0;
/// How long a tab change animates, Flutter's `kTabScrollDuration`.
pub const TAB_SCROLL_DURATION: Duration = Duration::from_millis(300);

/// Overrides for tab bars. Flutter's `TabBarThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct TabBarThemeData {
    pub indicator_color: Option<Color>,
    pub divider_color: Option<Color>,
    pub label_color: Option<Color>,
    pub unselected_label_color: Option<Color>,
    pub label_style: Option<molt_text::TextStyle>,
    pub indicator_animation: Option<TabIndicatorAnimation>,
}

/// How a tab bar's indicator moves between tabs. Flutter's
/// `TabIndicatorAnimation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabIndicatorAnimation {
    /// The indicator slides, keeping its edges in step.
    Linear,
    /// The leading edge runs ahead (a sine ease out) and the trailing edge
    /// catches up (a cosine ease in), so the indicator stretches while it
    /// moves. The Material 3 default.
    #[default]
    Elastic,
}

/// The fraction an edge has covered at `progress` (0 to 1) of an elastic
/// indicator move: `leading` edges move fast first (Flutter's
/// `decelerateInterpolation`, `sin(p * pi / 2)`), trailing edges move fast
/// last (`accelerateInterpolation`, `1 - cos(p * pi / 2)`).
pub fn elastic_edge_fraction(progress: f64, leading: bool) -> f64 {
    let angle = progress.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
    if leading { angle.sin() } else { 1.0 - angle.cos() }
}

// ---------------------------------------------------------------------------
// Controller.

/// The state of a [`DefaultTabController`]: the selected index and the
/// animation value the tab bar's indicator follows.
pub struct TabControllerState {
    length: usize,
    index: usize,
    previous_index: usize,
    value: f64,
    from: f64,
    to: f64,
    animation: AnimationController,
}

impl fmt::Debug for TabControllerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TabControllerState")
            .field("index", &self.index)
            .field("value", &self.value)
            .finish_non_exhaustive()
    }
}

impl TabControllerState {
    fn is_changing(&self) -> bool {
        self.animation.is_animating()
    }

    fn clamp_index(&self, index: usize) -> usize {
        index.min(self.length.saturating_sub(1))
    }

    fn animate_to(&mut self, index: usize) {
        let index = self.clamp_index(index);
        if index == self.index && !self.is_changing() {
            return;
        }
        self.previous_index = self.index;
        self.index = index;
        self.from = self.value;
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let to = index as f64;
        self.to = to;
        self.animation.forward(Some(0.0));
    }

    fn set_index(&mut self, index: usize) {
        let index = self.clamp_index(index);
        if index != self.index {
            self.previous_index = self.index;
        }
        self.index = index;
        self.animation.stop();
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let value = index as f64;
        self.value = value;
    }

    fn set_offset(&mut self, offset: f64) {
        if self.is_changing() {
            return;
        }
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let index = self.index as f64;
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let last = self.length.saturating_sub(1) as f64;
        self.value = (index + offset.clamp(-1.0, 1.0)).clamp(0.0, last);
    }
}

/// A copyable handle to the tab selection of a [`DefaultTabController`].
/// Flutter's `TabController`. Get it with [`DefaultTabController::of`].
/// Calls on an unmounted controller do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabController {
    state: StateHandle<TabControllerState>,
}

impl TabController {
    /// The controller's element.
    pub fn element(&self) -> ElementId {
        self.state.element()
    }

    /// The number of tabs.
    pub fn length(&self, cx: &impl OwnerContext) -> usize {
        self.state.read(cx, |s| s.length).unwrap_or(0)
    }

    /// The selected tab.
    pub fn index(&self, cx: &impl OwnerContext) -> usize {
        self.state.read(cx, |s| s.index).unwrap_or(0)
    }

    /// The tab selected before.
    pub fn previous_index(&self, cx: &impl OwnerContext) -> usize {
        self.state.read(cx, |s| s.previous_index).unwrap_or(0)
    }

    /// The indicator's position in tabs: the index when settled, between
    /// two indices while animating or while the view is dragged. Flutter's
    /// `TabController.animation.value`.
    pub fn value(&self, cx: &impl OwnerContext) -> f64 {
        self.state.read(cx, |s| s.value).unwrap_or(0.0)
    }

    /// Whether an [`animate_to`](Self::animate_to) runs. Flutter's
    /// `indexIsChanging`.
    pub fn is_index_changing(&self, cx: &impl OwnerContext) -> bool {
        self.state
            .read(cx, TabControllerState::is_changing)
            .unwrap_or(false)
    }

    /// Selects `index`, moving the indicator over 300 ms (ease).
    pub fn animate_to(&self, cx: &mut impl OwnerContext, index: usize) {
        self.state.set_state(cx, |s| s.animate_to(index));
        self.state.start_ticker(cx);
    }

    /// Selects `index` at once. Flutter's `TabController.index = `.
    pub fn set_index(&self, cx: &mut impl OwnerContext, index: usize) {
        self.state.set_state(cx, |s| s.set_index(index));
    }

    /// Moves the indicator `offset` tabs (-1 to 1) from the index, as a
    /// [`TabBarView`] drag does. Flutter's `TabController.offset = `.
    pub fn set_offset(&self, cx: &mut impl OwnerContext, offset: f64) {
        self.state.set_state(cx, |s| s.set_offset(offset));
    }
}

/// Owns the tab selection for the [`TabBar`] and [`TabBarView`] below it.
/// Flutter's `DefaultTabController`.
#[derive(Clone, Debug)]
pub struct DefaultTabController {
    /// The number of tabs.
    pub length: usize,
    /// The tab selected first.
    pub initial_index: usize,
    /// The subtree.
    pub child: Widget,
}

impl DefaultTabController {
    /// A controller for `length` tabs, the first selected.
    pub fn new<M>(length: usize, child: impl IntoWidget<M>) -> Self {
        Self {
            length,
            initial_index: 0,
            child: child.into_widget(),
        }
    }

    /// Sets the tab selected first.
    #[must_use]
    pub fn initial_index(mut self, index: usize) -> Self {
        self.initial_index = index;
        self
    }

    /// The nearest controller above the element being built; rebuilds the
    /// caller when the selection or indicator moves. Flutter's
    /// `DefaultTabController.maybeOf`.
    pub fn of(cx: &mut BuildCx<'_>) -> Option<TabController> {
        cx.depend_on::<TabControllerScope>().map(|s| s.controller)
    }

    /// The controller of the [`DefaultTabController`] element `element`
    /// (for tests and callbacks), if it is one.
    pub fn of_element(owner: &molt_widgets::BuildOwner, element: ElementId) -> Option<TabController> {
        owner
            .widget(element)
            .is_some_and(Widget::is::<Self>)
            .then(|| TabController {
                state: StateHandle::new(element),
            })
    }
}

impl StatefulWidget for DefaultTabController {
    type State = TabControllerState;

    fn create_state(&self) -> TabControllerState {
        let index = self.initial_index.min(self.length.saturating_sub(1));
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let value = index as f64;
        TabControllerState {
            length: self.length,
            index,
            previous_index: index,
            value,
            from: value,
            to: value,
            animation: AnimationController::new(TAB_SCROLL_DURATION),
        }
    }
}

impl State<DefaultTabController> for TabControllerState {
    fn did_update_widget(&mut self, _old: &DefaultTabController, new: &DefaultTabController) {
        self.length = new.length;
        if self.index >= new.length {
            self.set_index(new.length.saturating_sub(1));
        }
    }

    fn on_tick(&mut self, _widget: &DefaultTabController, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let r = self.animation.tick(elapsed);
        if r.changed {
            let t = curves::EASE.transform(self.animation.value());
            self.value = self.from + (self.to - self.from) * t;
            cx.mark_needs_build();
        }
        if !r.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &DefaultTabController, cx: &mut BuildCx<'_>) -> Widget {
        TabControllerScope {
            controller: TabController {
                state: cx.handle::<TabControllerState>(),
            },
            index: self.index,
            value: self.value,
            changing: self.is_changing(),
            child: widget.child.clone(),
        }
        .into_widget()
    }
}

#[derive(Debug)]
struct TabControllerScope {
    controller: TabController,
    index: usize,
    value: f64,
    changing: bool,
    child: Widget,
}

impl InheritedWidget for TabControllerScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.index != old.index || self.value != old.value || self.changing != old.changing
    }
}

// ---------------------------------------------------------------------------
// Tab and TabBar.

/// One tab: text, an icon, or both. Flutter's `Tab`.
#[derive(Clone, Debug, Default)]
pub struct Tab {
    /// The label text.
    pub text: Option<String>,
    /// The icon, above the text.
    pub icon: Option<Widget>,
    /// Content instead of the text.
    pub child: Option<Widget>,
    /// Height; 46, or 72 with an icon and text, when unset.
    pub height: Option<f64>,
}

impl Tab {
    /// A tab labelled `text`.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// A tab showing `icon`.
    pub fn icon<M>(icon: impl IntoWidget<M>) -> Self {
        Self {
            icon: Some(icon.into_widget()),
            ..Self::default()
        }
    }

    /// Adds an icon above the text.
    #[must_use]
    pub fn with_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.icon = Some(icon.into_widget());
        self
    }

    /// The tab's height.
    pub fn effective_height(&self) -> f64 {
        self.height.unwrap_or(
            if self.icon.is_some() && (self.text.is_some() || self.child.is_some()) {
                TAB_TEXT_AND_ICON_HEIGHT
            } else {
                TAB_HEIGHT
            },
        )
    }

    fn label(&self) -> Widget {
        let text = self
            .child
            .clone()
            .or_else(|| self.text.clone().map(|t| Text::new(t).into_widget()));
        match (&self.icon, text) {
            (Some(icon), Some(text)) => {
                Column::new([icon.clone(), SizedBox::new(0.0, 10.0).into_widget(), text])
                    .main_axis_size(MainAxisSize::Min)
                    .into_widget()
            }
            (Some(icon), None) => icon.clone(),
            (None, Some(text)) => text,
            (None, None) => SizedBox::shrink().into_widget(),
        }
    }
}

/// A row of tabs with an indicator under the selected one. Flutter's
/// `TabBar` with Material 3 defaults:
///
/// - primary (default): the selected label in primary, a 3 px indicator
///   as wide as the label, rounded by 3 at the top;
/// - secondary: the selected label in on-surface, a 2 px indicator as wide
///   as the tab;
///
/// unselected labels in on-surface-variant, title small text, a 1 px
/// outline-variant divider along the bottom. Fixed tabs share the width;
/// scrollable ones are as wide as their label plus 16 on each side and
/// start 52 in. The indicator follows the controller's value, stretching
/// as it moves ([`TabIndicatorAnimation::Elastic`]) unless set to move
/// linearly.
#[derive(Clone)]
pub struct TabBar {
    /// The tabs.
    pub tabs: Vec<Tab>,
    /// The controller; the [`DefaultTabController`]'s when unset.
    pub controller: Option<TabController>,
    /// Whether this is a primary tab bar (or a secondary one).
    pub primary: bool,
    /// Whether the tabs scroll instead of sharing the width.
    pub is_scrollable: bool,
    /// Called with the index of a tapped tab.
    pub on_tap: Option<ValueCallback<usize>>,
    /// Indicator color; primary when unset.
    pub indicator_color: Option<Color>,
    /// Divider color; outline variant when unset.
    pub divider_color: Option<Color>,
    /// How the indicator moves; the theme's, else elastic.
    pub indicator_animation: Option<TabIndicatorAnimation>,
}

impl fmt::Debug for TabBar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TabBar")
            .field("tabs", &self.tabs.len())
            .field("primary", &self.primary)
            .field("is_scrollable", &self.is_scrollable)
            .finish_non_exhaustive()
    }
}

impl TabBar {
    /// A primary tab bar of `tabs`.
    pub fn new(tabs: impl IntoIterator<Item = Tab>) -> Self {
        Self {
            tabs: tabs.into_iter().collect(),
            controller: None,
            primary: true,
            is_scrollable: false,
            on_tap: None,
            indicator_color: None,
            divider_color: None,
            indicator_animation: None,
        }
    }

    /// Sets how the indicator moves between tabs.
    #[must_use]
    pub fn indicator_animation(mut self, animation: TabIndicatorAnimation) -> Self {
        self.indicator_animation = Some(animation);
        self
    }

    /// A secondary tab bar of `tabs`. Flutter's `TabBar.secondary`.
    pub fn secondary(tabs: impl IntoIterator<Item = Tab>) -> Self {
        Self {
            primary: false,
            ..Self::new(tabs)
        }
    }

    /// Makes the tabs scroll.
    #[must_use]
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.is_scrollable = scrollable;
        self
    }

    /// Sets the controller.
    #[must_use]
    pub fn controller(mut self, controller: TabController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the tap callback.
    #[must_use]
    pub fn on_tap(mut self, f: impl Fn(&mut EventCx<'_>, usize) + 'static) -> Self {
        self.on_tap = Some(Rc::new(f));
        self
    }

    /// The height of the bar: the tallest tab plus the indicator weight.
    pub fn preferred_height(&self) -> f64 {
        self.tabs.iter().map(Tab::effective_height).fold(0.0, f64::max) + TAB_INDICATOR_WEIGHT
    }
}

impl molt_widgets::StatelessWidget for TabBar {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let tt = &theme.tab_bar_theme;
        let scope = cx.depend_on::<TabControllerScope>();
        let controller = self.controller.or(scope.as_ref().map(|s| s.controller));
        let (index, value, changing) = match (&self.controller, &scope) {
            (Some(c), Some(s)) if *c == s.controller => (s.index, s.value, s.changing),
            (Some(c), _) => (c.index(cx), c.value(cx), c.is_index_changing(cx)),
            (None, Some(s)) => (s.index, s.value, s.changing),
            (None, None) => (0, 0.0, false),
        };
        let selected = tt.label_color.unwrap_or(if self.primary {
            scheme.primary
        } else {
            scheme.on_surface
        });
        let unselected = tt.unselected_label_color.unwrap_or(scheme.on_surface_variant);
        let style = tt
            .label_style
            .clone()
            .unwrap_or_else(|| theme.text_theme.title_small.clone());
        let n = self.tabs.len();
        let mut inks = Vec::with_capacity(n);
        let mut labels = Vec::with_capacity(n);
        for (i, tab) in self.tabs.iter().enumerate() {
            #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
            let nearness = (1.0 - (value - i as f64).abs()).clamp(0.0, 1.0);
            #[allow(clippy::cast_possible_truncation)]
            let color = Color::lerp(unselected, selected, nearness as f32);
            let on_tap = self.on_tap.clone();
            inks.push(
                InkWell::new()
                    .on_tap(move |cx| {
                        if let Some(c) = controller {
                            c.animate_to(cx, i);
                        }
                        if let Some(f) = &on_tap {
                            f(cx, i);
                        }
                    })
                    .child(SizedBox::expand())
                    .into_widget(),
            );
            labels.push(
                IgnorePointer {
                    ignoring: true,
                    child: Some(
                        IconTheme::merge(
                            IconThemeData::new().with_color(color).with_size(24.0),
                            DefaultTextStyle::new(style.clone().with_color(color), tab.label())
                                .soft_wrap(false)
                                .max_lines(1),
                        )
                        .into_widget(),
                    ),
                }
                .into_widget(),
            );
        }
        let rtl = molt_widgets::Directionality::maybe_of(cx) == Some(molt_core::TextDirection::Rtl);
        let bar = TabBarLayout {
            config: RenderTabBarConfig {
                count: n,
                value,
                index,
                index_changing: changing,
                animation: self
                    .indicator_animation
                    .or(tt.indicator_animation)
                    .unwrap_or_default(),
                scrollable: self.is_scrollable,
                label_indicator: self.primary,
                indicator_color: self
                    .indicator_color
                    .or(tt.indicator_color)
                    .unwrap_or(scheme.primary),
                indicator_weight: if self.primary { 3.0 } else { 2.0 },
                divider_color: self
                    .divider_color
                    .or(tt.divider_color)
                    .unwrap_or(scheme.outline_variant),
                tab_height: self.tabs.iter().map(Tab::effective_height).fold(0.0, f64::max),
                rtl,
            },
            children: inks.into_iter().chain(labels).collect(),
        };
        if self.is_scrollable {
            // The bar takes the whole width it is given (its tabs start at
            // the leading edge), like Flutter's start aligned scrollable bar.
            let start = if rtl {
                molt_core::Alignment::CENTER_RIGHT
            } else {
                molt_core::Alignment::CENTER_LEFT
            };
            Align::new(start)
                .factors(None, Some(1.0))
                .child(SingleChildScrollView::new(bar).scroll_direction(Axis::Horizontal))
                .into_widget()
        } else {
            bar.into_widget()
        }
    }
}

/// What a [`RenderTabBar`] draws and how it places its tabs.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "four independent tab bar layout flags"
)]
pub struct RenderTabBarConfig {
    /// Number of tabs (the render object has twice as many children: the
    /// tap areas, then the labels).
    pub count: usize,
    /// The indicator's position in tabs.
    pub value: f64,
    /// The controller's selected index.
    pub index: usize,
    /// Whether the controller is animating to `index` (a tap), rather than
    /// following a drag.
    pub index_changing: bool,
    /// How the indicator moves between tabs.
    pub animation: TabIndicatorAnimation,
    /// Whether tabs are as wide as their labels (and start 52 in).
    pub scrollable: bool,
    /// Whether the indicator is as wide as the label (or the tab).
    pub label_indicator: bool,
    /// Indicator color.
    pub indicator_color: Color,
    /// Indicator thickness.
    pub indicator_weight: f64,
    /// Divider color.
    pub divider_color: Color,
    /// Height of the tabs (the bar adds the indicator weight).
    pub tab_height: f64,
    /// Whether tabs run right to left.
    pub rtl: bool,
}

/// Lays out a tab bar: tap areas filling each tab, labels centered in
/// them, a divider and the indicator painted along the bottom. Flutter's
/// `_TabLabelBarRenderer` and `_IndicatorPainter`.
#[derive(Debug)]
pub struct RenderTabBar {
    /// The configuration.
    pub config: RenderTabBarConfig,
    tabs: Vec<Rect>,
    labels: Vec<Rect>,
}

impl RenderTabBar {
    /// A tab bar render object with `config`.
    pub fn new(config: RenderTabBarConfig) -> Self {
        Self {
            config,
            tabs: Vec::new(),
            labels: Vec::new(),
        }
    }

    /// The tabs' rectangles from the last layout.
    pub fn tab_rects(&self) -> &[Rect] {
        &self.tabs
    }

    /// The indicator's rectangle for the last layout and `value`.
    pub fn indicator_rect(&self, height: f64) -> Option<Rect> {
        let rects = if self.config.label_indicator {
            &self.labels
        } else {
            &self.tabs
        };
        let last = rects.len().checked_sub(1)?;
        let value = self.config.value.clamp(0.0, f64::MAX);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped, small"
        )]
        let lo = (value.floor() as usize).min(last);
        let hi = (lo + 1).min(last);
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let t = (value - lo as f64).clamp(0.0, 1.0);
        let (a, b) = (rects[lo], rects[hi]);
        let (left, right) = match self.config.animation {
            TabIndicatorAnimation::Linear => {
                (a.left + (b.left - a.left) * t, a.right + (b.right - a.right) * t)
            }
            TabIndicatorAnimation::Elastic => self.elastic_edges(a, b, t),
        };
        Some(Rect::from_ltrb(
            left,
            height - self.config.indicator_weight,
            right,
            height,
        ))
    }

    /// The left and right edges of an elastic indicator `t` of the way from
    /// `a` (the lower tab) to `b` (the next one). The indicator moves toward the
    /// target index while a tap animates, and with the drag otherwise; the
    /// edge on the side it moves toward leads.
    fn elastic_edges(&self, a: Rect, b: Rect, t: f64) -> (f64, f64) {
        if t <= 0.0 {
            return (a.left, a.right);
        }
        if t >= 1.0 {
            return (b.left, b.right);
        }
        #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
        let index = self.config.index as f64;
        let value = self.config.value;
        // A tap moves toward the target; a drag moves away from the index.
        let toward_b = if self.config.index_changing {
            index > value
        } else {
            value > index
        };
        let (from, to, progress) = if toward_b { (a, b, t) } else { (b, a, 1.0 - t) };
        // The right edge leads when the target lies to the right.
        let right_leads = to.left > from.left;
        let lerp = |x: f64, y: f64, f: f64| x + (y - x) * f;
        let left = lerp(from.left, to.left, elastic_edge_fraction(progress, !right_leads));
        let right = lerp(from.right, to.right, elastic_edge_fraction(progress, right_leads));
        (left, right)
    }

    fn label_widths(&self, ctx: &mut IntrinsicCtx<'_>) -> Vec<f64> {
        let children: Vec<_> = ctx.children().collect();
        children
            .iter()
            .skip(self.config.count)
            .map(|&c| ctx.child_max_intrinsic_width(c, self.config.tab_height))
            .collect()
    }

    fn height(&self) -> f64 {
        self.config.tab_height + TAB_INDICATOR_WEIGHT
    }
}

impl RenderObject for RenderTabBar {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let children = ctx.children();
        let n = self.config.count.min(children.len() / 2);
        let tab_height = self.config.tab_height;
        let label_max = if self.config.scrollable || n == 0 {
            f64::INFINITY
        } else {
            #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
            let w = constraints.max_width / n as f64;
            (w - 2.0 * TAB_LABEL_PADDING).max(0.0)
        };
        let label_sizes: Vec<Size> = (0..n)
            .map(|i| {
                ctx.layout_child(
                    children[n + i],
                    BoxConstraints::new(0.0, label_max, 0.0, tab_height),
                )
            })
            .collect();
        let widths: Vec<f64> = if self.config.scrollable {
            label_sizes
                .iter()
                .map(|s| s.width + 2.0 * TAB_LABEL_PADDING)
                .collect()
        } else {
            #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
            let w = if n == 0 {
                0.0
            } else {
                constraints.max_width / n as f64
            };
            vec![w; n]
        };
        let start = if self.config.scrollable {
            TAB_SCROLLABLE_START_OFFSET
        } else {
            0.0
        };
        let total = start + widths.iter().sum::<f64>();
        let size = constraints.constrain(Size::new(total, self.height()));
        self.tabs.clear();
        self.labels.clear();
        let mut x = start;
        for i in 0..n {
            let w = widths[i];
            let left = if self.config.rtl { size.width - x - w } else { x };
            let tab = Rect::from_ltwh(left, 0.0, w, tab_height);
            ctx.layout_child(children[i], BoxConstraints::tight(Size::new(w, tab_height)));
            ctx.position_child(children[i], Offset::new(left, 0.0));
            let ls = label_sizes[i];
            let label = Rect::from_ltwh(
                left + (w - ls.width) / 2.0,
                (tab_height - ls.height) / 2.0,
                ls.width,
                ls.height,
            );
            ctx.position_child(children[n + i], Offset::new(label.left, label.top));
            self.tabs.push(tab);
            self.labels.push(label);
            x += w;
        }
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        ctx.paint_children(offset);
        let size = ctx.size();
        let canvas = ctx.canvas();
        canvas.draw_rect(
            Rect::from_ltwh(offset.dx, offset.dy + size.height - 1.0, size.width, 1.0),
            &Paint::fill(self.config.divider_color),
        );
        if let Some(rect) = self.indicator_rect(size.height) {
            let rect = rect.shift(offset);
            let paint = Paint::fill(self.config.indicator_color);
            if self.config.label_indicator {
                let r = Radius::circular(3.0);
                canvas.draw_rrect(BorderRadius::vertical(r, Radius::ZERO).to_rrect(rect), &paint);
            } else {
                canvas.draw_rect(rect, &paint);
            }
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        ctx.hit_test_children(position)
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.compute_max_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        let widths = self.label_widths(ctx);
        let start = if self.config.scrollable {
            TAB_SCROLLABLE_START_OFFSET
        } else {
            0.0
        };
        start + widths.iter().map(|w| w + 2.0 * TAB_LABEL_PADDING).sum::<f64>()
    }

    fn compute_min_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        self.height()
    }

    fn compute_max_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        self.height()
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let width = if self.config.scrollable {
            self.compute_max_intrinsic_width(ctx, self.height())
        } else {
            constraints.max_width
        };
        constraints.constrain(Size::new(width, self.height()))
    }

    fn debug_name(&self) -> &'static str {
        "RenderTabBar"
    }
}

/// The widget for [`RenderTabBar`].
#[derive(Clone, Debug)]
struct TabBarLayout {
    config: RenderTabBarConfig,
    children: Vec<Widget>,
}

impl RenderObjectWidget for TabBarLayout {
    type Render = RenderTabBar;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderTabBar {
        RenderTabBar::new(self.config)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderTabBar>) {
        let new = self.config;
        render.layout_if(|r| r.config != new, |r| r.config = new);
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

// ---------------------------------------------------------------------------
// TabBarView.

/// Pages that follow a tab controller: swiping moves the indicator along
/// and selects the page it settles on; selecting a tab animates to its
/// page. Flutter's `TabBarView`, on a [`PageView`].
#[derive(Clone, Debug)]
pub struct TabBarView {
    /// One page per tab.
    pub children: Vec<Widget>,
    /// The controller; the [`DefaultTabController`]'s when unset.
    pub controller: Option<TabController>,
}

impl TabBarView {
    /// A view of `children`.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            children: children.into_iter().collect(),
            controller: None,
        }
    }

    /// Sets the controller.
    #[must_use]
    pub fn controller(mut self, controller: TabController) -> Self {
        self.controller = Some(controller);
        self
    }
}

/// The state of a [`TabBarView`].
#[derive(Debug)]
pub struct TabBarViewState {
    pages: Option<PageController>,
    last_index: Option<usize>,
}

impl TabBarViewState {
    /// The page controller of the view.
    pub fn page_controller(&self) -> Option<PageController> {
        self.pages
    }
}

impl StatefulWidget for TabBarView {
    type State = TabBarViewState;

    fn create_state(&self) -> TabBarViewState {
        TabBarViewState {
            pages: None,
            last_index: None,
        }
    }
}

impl State<TabBarView> for TabBarViewState {
    fn build(&mut self, widget: &TabBarView, cx: &mut BuildCx<'_>) -> Widget {
        let scope = cx.depend_on::<TabControllerScope>();
        let controller = widget.controller.or(scope.as_ref().map(|s| s.controller));
        let index = controller.map_or(0, |c| c.index(cx));
        let pages = *self
            .pages
            .get_or_insert_with(|| PageController::with_initial_page(index));
        if self.last_index.is_some_and(|last| last != index) {
            // An animated change animates the pages; `set_index` jumps,
            // as Flutter's zero-duration index change does.
            let animated = controller.is_some_and(|c| c.is_index_changing(cx));
            cx.add_post_build_callback(move |cx| {
                #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
                let target = index as f64;
                if pages.page(cx).is_some_and(|p| (p - target).abs() > 1e-6) {
                    if animated {
                        pages.animate_to_page(cx, index, TAB_SCROLL_DURATION, curves::EASE);
                    } else {
                        pages.jump_to_page(cx, index);
                    }
                }
            });
        }
        self.last_index = Some(index);
        let view = PageView::new(widget.children.clone()).controller(pages);
        NotificationListener::<ScrollNotification>::with_depth(view, move |cx, n, depth| {
            let Some(c) = controller else {
                return false;
            };
            if depth != 0 || c.is_index_changing(cx) {
                return false;
            }
            let m = n.metrics();
            if m.viewport_dimension <= 0.0 {
                return false;
            }
            let page = m.pixels / m.viewport_dimension;
            match n {
                ScrollNotification::ScrollUpdate { .. } => {
                    #[allow(clippy::cast_precision_loss, reason = "tab counts are small")]
                    let index = c.index(cx) as f64;
                    c.set_offset(cx, page - index);
                }
                ScrollNotification::ScrollEnd { .. } => {
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "page >= 0"
                    )]
                    let settled = page.round().max(0.0) as usize;
                    c.set_index(cx, settled);
                }
                _ => {}
            }
            false
        })
        .into_widget()
    }
}
