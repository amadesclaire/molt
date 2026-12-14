//! Viewport widgets: [`Viewport`], [`ShrinkWrappingViewport`] and
//! [`SingleChildViewport`].
//!
//! Their render objects hold the scroll offset. The widgets never set it
//! after creation: the [`BuildOwner`](crate::BuildOwner) copies the
//! enclosing [`Scrollable`](crate::Scrollable)'s position onto them every
//! frame. At creation they start at the position's current pixels, so a
//! viewport that is replaced keeps its place.

use molt_core::{AxisDirection, Clip};
use molt_render::{RenderShrinkWrappingViewport, RenderSingleChildViewport, RenderViewport};

use crate::context::{BuildCx, owner_of};
use crate::scrollable::ScrollableState;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};

/// The pixels of the scrollable enclosing the element of `cx`, or 0.
fn initial_pixels(cx: &BuildCx<'_>) -> f64 {
    let owner = owner_of(cx);
    owner
        .enclosing_scrollable(cx.element())
        .and_then(|e| {
            owner.with_state::<ScrollableState, _>(e, |s| molt_scroll::ScrollMetrics::pixels(s.position()))
        })
        .unwrap_or(0.0)
}

/// The cross axis direction to use for `axis_direction` when none is given:
/// right for a vertical axis, down for a horizontal one.
fn default_cross(axis_direction: AxisDirection) -> AxisDirection {
    match axis_direction {
        AxisDirection::Up | AxisDirection::Down => AxisDirection::Right,
        AxisDirection::Left | AxisDirection::Right => AxisDirection::Down,
    }
}

/// Shows slivers along `axis_direction`. Flutter's `Viewport`, without a
/// `center` (the first sliver sits at scroll offset zero). Use it inside a
/// [`Scrollable`](crate::Scrollable), which drives its offset.
#[derive(Clone, Debug)]
pub struct Viewport {
    /// The direction in which the scroll offset increases.
    pub axis_direction: AxisDirection,
    /// The direction across the main axis. `None` means right or down.
    pub cross_axis_direction: Option<AxisDirection>,
    /// Where scroll offset zero sits, as a fraction of the viewport.
    pub anchor: f64,
    /// Pixels laid out beyond each edge. Default 250, Flutter's
    /// `RenderAbstractViewport.defaultCacheExtent`.
    pub cache_extent: f64,
    /// How to clip.
    pub clip_behavior: Clip,
    /// Whether semantics allow implicit scrolling (a page view).
    pub allow_implicit_scrolling: bool,
    /// The slivers.
    pub slivers: Vec<Widget>,
    /// The key of the sliver at scroll offset zero, Flutter's `center`.
    /// Slivers before it grow in reverse. `None`: the first sliver.
    pub center: Option<crate::key::Key>,
}

impl Viewport {
    /// A viewport toward `axis_direction` showing `slivers`.
    pub fn new(axis_direction: AxisDirection, slivers: Vec<Widget>) -> Self {
        Self {
            axis_direction,
            cross_axis_direction: None,
            anchor: 0.0,
            cache_extent: molt_render::objects::viewport::DEFAULT_CACHE_EXTENT,
            clip_behavior: Clip::HardEdge,
            allow_implicit_scrolling: false,
            slivers,
            center: None,
        }
    }

    /// Sets the cache extent.
    pub fn cache_extent(mut self, cache_extent: f64) -> Self {
        self.cache_extent = cache_extent;
        self
    }

    /// Sets the anchor.
    pub fn anchor(mut self, anchor: f64) -> Self {
        self.anchor = anchor;
        self
    }
}

impl RenderObjectWidget for Viewport {
    type Render = RenderViewport;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderViewport {
        let mut render = RenderViewport::new(self.axis_direction).with_offset(initial_pixels(cx));
        render.cross_axis_direction = self
            .cross_axis_direction
            .unwrap_or_else(|| default_cross(self.axis_direction));
        render.anchor = self.anchor;
        render.cache_extent = self.cache_extent;
        render.clip_behavior = self.clip_behavior;
        render.allow_implicit_scrolling = self.allow_implicit_scrolling;
        crate::sliver_header::schedule_viewport_center(cx, self.center.clone());
        render
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderViewport>) {
        crate::sliver_header::schedule_viewport_center(cx, self.center.clone());
        let cross = self
            .cross_axis_direction
            .unwrap_or_else(|| default_cross(self.axis_direction));
        render.layout_if(
            |r| {
                r.axis_direction != self.axis_direction
                    || r.cross_axis_direction != cross
                    || r.anchor != self.anchor
                    || r.cache_extent != self.cache_extent
                    || r.allow_implicit_scrolling != self.allow_implicit_scrolling
            },
            |r| {
                r.axis_direction = self.axis_direction;
                r.cross_axis_direction = cross;
                r.anchor = self.anchor;
                r.cache_extent = self.cache_extent;
                r.allow_implicit_scrolling = self.allow_implicit_scrolling;
            },
        );
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.slivers)
    }
}

/// A viewport as long as its slivers, up to its constraints. Flutter's
/// `ShrinkWrappingViewport`.
#[derive(Clone, Debug)]
pub struct ShrinkWrappingViewport {
    /// The direction in which the scroll offset increases.
    pub axis_direction: AxisDirection,
    /// The direction across the main axis. `None` means right or down.
    pub cross_axis_direction: Option<AxisDirection>,
    /// Pixels laid out beyond each edge.
    pub cache_extent: f64,
    /// How to clip.
    pub clip_behavior: Clip,
    /// The slivers.
    pub slivers: Vec<Widget>,
}

impl ShrinkWrappingViewport {
    /// A shrink-wrapping viewport toward `axis_direction`.
    pub fn new(axis_direction: AxisDirection, slivers: Vec<Widget>) -> Self {
        Self {
            axis_direction,
            cross_axis_direction: None,
            cache_extent: molt_render::objects::viewport::DEFAULT_CACHE_EXTENT,
            clip_behavior: Clip::HardEdge,
            slivers,
        }
    }
}

impl RenderObjectWidget for ShrinkWrappingViewport {
    type Render = RenderShrinkWrappingViewport;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderShrinkWrappingViewport {
        let mut render =
            RenderShrinkWrappingViewport::new(self.axis_direction).with_offset(initial_pixels(cx));
        render.cross_axis_direction = self
            .cross_axis_direction
            .unwrap_or_else(|| default_cross(self.axis_direction));
        render.cache_extent = self.cache_extent;
        render.clip_behavior = self.clip_behavior;
        render
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderShrinkWrappingViewport>,
    ) {
        let cross = self
            .cross_axis_direction
            .unwrap_or_else(|| default_cross(self.axis_direction));
        render.layout_if(
            |r| {
                r.axis_direction != self.axis_direction
                    || r.cross_axis_direction != cross
                    || r.cache_extent != self.cache_extent
            },
            |r| {
                r.axis_direction = self.axis_direction;
                r.cross_axis_direction = cross;
                r.cache_extent = self.cache_extent;
            },
        );
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.slivers)
    }
}

/// A viewport around one box child, Flutter's private `_SingleChildViewport`
/// of `SingleChildScrollView`.
#[derive(Clone, Debug)]
pub struct SingleChildViewport {
    /// The direction in which the scroll offset increases.
    pub axis_direction: AxisDirection,
    /// How to clip.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl SingleChildViewport {
    /// A viewport toward `axis_direction` around `child`.
    pub fn new<M>(axis_direction: AxisDirection, child: impl IntoWidget<M>) -> Self {
        Self {
            axis_direction,
            clip_behavior: Clip::HardEdge,
            child: Some(child.into_widget()),
        }
    }
}

impl RenderObjectWidget for SingleChildViewport {
    type Render = RenderSingleChildViewport;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderSingleChildViewport {
        let mut render = RenderSingleChildViewport::new(self.axis_direction).with_offset(initial_pixels(cx));
        render.clip_behavior = self.clip_behavior;
        render
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderSingleChildViewport>,
    ) {
        render.layout_if(
            |r| r.axis_direction != self.axis_direction,
            |r| r.axis_direction = self.axis_direction,
        );
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
