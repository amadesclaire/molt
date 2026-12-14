//! Sliver widgets: the lazy lists and grids ([`SliverList`],
//! [`SliverFixedExtentList`], [`SliverGrid`], [`SliverFillViewport`]) with
//! their child delegates, and the single-child slivers
//! ([`SliverToBoxAdapter`], [`SliverPadding`], [`SliverFillRemaining`]).
//!
//! # Lazy children without re-entrant layout
//!
//! Flutter's `RenderSliverList` calls back into its element in the middle
//! of layout to build or drop children. Here layout cannot call the widget
//! layer. A lazy sliver lays out the children it has and leaves a
//! [`ChildRequest`](molt_render::ChildRequest) in the render tree's
//! [`SliverChildRequests`] service. After layout the
//! [`BuildOwner`](crate::BuildOwner) drains the service, hands each request
//! to the sliver's element ([`LazySliverState`]), rebuilds those elements
//! and lays out again, until no request is left (see
//! [`BuildOwner::pump`](crate::BuildOwner::pump)).
//!
//! The element keeps the built child widget of every live index. Each child
//! is wrapped in a private parent data widget that sets
//! [`SliverMultiBoxParentData`] when the child is inserted or its index
//! changes (never otherwise, since the sliver writes the layout offset in
//! the same data), and keyed by the child's own key or else by its index,
//! so states follow their key, or their index for unkeyed children.
//! Children are placed in index order. A child the sliver drops is removed
//! with its state, unless it is kept alive: the delegates wrap every child
//! in an [`AutomaticKeepAlive`](crate::AutomaticKeepAlive) by default
//! (`add_automatic_keep_alives`), which sets the parent data's
//! `keep_alive` flag while a state below wants it, and a dormant kept-alive
//! child stays mounted until its index is needed again (see
//! [`crate::KeepAlive`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::rc::Rc;

use molt_core::EdgeInsets;
use molt_render::objects::DEFAULT_ESTIMATED_CHILD_EXTENT;
use molt_render::{
    RenderId, RenderObject, RenderSliverFillRemaining, RenderSliverFillViewport, RenderSliverFixedExtentList,
    RenderSliverGrid, RenderSliverList, RenderSliverPadding, RenderSliverToBoxAdapter, SliverChildRequests,
    SliverGridDelegate, SliverMultiBoxParentData,
};

use crate::basic::RepaintBoundary;
use crate::context::{BuildCx, owner_of_mut};
use crate::element::ElementId;
use crate::key::Key;
use crate::owner::BuildOwner;
use crate::semantics::IndexedSemantics;
use crate::widget::{
    Children, IntoWidget, ParentDataWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget,
};

// ---------------------------------------------------------------------------
// Delegates.

/// Builds the child at an index, or `None` past the end of the list.
pub type SliverChildBuilder = Rc<dyn Fn(&mut BuildCx<'_>, usize) -> Option<Widget>>;

/// Maps a built child and its index to its semantic index, or `None` for
/// a child that has none (a separator).
pub type SemanticIndexCallback = Rc<dyn Fn(&Widget, usize) -> Option<usize>>;

/// Maps a child key to the child's current index, so a keyed child that
/// moved keeps its state. Flutter's `findChildIndexCallback`.
pub type FindChildIndexCallback = Rc<dyn Fn(&Key) -> Option<usize>>;

/// Children built on demand by a callback. Flutter's
/// `SliverChildBuilderDelegate`.
#[derive(Clone)]
pub struct SliverChildBuilderDelegate {
    /// Builds the child at an index. Returning `None` ends the list there
    /// when `child_count` is `None`.
    pub builder: SliverChildBuilder,
    /// The number of children, `None` for a list that ends where the
    /// builder first returns `None`.
    pub child_count: Option<usize>,
    /// Whether each child gets a [`RepaintBoundary`]. Default true.
    pub add_repaint_boundaries: bool,
    /// Whether each child gets an [`IndexedSemantics`]. Default true.
    pub add_semantic_indexes: bool,
    /// Whether each child gets an
    /// [`AutomaticKeepAlive`](crate::AutomaticKeepAlive). Default true.
    pub add_automatic_keep_alives: bool,
    /// Added to every semantic index.
    pub semantic_index_offset: usize,
    /// The semantic index of a child. `None` uses the child's index.
    pub semantic_index_callback: Option<SemanticIndexCallback>,
    /// Finds the new index of a keyed child after the delegate changed.
    pub find_child_index: Option<FindChildIndexCallback>,
}

impl fmt::Debug for SliverChildBuilderDelegate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliverChildBuilderDelegate")
            .field("child_count", &self.child_count)
            .field("add_repaint_boundaries", &self.add_repaint_boundaries)
            .field("add_semantic_indexes", &self.add_semantic_indexes)
            .finish_non_exhaustive()
    }
}

impl SliverChildBuilderDelegate {
    /// Children from `builder`, `child_count` of them (`None`: until the
    /// builder returns `None`).
    pub fn new(
        child_count: Option<usize>,
        builder: impl Fn(&mut BuildCx<'_>, usize) -> Option<Widget> + 'static,
    ) -> Self {
        Self {
            builder: Rc::new(builder),
            child_count,
            add_repaint_boundaries: true,
            add_semantic_indexes: true,
            add_automatic_keep_alives: true,
            semantic_index_offset: 0,
            semantic_index_callback: None,
            find_child_index: None,
        }
    }

    /// Sets the find-child-index callback.
    pub fn find_child_index(mut self, f: impl Fn(&Key) -> Option<usize> + 'static) -> Self {
        self.find_child_index = Some(Rc::new(f));
        self
    }

    /// Sets the semantic index callback.
    pub fn semantic_index_callback(mut self, f: impl Fn(&Widget, usize) -> Option<usize> + 'static) -> Self {
        self.semantic_index_callback = Some(Rc::new(f));
        self
    }
}

/// A fixed list of children. Flutter's `SliverChildListDelegate`. The
/// children are still mounted lazily.
#[derive(Clone, Debug)]
pub struct SliverChildListDelegate {
    /// The children.
    pub children: Vec<Widget>,
    /// Whether each child gets a [`RepaintBoundary`]. Default true.
    pub add_repaint_boundaries: bool,
    /// Whether each child gets an [`IndexedSemantics`]. Default true.
    pub add_semantic_indexes: bool,
    /// Whether each child gets an
    /// [`AutomaticKeepAlive`](crate::AutomaticKeepAlive). Default true.
    pub add_automatic_keep_alives: bool,
    /// Added to every semantic index.
    pub semantic_index_offset: usize,
}

impl SliverChildListDelegate {
    /// A delegate for `children`.
    pub fn new(children: Vec<Widget>) -> Self {
        Self {
            children,
            add_repaint_boundaries: true,
            add_semantic_indexes: true,
            add_automatic_keep_alives: true,
            semantic_index_offset: 0,
        }
    }
}

/// Where a lazy sliver gets its children. Flutter's `SliverChildDelegate`.
#[derive(Clone, Debug)]
pub enum SliverChildDelegate {
    /// Built by a callback.
    Builder(SliverChildBuilderDelegate),
    /// A fixed list.
    List(SliverChildListDelegate),
}

impl From<SliverChildBuilderDelegate> for SliverChildDelegate {
    fn from(d: SliverChildBuilderDelegate) -> Self {
        Self::Builder(d)
    }
}

impl From<SliverChildListDelegate> for SliverChildDelegate {
    fn from(d: SliverChildListDelegate) -> Self {
        Self::List(d)
    }
}

impl SliverChildDelegate {
    /// The number of children, if known up front.
    pub fn child_count(&self) -> Option<usize> {
        match self {
            Self::Builder(d) => d.child_count,
            Self::List(d) => Some(d.children.len()),
        }
    }

    /// The index of the child with `key`, if the delegate can tell.
    pub fn find_child_index(&self, key: &Key) -> Option<usize> {
        match self {
            Self::Builder(d) => d.find_child_index.as_ref().and_then(|f| f(key)),
            Self::List(d) => d.children.iter().position(|c| c.key() == Some(key)),
        }
    }

    /// Builds the child at `index`, unwrapped. `None` past the end.
    pub fn build_child(&self, cx: &mut BuildCx<'_>, index: usize) -> Option<Widget> {
        match self {
            Self::Builder(d) => {
                if d.child_count.is_some_and(|n| index >= n) {
                    return None;
                }
                (d.builder)(cx, index)
            }
            Self::List(d) => d.children.get(index).cloned(),
        }
    }

    /// Wraps a built child the way the delegate asks.
    fn wrap(&self, child: Widget, index: usize) -> Widget {
        let (boundaries, semantics, offset) = match self {
            Self::Builder(d) => (
                d.add_repaint_boundaries,
                d.add_semantic_indexes,
                d.semantic_index_offset,
            ),
            Self::List(d) => (
                d.add_repaint_boundaries,
                d.add_semantic_indexes,
                d.semantic_index_offset,
            ),
        };
        let keep_alives = match self {
            Self::Builder(d) => d.add_automatic_keep_alives,
            Self::List(d) => d.add_automatic_keep_alives,
        };
        let semantic_index = match self {
            Self::Builder(SliverChildBuilderDelegate {
                semantic_index_callback: Some(f),
                ..
            }) => f(&child, index),
            _ => Some(index),
        };
        let mut wrapped = child;
        if boundaries {
            wrapped = RepaintBoundary::new(wrapped).into_widget();
        }
        if semantics && let Some(semantic_index) = semantic_index {
            wrapped = IndexedSemantics::new(semantic_index + offset, wrapped).into_widget();
        }
        if keep_alives {
            wrapped = crate::keep_alive::AutomaticKeepAlive::new(wrapped).into_widget();
        }
        wrapped
    }
}

// ---------------------------------------------------------------------------
// The lazy element.

/// The key of a lazy child's slot: the child's own key, or its index.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SliverSlotKey {
    Index(usize),
    Child(Key),
}

/// Sets [`SliverMultiBoxParentData`] on a lazy child.
#[derive(Clone, Debug)]
pub(crate) struct SliverIndexed {
    pub(crate) index: usize,
    child: Widget,
}

impl ParentDataWidget for SliverIndexed {
    type Data = SliverMultiBoxParentData;

    fn child(&self) -> &Widget {
        &self.child
    }

    fn parent_data(&self) -> SliverMultiBoxParentData {
        SliverMultiBoxParentData::new(self.index)
    }

    fn should_apply(&self, current: Option<&SliverMultiBoxParentData>) -> bool {
        // The sliver owns `layout_offset` and `KeepAlive` owns
        // `keep_alive`; replacing the data resets both.
        current.is_none_or(|d| d.index != self.index)
    }
}

/// One live child of a lazy sliver.
#[derive(Clone, Debug)]
struct LiveChild {
    /// The wrapped, keyed widget given to the render widget.
    widget: Widget,
    /// The key of the built child, for `find_child_index`.
    key: Option<Key>,
}

/// The state of every lazy sliver widget: the built children by index and
/// the indices its render object asked for. Flutter's
/// `SliverMultiBoxAdaptorElement`.
#[derive(Debug, Default)]
pub struct LazySliverState {
    live: BTreeMap<usize, LiveChild>,
    wanted: BTreeSet<usize>,
    rebuild_all: bool,
    /// The end found by a builder that returned `None`.
    end: Option<usize>,
    /// Indices built so far, for tests and diagnostics.
    built: u64,
}

impl LazySliverState {
    /// The indices of the children that are built, in order.
    pub fn live_indices(&self) -> Vec<usize> {
        self.live.keys().copied().collect()
    }

    /// How many times a child was built by the delegate.
    pub fn build_calls(&self) -> u64 {
        self.built
    }

    /// The known number of children: the delegate's, or the end a builder
    /// reported.
    fn limit(&self, delegate: &SliverChildDelegate) -> Option<usize> {
        delegate.child_count().or(self.end)
    }

    fn build_one(&mut self, delegate: &SliverChildDelegate, cx: &mut BuildCx<'_>, index: usize) {
        if self.limit(delegate).is_some_and(|n| index >= n) {
            return;
        }
        self.built += 1;
        match delegate.build_child(cx, index) {
            Some(child) => {
                let key = child.key().cloned();
                let slot = match &key {
                    Some(key) => SliverSlotKey::Child(key.clone()),
                    None => SliverSlotKey::Index(index),
                };
                let widget = SliverIndexed {
                    index,
                    child: delegate.wrap(child, index),
                }
                .with_key(Key::value(slot));
                self.live.insert(index, LiveChild { widget, key });
            }
            None => {
                self.end = Some(self.end.map_or(index, |e| e.min(index)));
            }
        }
    }

    /// Rebuilds the live children and the wanted ones, and returns the
    /// children in index order with the known child count.
    fn update(
        &mut self,
        delegate: &SliverChildDelegate,
        cx: &mut BuildCx<'_>,
    ) -> (Vec<Widget>, Option<usize>) {
        if std::mem::take(&mut self.rebuild_all) {
            let old = std::mem::take(&mut self.live);
            self.end = None;
            let indices: BTreeSet<usize> = old
                .iter()
                .map(|(&index, child)| {
                    child
                        .key
                        .as_ref()
                        .and_then(|k| delegate.find_child_index(k))
                        .unwrap_or(index)
                })
                .collect();
            for index in indices {
                self.build_one(delegate, cx, index);
            }
        }
        for index in std::mem::take(&mut self.wanted) {
            if !self.live.contains_key(&index) {
                self.build_one(delegate, cx, index);
            }
        }
        let limit = self.limit(delegate);
        if let Some(limit) = limit {
            self.live.retain(|&i, _| i < limit);
        }
        (self.live.values().map(|c| c.widget.clone()).collect(), limit)
    }

    /// Takes a request: drops `removed`, wants every index in `needed` that
    /// is not built. Returns whether anything changed.
    fn apply_request(&mut self, removed: &[usize], needed: Option<std::ops::RangeInclusive<usize>>) -> bool {
        let mut changed = false;
        for index in removed {
            changed |= self.live.remove(index).is_some();
        }
        if let Some(needed) = needed {
            for index in needed {
                if self.end.is_some_and(|e| index >= e) {
                    break;
                }
                if !self.live.contains_key(&index) {
                    changed |= self.wanted.insert(index);
                }
            }
        }
        changed
    }
}

impl BuildOwner {
    /// Hands every pending [`SliverChildRequests`] entry to its lazy
    /// sliver element and marks those that changed for a rebuild. Returns
    /// whether any did.
    pub(crate) fn fulfil_sliver_requests(&mut self) -> bool {
        let requests = self
            .render
            .service_mut::<SliverChildRequests>()
            .map(SliverChildRequests::drain)
            .unwrap_or_default();
        if requests.is_empty() {
            return false;
        }
        let by_render: HashMap<RenderId, ElementId> = self
            .scroll
            .lazy_slivers
            .iter()
            .filter_map(|&e| Some((self.render_object_of(e)?, e)))
            .collect();
        let mut work = false;
        for (sliver, request) in requests {
            let Some(&element) = by_render.get(&sliver) else {
                continue;
            };
            let mut removed = Vec::new();
            if !request.remove.is_empty() {
                for render_element in self.elements.children(element) {
                    for child in self.elements.children(render_element) {
                        if let Some(id) = self.render_object_of(child)
                            && request.remove.contains(&id)
                            && let Some(w) =
                                self.widget(child).and_then(|w| w.downcast_ref::<SliverIndexed>())
                        {
                            removed.push(w.index);
                        }
                    }
                }
            }
            let changed = self
                .with_state_mut::<LazySliverState, _>(element, |s| {
                    s.apply_request(&removed, request.needed())
                })
                .unwrap_or(false);
            if changed {
                self.mark_needs_build(element);
                work = true;
            }
        }
        work
    }
}

// ---------------------------------------------------------------------------
// Render widgets of the lazy slivers.

/// The render object settings of one kind of lazy sliver.
trait LazyConfig: Clone + PartialEq + fmt::Debug + 'static {
    type Render: RenderObject;
    fn create(&self, child_count: Option<usize>) -> Self::Render;
    fn differs(&self, render: &Self::Render, child_count: Option<usize>) -> bool;
    fn apply(&self, render: &mut Self::Render, child_count: Option<usize>);
}

#[derive(Clone, Debug, PartialEq)]
struct ListConfig;

impl LazyConfig for ListConfig {
    type Render = RenderSliverList;
    fn create(&self, child_count: Option<usize>) -> RenderSliverList {
        RenderSliverList::new(child_count, DEFAULT_ESTIMATED_CHILD_EXTENT)
    }
    fn differs(&self, render: &RenderSliverList, child_count: Option<usize>) -> bool {
        render.child_count != child_count
    }
    fn apply(&self, render: &mut RenderSliverList, child_count: Option<usize>) {
        render.child_count = child_count;
    }
}

#[derive(Clone, Debug, PartialEq)]
struct FixedConfig(f64);

impl LazyConfig for FixedConfig {
    type Render = RenderSliverFixedExtentList;
    fn create(&self, child_count: Option<usize>) -> RenderSliverFixedExtentList {
        RenderSliverFixedExtentList::new(self.0, child_count)
    }
    fn differs(&self, render: &RenderSliverFixedExtentList, child_count: Option<usize>) -> bool {
        render.child_count != child_count || render.item_extent != self.0
    }
    fn apply(&self, render: &mut RenderSliverFixedExtentList, child_count: Option<usize>) {
        render.child_count = child_count;
        render.item_extent = self.0;
    }
}

#[derive(Clone, Debug, PartialEq)]
struct FillViewportConfig(f64);

impl LazyConfig for FillViewportConfig {
    type Render = RenderSliverFillViewport;
    fn create(&self, child_count: Option<usize>) -> RenderSliverFillViewport {
        RenderSliverFillViewport::new(self.0, child_count)
    }
    fn differs(&self, render: &RenderSliverFillViewport, child_count: Option<usize>) -> bool {
        render.child_count != child_count || render.viewport_fraction != self.0
    }
    fn apply(&self, render: &mut RenderSliverFillViewport, child_count: Option<usize>) {
        render.child_count = child_count;
        render.viewport_fraction = self.0;
    }
}

#[derive(Clone, Debug, PartialEq)]
struct GridConfig(SliverGridDelegate);

impl LazyConfig for GridConfig {
    type Render = RenderSliverGrid;
    fn create(&self, child_count: Option<usize>) -> RenderSliverGrid {
        RenderSliverGrid::new(self.0, child_count)
    }
    fn differs(&self, render: &RenderSliverGrid, child_count: Option<usize>) -> bool {
        render.child_count != child_count || render.delegate != self.0
    }
    fn apply(&self, render: &mut RenderSliverGrid, child_count: Option<usize>) {
        render.child_count = child_count;
        render.delegate = self.0;
    }
}

/// The render object widget a lazy sliver state builds.
#[derive(Clone, Debug)]
struct LazySliverRender<C> {
    config: C,
    child_count: Option<usize>,
    children: Vec<Widget>,
}

impl<C: LazyConfig> RenderObjectWidget for LazySliverRender<C> {
    type Render = C::Render;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> C::Render {
        self.config.create(self.child_count)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, C::Render>) {
        let count = self.child_count;
        render.layout_if(|r| self.config.differs(r, count), |r| self.config.apply(r, count));
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

macro_rules! lazy_sliver {
    ($(#[$doc:meta])* $name:ident { $($(#[$fdoc:meta])* $field:ident : $ty:ty),* } => |$s:ident| $config:expr) => {
        $(#[$doc])*
        #[derive(Clone, Debug)]
        pub struct $name {
            /// Where the children come from.
            pub delegate: SliverChildDelegate,
            $($(#[$fdoc])* pub $field: $ty,)*
        }

        impl StatefulWidget for $name {
            type State = LazySliverState;

            fn create_state(&self) -> LazySliverState {
                LazySliverState::default()
            }
        }

        impl State<$name> for LazySliverState {
            fn init_state(&mut self, _widget: &$name, cx: &mut BuildCx<'_>) {
                let element = cx.element();
                owner_of_mut(cx).scroll.lazy_slivers.insert(element);
            }

            fn did_update_widget(&mut self, _old: &$name, _new: &$name) {
                self.rebuild_all = true;
            }

            fn did_change_dependencies(&mut self, _cx: &mut BuildCx<'_>) {
                self.rebuild_all = true;
            }

            fn build(&mut self, widget: &$name, cx: &mut BuildCx<'_>) -> Widget {
                let (children, child_count) = self.update(&widget.delegate, cx);
                let $s = widget;
                LazySliverRender {
                    config: $config,
                    child_count,
                    children,
                }
                .into_widget()
            }
        }
    };
}

lazy_sliver! {
    /// A lazy list of box children of any extent. Flutter's `SliverList`.
    SliverList {} => |_s| ListConfig
}

lazy_sliver! {
    /// A lazy list of box children all `item_extent` long. Flutter's
    /// `SliverFixedExtentList`.
    SliverFixedExtentList {
        /// The main axis extent of every child.
        item_extent: f64
    } => |s| FixedConfig(s.item_extent)
}

lazy_sliver! {
    /// A lazy list of children that each fill `viewport_fraction` of the
    /// viewport. Flutter's `SliverFillViewport`, the sliver of a
    /// [`PageView`](crate::PageView).
    SliverFillViewport {
        /// The share of the viewport each child fills.
        viewport_fraction: f64
    } => |s| FillViewportConfig(s.viewport_fraction)
}

lazy_sliver! {
    /// A lazy two-dimensional grid. Flutter's `SliverGrid`.
    SliverGrid {
        /// How the tiles are sized.
        grid_delegate: SliverGridDelegate
    } => |s| GridConfig(s.grid_delegate)
}

impl SliverList {
    /// A list from `delegate`.
    pub fn new(delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            delegate: delegate.into(),
        }
    }
}

impl SliverFixedExtentList {
    /// A list from `delegate` with every child `item_extent` long.
    pub fn new(item_extent: f64, delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            delegate: delegate.into(),
            item_extent,
        }
    }
}

impl SliverFillViewport {
    /// Pages from `delegate`, each `viewport_fraction` of the viewport.
    pub fn new(viewport_fraction: f64, delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            delegate: delegate.into(),
            viewport_fraction,
        }
    }
}

impl SliverGrid {
    /// A grid from `delegate` laid out by `grid_delegate`.
    pub fn new(grid_delegate: SliverGridDelegate, delegate: impl Into<SliverChildDelegate>) -> Self {
        Self {
            delegate: delegate.into(),
            grid_delegate,
        }
    }
}

// ---------------------------------------------------------------------------
// Single-child slivers.

/// A sliver holding one box. Flutter's `SliverToBoxAdapter`.
#[derive(Clone, Debug)]
pub struct SliverToBoxAdapter {
    /// The box.
    pub child: Option<Widget>,
}

impl SliverToBoxAdapter {
    /// A sliver around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: Some(child.into_widget()),
        }
    }
}

impl RenderObjectWidget for SliverToBoxAdapter {
    type Render = RenderSliverToBoxAdapter;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverToBoxAdapter {
        RenderSliverToBoxAdapter::new()
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        _render: &mut RenderMut<'_, RenderSliverToBoxAdapter>,
    ) {
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Insets a sliver. Flutter's `SliverPadding`.
#[derive(Clone, Debug)]
pub struct SliverPadding {
    /// The padding.
    pub padding: EdgeInsets,
    /// The sliver.
    pub sliver: Option<Widget>,
}

impl SliverPadding {
    /// `sliver` inset by `padding`.
    pub fn new<M>(padding: EdgeInsets, sliver: impl IntoWidget<M>) -> Self {
        Self {
            padding,
            sliver: Some(sliver.into_widget()),
        }
    }
}

impl RenderObjectWidget for SliverPadding {
    type Render = RenderSliverPadding;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverPadding {
        RenderSliverPadding::new(self.padding)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderSliverPadding>) {
        render.layout_if(|r| r.padding != self.padding, |r| r.padding = self.padding);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.sliver.as_ref())
    }
}

/// A sliver holding one box that fills the rest of the viewport. Flutter's
/// `SliverFillRemaining`.
#[derive(Clone, Debug)]
pub struct SliverFillRemaining {
    /// Whether the child may scroll (be longer than the rest). Default true.
    pub has_scroll_body: bool,
    /// The box.
    pub child: Option<Widget>,
}

impl SliverFillRemaining {
    /// A filling sliver around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            has_scroll_body: true,
            child: Some(child.into_widget()),
        }
    }

    /// Sets `has_scroll_body`.
    pub fn has_scroll_body(mut self, value: bool) -> Self {
        self.has_scroll_body = value;
        self
    }
}

impl RenderObjectWidget for SliverFillRemaining {
    type Render = RenderSliverFillRemaining;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverFillRemaining {
        RenderSliverFillRemaining::new(self.has_scroll_body)
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderSliverFillRemaining>,
    ) {
        render.layout_if(
            |r| r.has_scroll_body != self.has_scroll_body,
            |r| r.has_scroll_body = self.has_scroll_body,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
