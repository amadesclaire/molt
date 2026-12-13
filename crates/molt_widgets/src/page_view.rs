//! [`PageView`] and [`PageController`].
//!
//! A page view is a [`Scrollable`] around a [`SliverFillViewport`] whose
//! position keeps whole pages: page snapping comes from
//! [`PageScrollPhysics`](molt_scroll::PageScrollPhysics), and when the
//! viewport is resized the scrollable keeps the same page in view (Flutter's
//! `_PagePosition.applyViewportDimension`).

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::Curve;
use molt_core::{Axis, AxisDirection};
use molt_gestures::DragStartBehavior;
use molt_scroll::{PageMetrics, ScrollNotification, ScrollPhysics};

use crate::context::{BuildCx, OwnerContext, ValueCallback};
use crate::notification::NotificationListener;
use crate::scrollable::{PageConfig, ScrollController, Scrollable, ScrollableHandle, page_physics};
use crate::sliver::{
    SliverChildBuilderDelegate, SliverChildDelegate, SliverChildListDelegate, SliverFillViewport,
};
use crate::viewport::Viewport;
use crate::widget::{IntoWidget, State, StatefulWidget, Widget};

/// Controls a [`PageView`]. Flutter's `PageController`: a
/// [`ScrollController`] plus paging. Copyable; every call resolves the
/// attached page view through the owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageController {
    scroll: ScrollController,
    /// The page shown first.
    pub initial_page: usize,
    /// The share of the viewport each page fills. Default 1.
    pub viewport_fraction: f64,
}

impl Default for PageController {
    fn default() -> Self {
        Self::new()
    }
}

impl PageController {
    /// A controller starting at page 0 with full-viewport pages.
    pub fn new() -> Self {
        Self::with_initial_page(0)
    }

    /// A controller starting at `page`.
    pub fn with_initial_page(page: usize) -> Self {
        Self {
            scroll: ScrollController::new(),
            initial_page: page,
            viewport_fraction: 1.0,
        }
    }

    /// This controller with pages `fraction` of the viewport long.
    pub fn viewport_fraction(mut self, fraction: f64) -> Self {
        self.viewport_fraction = if fraction.is_finite() && fraction > 0.0 {
            fraction
        } else {
            1.0
        };
        self
    }

    /// The underlying scroll controller.
    pub fn scroll_controller(&self) -> ScrollController {
        self.scroll
    }

    fn scrollable(&self, cx: &impl OwnerContext) -> Option<ScrollableHandle> {
        self.scroll.scrollable(cx)
    }

    /// The current (fractional) page. Flutter's `PageController.page`.
    pub fn page(&self, cx: &impl OwnerContext) -> Option<f64> {
        let metrics = self.scroll.position(cx)?;
        Some(PageMetrics::new(metrics, self.viewport_fraction).position_page())
    }

    /// The scroll offset of `page` in the attached page view.
    fn pixels_of(&self, cx: &impl OwnerContext, page: usize) -> Option<f64> {
        let metrics = self.scroll.position(cx)?;
        #[allow(clippy::cast_precision_loss)]
        let page = page as f64;
        Some(molt_scroll::pixels_from_page(
            page,
            metrics.viewport_dimension,
            self.viewport_fraction,
        ))
    }

    /// Jumps to `page`. Returns whether a page view was attached.
    pub fn jump_to_page(&self, cx: &mut impl OwnerContext, page: usize) -> bool {
        match (self.scrollable(cx), self.pixels_of(cx, page)) {
            (Some(target), Some(pixels)) => target.jump_to(cx, pixels),
            _ => false,
        }
    }

    /// Animates to `page`. Returns whether a page view was attached.
    pub fn animate_to_page<C: Curve + 'static>(
        &self,
        cx: &mut impl OwnerContext,
        page: usize,
        duration: Duration,
        curve: C,
    ) -> bool {
        match (self.scrollable(cx), self.pixels_of(cx, page)) {
            (Some(target), Some(pixels)) => target.animate_to(cx, pixels, duration, curve),
            _ => false,
        }
    }

    /// Animates to the next page.
    pub fn next_page<C: Curve + 'static>(
        &self,
        cx: &mut impl OwnerContext,
        duration: Duration,
        curve: C,
    ) -> bool {
        let Some(page) = self.page(cx) else {
            return false;
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let next = page.round().max(0.0) as usize + 1;
        self.animate_to_page(cx, next, duration, curve)
    }

    /// Animates to the previous page.
    pub fn previous_page<C: Curve + 'static>(
        &self,
        cx: &mut impl OwnerContext,
        duration: Duration,
        curve: C,
    ) -> bool {
        let Some(page) = self.page(cx) else {
            return false;
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let previous = (page.round().max(1.0) as usize) - 1;
        self.animate_to_page(cx, previous, duration, curve)
    }
}

/// A scrollable list of pages, each filling `viewport_fraction` of the
/// viewport. Flutter's `PageView`.
///
/// `on_page_changed` is called with the rounded page whenever it changes
/// during scrolling, from the page view's own scroll updates (depth 0), as
/// in Flutter. Not implemented: `keepPage`/`PageStorage`, `padEnds: false`,
/// and the one-viewport cache extent of `allowImplicitScrolling` (the cache
/// extent is 0).
#[derive(Clone)]
pub struct PageView {
    /// The axis. Default horizontal.
    pub scroll_direction: Axis,
    /// Whether pages run right to left or bottom to top.
    pub reverse: bool,
    /// The controller. `None` uses a private one.
    pub controller: Option<PageController>,
    /// Extra physics, below the page snapping.
    pub physics: Option<Rc<dyn ScrollPhysics>>,
    /// Whether scrolling settles on whole pages. Default true.
    pub page_snapping: bool,
    /// Called with the new page when the rounded page changes.
    pub on_page_changed: Option<ValueCallback<usize>>,
    /// When drags report their start.
    pub drag_start_behavior: DragStartBehavior,
    /// Where the pages come from.
    pub delegate: SliverChildDelegate,
}

impl fmt::Debug for PageView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageView")
            .field("scroll_direction", &self.scroll_direction)
            .field("reverse", &self.reverse)
            .field("controller", &self.controller)
            .field("page_snapping", &self.page_snapping)
            .field("delegate", &self.delegate)
            .finish_non_exhaustive()
    }
}

impl PageView {
    /// Pages from `children`.
    pub fn new(children: Vec<Widget>) -> Self {
        Self::from_delegate(SliverChildListDelegate::new(children))
    }

    /// Pages built on demand.
    pub fn builder(
        item_count: Option<usize>,
        builder: impl Fn(&mut BuildCx<'_>, usize) -> Option<Widget> + 'static,
    ) -> Self {
        Self::from_delegate(SliverChildBuilderDelegate::new(item_count, builder))
    }

    /// Pages from any delegate.
    pub fn from_delegate(delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            scroll_direction: Axis::Horizontal,
            reverse: false,
            controller: None,
            physics: None,
            page_snapping: true,
            on_page_changed: None,
            drag_start_behavior: DragStartBehavior::Start,
            delegate: delegate.into(),
        }
    }

    /// Sets the controller.
    pub fn controller(mut self, controller: PageController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the axis.
    pub fn scroll_direction(mut self, axis: Axis) -> Self {
        self.scroll_direction = axis;
        self
    }

    /// Sets `reverse`.
    pub fn reverse(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    /// Sets `page_snapping`.
    pub fn page_snapping(mut self, snapping: bool) -> Self {
        self.page_snapping = snapping;
        self
    }

    /// Sets extra physics.
    pub fn physics(mut self, physics: impl ScrollPhysics + 'static) -> Self {
        self.physics = Some(Rc::new(physics));
        self
    }

    /// Sets the page change callback.
    pub fn on_page_changed(mut self, f: impl Fn(&mut crate::EventCx<'_>, usize) + 'static) -> Self {
        self.on_page_changed = Some(Rc::new(f));
        self
    }
}

/// The state of a [`PageView`]: its private controller and the last page
/// reported to `on_page_changed`.
#[derive(Debug)]
pub struct PageViewState {
    own_controller: PageController,
    last_page: usize,
}

impl PageViewState {
    /// The page last reported to `on_page_changed` (initially the initial
    /// page).
    pub fn last_reported_page(&self) -> usize {
        self.last_page
    }
}

impl StatefulWidget for PageView {
    type State = PageViewState;

    fn create_state(&self) -> PageViewState {
        let own_controller = PageController::new();
        let controller = self.controller.unwrap_or(own_controller);
        PageViewState {
            own_controller,
            last_page: controller.initial_page,
        }
    }
}

impl State<PageView> for PageViewState {
    fn build(&mut self, widget: &PageView, cx: &mut BuildCx<'_>) -> Widget {
        let controller = widget.controller.unwrap_or(self.own_controller);
        let fraction = controller.viewport_fraction;
        let axis_direction = AxisDirection::from_axis(widget.scroll_direction, widget.reverse);
        let physics = if widget.page_snapping {
            Some(page_physics(fraction, widget.physics.as_deref()))
        } else {
            widget.physics.clone()
        };
        let mut viewport = Viewport::new(
            axis_direction,
            vec![SliverFillViewport::new(fraction, widget.delegate.clone()).into_widget()],
        )
        .cache_extent(0.0);
        viewport.allow_implicit_scrolling = false;
        let mut scrollable = Scrollable::new(axis_direction, viewport)
            .physics_rc(physics)
            .controller(controller.scroll_controller())
            .drag_start_behavior(widget.drag_start_behavior);
        #[allow(clippy::cast_precision_loss)]
        let initial_page = controller.initial_page as f64;
        scrollable.page = Some(PageConfig {
            viewport_fraction: fraction,
            initial_page,
        });
        let element = cx.element();
        let callback = widget.on_page_changed.clone();
        NotificationListener::<ScrollNotification>::with_depth(scrollable, move |cx, notification, depth| {
            if depth != 0 {
                return false;
            }
            let ScrollNotification::ScrollUpdate { metrics, .. } = notification else {
                return false;
            };
            let Some(callback) = &callback else {
                return false;
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let page = PageMetrics::new(*metrics, fraction).page().round().max(0.0) as usize;
            let changed = cx
                .owner_mut()
                .with_state_mut::<PageViewState, _>(element, |s| {
                    let changed = s.last_page != page;
                    s.last_page = page;
                    changed
                })
                .unwrap_or(false);
            if changed {
                callback(cx, page);
            }
            false
        })
        .into_widget()
    }
}
