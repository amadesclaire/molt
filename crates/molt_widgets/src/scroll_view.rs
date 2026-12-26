//! Scroll views: [`ScrollView`] (the shared settings), [`CustomScrollView`],
//! [`ListView`], [`GridView`] and [`SingleChildScrollView`].
//!
//! Each builds a [`Scrollable`] around a viewport. Lists and grids put a
//! lazy sliver in a [`Viewport`] (or a [`ShrinkWrappingViewport`] with
//! `shrink_wrap`), so only the children in view and in the cache area are
//! built.

use std::fmt;
use std::rc::Rc;

use molt_core::{Axis, AxisDirection, Clip, EdgeInsets};
use molt_gestures::DragStartBehavior;
use molt_render::SliverGridDelegate;
use molt_scroll::ScrollPhysics;

use crate::basic::Padding;
use crate::context::BuildCx;
use crate::scrollable::{ScrollController, Scrollable};
use crate::sliver::{
    SliverChildBuilderDelegate, SliverChildDelegate, SliverChildListDelegate, SliverFixedExtentList,
    SliverGrid, SliverList, SliverPadding,
};
use crate::viewport::{ShrinkWrappingViewport, SingleChildViewport, Viewport};
use crate::widget::{IntoWidget, StatelessWidget, Widget};

/// The settings every scroll view shares. Flutter's `ScrollView` fields.
#[derive(Clone)]
pub struct ScrollView {
    /// The axis along which the view scrolls. Default vertical.
    pub scroll_direction: Axis,
    /// Whether the view scrolls toward up or left (its start is at the
    /// bottom or right).
    pub reverse: bool,
    /// The controller.
    pub controller: Option<ScrollController>,
    /// The physics, on top of the [`ScrollConfiguration`](crate::ScrollConfiguration)'s.
    pub physics: Option<Rc<dyn ScrollPhysics>>,
    /// Whether the view is as long as its content (up to its constraints)
    /// instead of as long as allowed.
    pub shrink_wrap: bool,
    /// Padding around the slivers.
    pub padding: Option<EdgeInsets>,
    /// Pixels laid out beyond each edge. `None` is 250.
    pub cache_extent: Option<f64>,
    /// When drags report their start.
    pub drag_start_behavior: DragStartBehavior,
    /// How the viewport clips.
    pub clip_behavior: Clip,
}

impl Default for ScrollView {
    fn default() -> Self {
        Self {
            scroll_direction: Axis::Vertical,
            reverse: false,
            controller: None,
            physics: None,
            shrink_wrap: false,
            padding: None,
            cache_extent: None,
            drag_start_behavior: DragStartBehavior::Start,
            clip_behavior: Clip::HardEdge,
        }
    }
}

impl fmt::Debug for ScrollView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScrollView")
            .field("scroll_direction", &self.scroll_direction)
            .field("reverse", &self.reverse)
            .field("controller", &self.controller)
            .field("physics", &self.physics)
            .field("shrink_wrap", &self.shrink_wrap)
            .field("padding", &self.padding)
            .finish_non_exhaustive()
    }
}

impl ScrollView {
    /// The direction in which the scroll offset increases. Flutter's
    /// `getAxisDirectionFromAxisReverseAndDirectionality`, left to right.
    pub fn axis_direction(&self) -> AxisDirection {
        AxisDirection::from_axis(self.scroll_direction, self.reverse)
    }

    /// The scrollable and viewport around `slivers`, padded by `padding`.
    /// Flutter's `ScrollView.build` with `buildViewport`.
    pub fn build_slivers(&self, slivers: Vec<Widget>) -> Widget {
        self.build_slivers_centered(slivers, None)
    }

    /// [`build_slivers`](Self::build_slivers) with the viewport's center
    /// sliver key.
    pub(crate) fn build_slivers_centered(
        &self,
        mut slivers: Vec<Widget>,
        center: Option<crate::key::Key>,
    ) -> Widget {
        let direction = self.axis_direction();
        if let Some(padding) = self.padding
            && slivers.len() == 1
            && let Some(sliver) = slivers.pop()
        {
            slivers.push(SliverPadding::new(padding, sliver).into_widget());
        }
        let cache_extent = self
            .cache_extent
            .unwrap_or(molt_render::objects::viewport::DEFAULT_CACHE_EXTENT);
        let viewport = if self.shrink_wrap {
            let mut v = ShrinkWrappingViewport::new(direction, slivers);
            v.cache_extent = cache_extent;
            v.clip_behavior = self.clip_behavior;
            v.into_widget()
        } else {
            let mut v = Viewport::new(direction, slivers).cache_extent(cache_extent);
            v.clip_behavior = self.clip_behavior;
            v.center = center;
            v.into_widget()
        };
        self.scrollable(viewport)
    }

    /// The scrollable around `viewport`.
    pub fn scrollable(&self, viewport: Widget) -> Widget {
        let mut scrollable = Scrollable::new(self.axis_direction(), viewport)
            .physics_rc(self.physics.clone())
            .drag_start_behavior(self.drag_start_behavior);
        scrollable.controller = self.controller;
        scrollable.into_widget()
    }
}

/// Builder methods shared by the scroll views, forwarding to their
/// [`ScrollView`] settings.
macro_rules! scroll_view_setters {
    ($ty:ident) => {
        impl $ty {
            /// Sets the scroll axis.
            pub fn scroll_direction(mut self, axis: Axis) -> Self {
                self.view.scroll_direction = axis;
                self
            }

            /// Sets whether the view scrolls toward up or left.
            pub fn reverse(mut self, reverse: bool) -> Self {
                self.view.reverse = reverse;
                self
            }

            /// Sets the controller.
            pub fn controller(mut self, controller: ScrollController) -> Self {
                self.view.controller = Some(controller);
                self
            }

            /// Sets the physics.
            pub fn physics(mut self, physics: impl ScrollPhysics + 'static) -> Self {
                self.view.physics = Some(Rc::new(physics));
                self
            }

            /// Sets whether the view shrink-wraps its content.
            pub fn shrink_wrap(mut self, shrink_wrap: bool) -> Self {
                self.view.shrink_wrap = shrink_wrap;
                self
            }

            /// Sets the padding.
            pub fn padding(mut self, padding: EdgeInsets) -> Self {
                self.view.padding = Some(padding);
                self
            }

            /// Sets the cache extent.
            pub fn cache_extent(mut self, cache_extent: f64) -> Self {
                self.view.cache_extent = Some(cache_extent);
                self
            }

            /// Sets when drags report their start.
            pub fn drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
                self.view.drag_start_behavior = behavior;
                self
            }
        }
    };
}

/// A scroll view of any slivers. Flutter's `CustomScrollView`.
#[derive(Clone, Debug)]
pub struct CustomScrollView {
    /// The shared settings. `padding` is ignored here, as in Flutter.
    pub view: ScrollView,
    /// The slivers.
    pub slivers: Vec<Widget>,
    /// The key of the sliver at scroll offset zero, Flutter's `center`.
    pub center: Option<crate::key::Key>,
}

impl CustomScrollView {
    /// A view of `slivers`.
    pub fn new(slivers: Vec<Widget>) -> Self {
        Self {
            view: ScrollView::default(),
            slivers,
            center: None,
        }
    }
}

pub(crate) use scroll_view_setters;

scroll_view_setters!(CustomScrollView);

impl StatelessWidget for CustomScrollView {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut view = self.view.clone();
        view.padding = None;
        view.build_slivers_centered(self.slivers.clone(), self.center.clone())
    }
}

/// A scrolling list. Flutter's `ListView`: one [`SliverList`] (or
/// [`SliverFixedExtentList`] with `item_extent`) in a scroll view.
#[derive(Clone, Debug)]
pub struct ListView {
    /// The shared settings.
    pub view: ScrollView,
    /// Where the children come from.
    pub delegate: SliverChildDelegate,
    /// A fixed main axis extent for every child, which lets the list
    /// compute which children are in view without laying out the others.
    pub item_extent: Option<f64>,
}

impl ListView {
    /// A list of `children`. They are mounted lazily, but all are built
    /// up front by the caller, so prefer [`builder`](Self::builder) for
    /// long lists.
    pub fn new(children: Vec<Widget>) -> Self {
        Self::from_delegate(SliverChildListDelegate::new(children))
    }

    /// A list whose children `builder` builds on demand. `item_count`
    /// `None` ends the list where the builder first returns `None`.
    pub fn builder(
        item_count: Option<usize>,
        builder: impl Fn(&mut BuildCx<'_>, usize) -> Option<Widget> + 'static,
    ) -> Self {
        Self::from_delegate(SliverChildBuilderDelegate::new(item_count, builder))
    }

    /// `item_count` items with a separator between each two. Flutter's
    /// `ListView.separated`: child `2i` is item `i`, child `2i + 1` is the
    /// separator after it, and only items get semantic indexes.
    pub fn separated(
        item_count: usize,
        item_builder: impl Fn(&mut BuildCx<'_>, usize) -> Widget + 'static,
        separator_builder: impl Fn(&mut BuildCx<'_>, usize) -> Widget + 'static,
    ) -> Self {
        let count = (item_count * 2).saturating_sub(1);
        let delegate = SliverChildBuilderDelegate::new(Some(count), move |cx, index| {
            let item = index / 2;
            Some(if index % 2 == 0 {
                item_builder(cx, item)
            } else {
                separator_builder(cx, item)
            })
        })
        .semantic_index_callback(|_, index| (index % 2 == 0).then_some(index / 2));
        Self::from_delegate(delegate)
    }

    /// A list from any delegate. Flutter's `ListView.custom`.
    pub fn from_delegate(delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            view: ScrollView::default(),
            delegate: delegate.into(),
            item_extent: None,
        }
    }

    /// Sets a fixed extent for every child.
    pub fn item_extent(mut self, extent: f64) -> Self {
        self.item_extent = Some(extent);
        self
    }
}

scroll_view_setters!(ListView);

impl StatelessWidget for ListView {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let sliver = match self.item_extent {
            Some(extent) => SliverFixedExtentList::new(extent, self.delegate.clone()).into_widget(),
            None => SliverList::new(self.delegate.clone()).into_widget(),
        };
        self.view.build_slivers(vec![sliver])
    }
}

/// A scrolling grid. Flutter's `GridView`: one [`SliverGrid`] in a scroll
/// view.
#[derive(Clone, Debug)]
pub struct GridView {
    /// The shared settings.
    pub view: ScrollView,
    /// How tiles are sized.
    pub grid_delegate: SliverGridDelegate,
    /// Where the children come from.
    pub delegate: SliverChildDelegate,
}

impl GridView {
    /// `cross_axis_count` square tiles per row. Flutter's `GridView.count`.
    pub fn count(cross_axis_count: usize, children: Vec<Widget>) -> Self {
        Self::custom(
            SliverGridDelegate::fixed_cross_axis_count(cross_axis_count),
            SliverChildListDelegate::new(children),
        )
    }

    /// Square tiles at most `max_cross_axis_extent` across. Flutter's
    /// `GridView.extent`.
    pub fn extent(max_cross_axis_extent: f64, children: Vec<Widget>) -> Self {
        Self::custom(
            SliverGridDelegate::max_cross_axis_extent(max_cross_axis_extent),
            SliverChildListDelegate::new(children),
        )
    }

    /// Tiles built on demand. Flutter's `GridView.builder`.
    pub fn builder(
        grid_delegate: SliverGridDelegate,
        item_count: Option<usize>,
        builder: impl Fn(&mut BuildCx<'_>, usize) -> Option<Widget> + 'static,
    ) -> Self {
        Self::custom(
            grid_delegate,
            SliverChildBuilderDelegate::new(item_count, builder),
        )
    }

    /// A grid from any delegates. Flutter's `GridView.custom`.
    pub fn custom(grid_delegate: SliverGridDelegate, delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            view: ScrollView::default(),
            grid_delegate,
            delegate: delegate.into(),
        }
    }

    /// Sets the spacing between rows (`main`) and columns (`cross`).
    pub fn spacing(mut self, main: f64, cross: f64) -> Self {
        self.grid_delegate = self.grid_delegate.with_spacing(main, cross);
        self
    }

    /// Sets the tiles' cross over main axis extent.
    pub fn child_aspect_ratio(mut self, ratio: f64) -> Self {
        self.grid_delegate = self.grid_delegate.with_child_aspect_ratio(ratio);
        self
    }
}

scroll_view_setters!(GridView);

impl StatelessWidget for GridView {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let sliver = SliverGrid::new(self.grid_delegate, self.delegate.clone()).into_widget();
        self.view.build_slivers(vec![sliver])
    }
}

/// One box that scrolls. Flutter's `SingleChildScrollView`.
#[derive(Clone, Debug)]
pub struct SingleChildScrollView {
    /// The shared settings. `shrink_wrap` and `cache_extent` do not apply.
    pub view: ScrollView,
    /// The child.
    pub child: Widget,
}

impl SingleChildScrollView {
    /// A scroll view around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            view: ScrollView::default(),
            child: child.into_widget(),
        }
    }
}

scroll_view_setters!(SingleChildScrollView);

impl StatelessWidget for SingleChildScrollView {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let child = match self.view.padding {
            Some(padding) => Padding::new(padding).child(self.child.clone()).into_widget(),
            None => self.child.clone(),
        };
        let mut viewport = SingleChildViewport::new(self.view.axis_direction(), child);
        viewport.clip_behavior = self.view.clip_behavior;
        self.view.scrollable(viewport.into_widget())
    }
}
