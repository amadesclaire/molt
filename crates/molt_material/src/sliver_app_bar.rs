//! Flutter's `SliverAppBar` and `FlexibleSpaceBar`, Material 3.

use std::fmt;

use molt_animation::{Curve, Interval};
use molt_core::{Alignment, Color, EdgeInsetsDirectional, StackFit, TextDirection};
use molt_widgets::{
    Align, BuildCx, ClipRect, DefaultTextStyle, Directionality, InheritedWidget, IntoWidget, MediaQuery,
    Opacity, PaddingDirectional, Positioned, ScaleTransition, SizedBox, SliverPersistentHeader,
    SliverPersistentHeaderDelegate, Stack, StatelessWidget, Widget,
};

use crate::app_bar::{AppBar, TOOLBAR_HEIGHT};
use crate::material::Material;
use crate::theme::Theme;

/// The space a [`FlexibleSpaceBar`] lays out in, set by the
/// [`SliverAppBar`] around it. Flutter's `FlexibleSpaceBarSettings`.
#[derive(Clone, Debug)]
pub struct FlexibleSpaceBarSettings {
    /// The collapsed height.
    pub min_extent: f64,
    /// The expanded height.
    pub max_extent: f64,
    /// The height now.
    pub current_extent: f64,
    /// The opacity of the toolbar.
    pub toolbar_opacity: f64,
    /// Whether content scrolls under the bar.
    pub is_scrolled_under: bool,
    /// The subtree.
    pub child: Widget,
}

impl InheritedWidget for FlexibleSpaceBarSettings {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.min_extent != old.min_extent
            || self.max_extent != old.max_extent
            || self.current_extent != old.current_extent
            || self.toolbar_opacity != old.toolbar_opacity
            || self.is_scrolled_under != old.is_scrolled_under
    }
}

/// How far a flexible space has collapsed (0 expanded, 1 collapsed) for
/// the settings' extents.
pub fn flexible_space_t(min_extent: f64, max_extent: f64, current_extent: f64) -> f64 {
    let delta = max_extent - min_extent;
    if delta <= 0.0 {
        return 1.0;
    }
    (1.0 - (current_extent - min_extent) / delta).clamp(0.0, 1.0)
}

/// The background opacity, background top (parallax) and title scale of
/// a flexible space bar at collapse `t` with extents `min` and `max`: the
/// background fades out over the last toolbar height of travel and moves
/// up at a quarter of the scroll speed, the title shrinks from 1.5 to 1.
/// Flutter's `FlexibleSpaceBar` math.
pub fn flexible_space_values(t: f64, min_extent: f64, max_extent: f64) -> (f64, f64, f64) {
    let delta = (max_extent - min_extent).max(0.0);
    let fade_start = if delta > 0.0 {
        (1.0 - TOOLBAR_HEIGHT / delta).max(0.0)
    } else {
        0.0
    };
    let opacity = 1.0 - Interval::new(fade_start, 1.0).transform(t);
    let top = -t * delta / 4.0;
    let scale = 1.5 + (1.0 - 1.5) * t;
    (opacity, top, scale)
}

/// The part of a [`SliverAppBar`] that grows and shrinks: a background
/// (with parallax and a fade) and a title that shrinks into the toolbar.
/// Flutter's `FlexibleSpaceBar`.
#[derive(Clone, Debug, Default)]
pub struct FlexibleSpaceBar {
    /// The title, usually a `Text`.
    pub title: Option<Widget>,
    /// Behind everything, usually an image.
    pub background: Option<Widget>,
    /// Whether the title is centered; false when unset.
    pub center_title: Option<bool>,
}

impl FlexibleSpaceBar {
    /// An empty flexible space bar.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the title.
    #[must_use]
    pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
        self.title = Some(title.into_widget());
        self
    }

    /// Sets the background.
    #[must_use]
    pub fn background<M>(mut self, background: impl IntoWidget<M>) -> Self {
        self.background = Some(background.into_widget());
        self
    }
}

impl StatelessWidget for FlexibleSpaceBar {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let settings = cx.depend_on::<FlexibleSpaceBarSettings>();
        let (min, max, current, toolbar_opacity) = settings
            .as_ref()
            .map_or((TOOLBAR_HEIGHT, TOOLBAR_HEIGHT, TOOLBAR_HEIGHT, 1.0), |s| {
                (s.min_extent, s.max_extent, s.current_extent, s.toolbar_opacity)
            });
        let t = flexible_space_t(min, max, current);
        let (bg_opacity, bg_top, scale) = flexible_space_values(t, min, max);
        let mut children = Vec::new();
        if let Some(background) = &self.background
            && bg_opacity > 0.0
        {
            children.push(
                Positioned::new(Opacity::new(bg_opacity).child(background.clone()))
                    .top(bg_top)
                    .left(0.0)
                    .right(0.0)
                    .height(max)
                    .into_widget(),
            );
        }
        if let Some(title) = &self.title {
            let centered = self.center_title.unwrap_or(false);
            let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
            let alignment = match (centered, rtl) {
                (true, _) => Alignment::BOTTOM_CENTER,
                (false, false) => Alignment::BOTTOM_LEFT,
                (false, true) => Alignment::BOTTOM_RIGHT,
            };
            let style = theme
                .text_theme
                .title_large
                .clone()
                .with_color(theme.color_scheme.on_surface);
            let mut scaled = ScaleTransition::new(scale)
                .child(Align::new(alignment).child(DefaultTextStyle::new(style, title.clone()).max_lines(1)));
            scaled.alignment = alignment;
            children.push(
                Positioned::fill(
                    Opacity::new(toolbar_opacity).child(
                        PaddingDirectional::new(EdgeInsetsDirectional::from_steb(
                            if centered { 0.0 } else { 72.0 },
                            0.0,
                            0.0,
                            16.0,
                        ))
                        .child(scaled),
                    ),
                )
                .into_widget(),
            );
        }
        ClipRect {
            clip_behavior: molt_core::Clip::HardEdge,
            child: Some(Stack::new(children).fit(StackFit::Expand).into_widget()),
        }
        .into_widget()
    }
}

/// A Material 3 app bar in a scroll view that shrinks from
/// `expanded_height` to the toolbar as content scrolls under it, staying
/// (pinned), coming back on any scroll toward the start (floating) or
/// scrolling away. Flutter's `SliverAppBar` (small, without snapping):
/// the surface color, surface container when content is under it; the
/// toolbar fades as it leaves unless pinned.
#[derive(Clone, Default)]
pub struct SliverAppBar {
    /// At the start of the toolbar.
    pub leading: Option<Widget>,
    /// The toolbar title.
    pub title: Option<Widget>,
    /// At the end of the toolbar.
    pub actions: Vec<Widget>,
    /// Behind the toolbar, usually a [`FlexibleSpaceBar`].
    pub flexible_space: Option<Widget>,
    /// Below the toolbar (such as a `TabBar`) with its height.
    pub bottom: Option<(Widget, f64)>,
    /// The height when fully expanded; the toolbar's when unset.
    pub expanded_height: Option<f64>,
    /// The toolbar height; 64 when unset.
    pub toolbar_height: Option<f64>,
    /// Whether it stays at its collapsed height.
    pub pinned: bool,
    /// Whether it comes back on scrolling toward the start.
    pub floating: bool,
    /// Fill; the theme's surface when unset.
    pub background_color: Option<Color>,
    /// Whether the title is centered.
    pub center_title: Option<bool>,
}

impl fmt::Debug for SliverAppBar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliverAppBar")
            .field("expanded_height", &self.expanded_height)
            .field("pinned", &self.pinned)
            .field("floating", &self.floating)
            .finish_non_exhaustive()
    }
}

impl SliverAppBar {
    /// An empty sliver app bar.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the title.
    #[must_use]
    pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
        self.title = Some(title.into_widget());
        self
    }

    /// Sets the leading widget.
    #[must_use]
    pub fn leading<M>(mut self, leading: impl IntoWidget<M>) -> Self {
        self.leading = Some(leading.into_widget());
        self
    }

    /// Sets the actions.
    #[must_use]
    pub fn actions(mut self, actions: impl IntoIterator<Item = Widget>) -> Self {
        self.actions = actions.into_iter().collect();
        self
    }

    /// Sets the flexible space.
    #[must_use]
    pub fn flexible_space<M>(mut self, space: impl IntoWidget<M>) -> Self {
        self.flexible_space = Some(space.into_widget());
        self
    }

    /// Sets the bottom widget and its height.
    #[must_use]
    pub fn bottom<M>(mut self, bottom: impl IntoWidget<M>, height: f64) -> Self {
        self.bottom = Some((bottom.into_widget(), height));
        self
    }

    /// Sets the expanded height.
    #[must_use]
    pub fn expanded_height(mut self, height: f64) -> Self {
        self.expanded_height = Some(height);
        self
    }

    /// Makes it stay at its collapsed height.
    #[must_use]
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Makes it come back on scrolling toward the start.
    #[must_use]
    pub fn floating(mut self, floating: bool) -> Self {
        self.floating = floating;
        self
    }

    /// The collapsed and expanded extents with `top_padding` (the safe
    /// area). Flutter's `_SliverAppBarDelegate` `minExtent` and
    /// `maxExtent`.
    pub fn extents(&self, top_padding: f64) -> (f64, f64) {
        let toolbar = self.toolbar_height.unwrap_or(TOOLBAR_HEIGHT);
        let bottom = self.bottom.as_ref().map_or(0.0, |b| b.1);
        let min = if self.pinned && self.floating && self.bottom.is_some() {
            bottom + top_padding
        } else {
            toolbar + bottom + top_padding
        };
        let max = (top_padding + self.expanded_height.unwrap_or(toolbar + bottom)).max(min);
        (min, max)
    }
}

impl StatelessWidget for SliverAppBar {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let top_padding = MediaQuery::maybe_of(cx).map_or(0.0, |m| m.padding.top);
        let (min, max) = self.extents(top_padding);
        SliverPersistentHeader::new(SliverAppBarDelegate {
            bar: self.clone(),
            top_padding,
            min,
            max,
        })
        .pinned(self.pinned)
        .floating(self.floating)
        .into_widget()
    }
}

/// The header delegate of a [`SliverAppBar`].
struct SliverAppBarDelegate {
    bar: SliverAppBar,
    top_padding: f64,
    min: f64,
    max: f64,
}

/// The toolbar opacity and whether content is under a sliver app bar at
/// `shrink_offset`. Flutter's `_SliverAppBarDelegate.build`.
#[allow(clippy::too_many_arguments, reason = "the delegate's inputs")]
pub fn sliver_app_bar_state(
    min: f64,
    max: f64,
    shrink_offset: f64,
    top_padding: f64,
    toolbar_height: f64,
    bottom_height: f64,
    pinned: bool,
    overlaps_content: bool,
) -> (f64, bool) {
    let visible_main = max - shrink_offset - top_padding;
    let extra_toolbar = (min - bottom_height - top_padding - toolbar_height).max(0.0);
    let visible_toolbar = visible_main - bottom_height - extra_toolbar;
    let scrolled_under = overlaps_content || (pinned && shrink_offset > max - min);
    let opacity = if pinned {
        1.0
    } else {
        (visible_toolbar / toolbar_height).clamp(0.0, 1.0)
    };
    (opacity, scrolled_under)
}

impl SliverPersistentHeaderDelegate for SliverAppBarDelegate {
    fn min_extent(&self) -> f64 {
        self.min
    }

    fn max_extent(&self) -> f64 {
        self.max
    }

    fn build(&self, cx: &mut BuildCx<'_>, shrink_offset: f64, overlaps_content: bool) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let bar = &self.bar;
        let toolbar_height = bar.toolbar_height.unwrap_or(TOOLBAR_HEIGHT);
        let bottom_height = bar.bottom.as_ref().map_or(0.0, |b| b.1);
        let (opacity, scrolled_under) = sliver_app_bar_state(
            self.min,
            self.max,
            shrink_offset,
            self.top_padding,
            toolbar_height,
            bottom_height,
            bar.pinned,
            overlaps_content,
        );
        let current = self.min.max(self.max - shrink_offset);
        let background = bar.background_color.unwrap_or(if scrolled_under {
            scheme.surface_container
        } else {
            scheme.surface
        });
        let mut toolbar = AppBar::new();
        toolbar.leading.clone_from(&bar.leading);
        toolbar.title.clone_from(&bar.title);
        toolbar.actions.clone_from(&bar.actions);
        toolbar.center_title = bar.center_title;
        toolbar.toolbar_height = Some(toolbar_height);
        toolbar.background_color = Some(Color::TRANSPARENT);
        toolbar.elevation = Some(0.0);
        let mut children = Vec::new();
        if let Some(space) = &bar.flexible_space {
            children.push(Positioned::fill(space.clone()).into_widget());
        }
        children.push(
            Positioned::new(Opacity::new(opacity).child(toolbar))
                .top(self.top_padding)
                .left(0.0)
                .right(0.0)
                .height(toolbar_height)
                .into_widget(),
        );
        if let Some((bottom, height)) = &bar.bottom {
            children.push(
                Positioned::new(bottom.clone())
                    .left(0.0)
                    .right(0.0)
                    .bottom(0.0)
                    .height(*height)
                    .into_widget(),
            );
        }
        FlexibleSpaceBarSettings {
            min_extent: self.min,
            max_extent: self.max,
            current_extent: current,
            toolbar_opacity: opacity,
            is_scrolled_under: scrolled_under,
            child: Material::new()
                .color(background)
                .child(SizedBox::expand().child(Stack::new(children).fit(StackFit::Expand)))
                .into_widget(),
        }
        .into_widget()
    }
}
