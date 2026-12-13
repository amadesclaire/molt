//! Intrinsic sizes and dry layout, ported from Flutter's `RenderBox`:
//! [`IntrinsicCtx`], [`RenderTree::min_intrinsic_width`] and friends, and
//! [`RenderTree::dry_layout`].
//!
//! # Borrowing
//!
//! An intrinsic pass reads every object with `&self` over a shared borrow of
//! the tree, so nothing is taken out of the arena. Objects such as text need
//! a service mutably to measure (the font collection), so each pass starts
//! from `&mut RenderTree`, moves the service map out of the tree into the
//! pass, and puts it back when the pass ends. The pass is owned by a guard
//! whose `Drop` restores the services, so they come back however the pass
//! ends, unwinding included.
//!
//! # Caching
//!
//! As in Flutter's `_cachedIntrinsicDimensions`, every answer is cached in
//! its node, keyed by the kind of query and its argument. During a pass the
//! tree is shared, so new answers are collected in the pass and written to
//! the nodes when it ends. A node's cache is cleared when it is marked as
//! needing layout. A cached value only depends on the nodes queried to
//! compute it, and each of those got a cache entry too, so clearing a cache
//! walks past relayout boundaries that had one (see
//! [`RenderTree::mark_needs_layout`]).

use std::any::Any;
use std::collections::HashMap;

use molt_core::{BoxConstraints, Size};

use crate::object::RenderObject;
use crate::services::Services;
use crate::tree::{RenderId, RenderTree};

/// One question asked of a node, with its argument.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum IntrinsicQuery {
    MinWidth(f64),
    MaxWidth(f64),
    MinHeight(f64),
    MaxHeight(f64),
    DryLayout(BoxConstraints),
}

/// The answer to an [`IntrinsicQuery`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum IntrinsicAnswer {
    Extent(f64),
    Size(Size),
}

impl IntrinsicAnswer {
    fn extent(self) -> f64 {
        match self {
            Self::Extent(v) => v,
            Self::Size(_) => 0.0,
        }
    }

    fn size(self) -> Size {
        match self {
            Self::Size(s) => s,
            Self::Extent(_) => Size::ZERO,
        }
    }
}

/// The answers cached in one node.
pub(crate) type IntrinsicCache = Vec<(IntrinsicQuery, IntrinsicAnswer)>;

fn lookup(cache: &[(IntrinsicQuery, IntrinsicAnswer)], query: IntrinsicQuery) -> Option<IntrinsicAnswer> {
    cache.iter().find(|(q, _)| *q == query).map(|(_, a)| *a)
}

/// State owned by one intrinsic pass.
#[derive(Debug, Default)]
struct IntrinsicPass {
    /// The tree's services, moved out for the duration of the pass.
    services: Services,
    /// Answers computed in this pass, written to the nodes when it ends.
    computed: HashMap<RenderId, IntrinsicCache>,
}

/// Owns a pass and gives the services and new cache entries back to the
/// tree when dropped.
struct PassGuard<'t> {
    tree: &'t mut RenderTree,
    pass: IntrinsicPass,
}

impl Drop for PassGuard<'_> {
    fn drop(&mut self) {
        self.tree.services = std::mem::take(&mut self.pass.services);
        for (id, entries) in self.pass.computed.drain() {
            if let Some(node) = self.tree.tree.get_mut(id) {
                node.intrinsic_cache.extend(entries);
            }
        }
    }
}

/// Runs a whole pass for one query on `id`.
pub(crate) fn run_query(tree: &mut RenderTree, id: RenderId, query: IntrinsicQuery) -> IntrinsicAnswer {
    let services = std::mem::take(&mut tree.services);
    let mut guard = PassGuard {
        tree,
        pass: IntrinsicPass {
            services,
            computed: HashMap::new(),
        },
    };
    let tree: &RenderTree = guard.tree;
    answer(tree, &mut guard.pass, id, query)
}

/// The answer for `id`: cached in the node, computed earlier in this pass,
/// or computed now. Zero for a stale id or a node whose object is out.
fn answer(tree: &RenderTree, pass: &mut IntrinsicPass, id: RenderId, query: IntrinsicQuery) -> IntrinsicAnswer {
    let query = match query {
        IntrinsicQuery::DryLayout(c) if !c.is_normalized() => IntrinsicQuery::DryLayout(c.normalize()),
        q => q,
    };
    let zero = match query {
        IntrinsicQuery::DryLayout(_) => IntrinsicAnswer::Size(Size::ZERO),
        _ => IntrinsicAnswer::Extent(0.0),
    };
    let Some(node) = tree.tree.get(id) else {
        return zero;
    };
    if let Some(hit) = lookup(&node.intrinsic_cache, query) {
        return hit;
    }
    if let Some(hit) = pass.computed.get(&id).and_then(|c| lookup(c, query)) {
        return hit;
    }
    let Some(object) = node.object.as_deref() else {
        return zero;
    };
    let result = compute(object, &mut IntrinsicCtx { tree, pass, id }, query);
    pass.computed.entry(id).or_default().push((query, result));
    result
}

fn compute(object: &dyn RenderObject, ctx: &mut IntrinsicCtx<'_>, query: IntrinsicQuery) -> IntrinsicAnswer {
    match query {
        IntrinsicQuery::MinWidth(h) => IntrinsicAnswer::Extent(object.compute_min_intrinsic_width(ctx, h)),
        IntrinsicQuery::MaxWidth(h) => IntrinsicAnswer::Extent(object.compute_max_intrinsic_width(ctx, h)),
        IntrinsicQuery::MinHeight(w) => IntrinsicAnswer::Extent(object.compute_min_intrinsic_height(ctx, w)),
        IntrinsicQuery::MaxHeight(w) => IntrinsicAnswer::Extent(object.compute_max_intrinsic_height(ctx, w)),
        IntrinsicQuery::DryLayout(c) => IntrinsicAnswer::Size(object.compute_dry_layout(ctx, c)),
    }
}

/// What a render object sees of the tree while it computes an intrinsic
/// size or a dry layout.
///
/// It holds the tree shared, the services of the tree (moved into the pass,
/// so [`service_mut`](Self::service_mut) works), and the id of the node
/// being asked. Child methods return zero or `None` for ids that are not
/// direct children of this node.
#[derive(Debug)]
pub struct IntrinsicCtx<'a> {
    tree: &'a RenderTree,
    pass: &'a mut IntrinsicPass,
    id: RenderId,
}

impl<'a> IntrinsicCtx<'a> {
    /// The id of the node being asked.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The first child, for render objects that have at most one.
    pub fn child(&self) -> Option<RenderId> {
        self.first_child()
    }

    /// The first child.
    pub fn first_child(&self) -> Option<RenderId> {
        self.tree.first_child(self.id)
    }

    /// The last child.
    pub fn last_child(&self) -> Option<RenderId> {
        self.tree.last_child(self.id)
    }

    /// The child after `child`. `None` if `child` is the last child or not a
    /// child of this node.
    pub fn next_sibling(&self, child: RenderId) -> Option<RenderId> {
        self.is_child(child)
            .then(|| self.tree.next_sibling(child))
            .flatten()
    }

    /// The child before `child`. `None` if `child` is the first child or not
    /// a child of this node.
    pub fn prev_sibling(&self, child: RenderId) -> Option<RenderId> {
        self.is_child(child)
            .then(|| self.tree.prev_sibling(child))
            .flatten()
    }

    /// How many children this node has.
    pub fn child_count(&self) -> usize {
        self.tree.child_count(self.id)
    }

    /// The children in order. The iterator borrows the tree, not the
    /// context, so children can be asked while iterating.
    pub fn children(&self) -> impl DoubleEndedIterator<Item = RenderId> + ExactSizeIterator + use<'a> {
        self.tree.children(self.id)
    }

    /// The parent data of `child`, if it is a `T` and `child` is a child.
    pub fn child_parent_data<T: Any>(&self, child: RenderId) -> Option<&'a T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree.parent_data(child)
    }

    /// The service of type `T`, if any. See [`RenderTree::insert_service`].
    pub fn service<T: Any>(&self) -> Option<&T> {
        self.pass.services.get()
    }

    /// The service of type `T`, mutably, if any.
    pub fn service_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.pass.services.get_mut()
    }

    /// The smallest width `child` can take at `height` without failing to
    /// paint its content. Zero if `child` is not a child.
    pub fn child_min_intrinsic_width(&mut self, child: RenderId, height: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MinWidth(height)).extent()
    }

    /// The width beyond which more width does not shrink `child`'s height at
    /// `height`. Zero if `child` is not a child.
    pub fn child_max_intrinsic_width(&mut self, child: RenderId, height: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MaxWidth(height)).extent()
    }

    /// The smallest height `child` can take at `width`. Zero if `child` is
    /// not a child.
    pub fn child_min_intrinsic_height(&mut self, child: RenderId, width: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MinHeight(width)).extent()
    }

    /// The height beyond which more height does not help `child` at
    /// `width`. Zero if `child` is not a child.
    pub fn child_max_intrinsic_height(&mut self, child: RenderId, width: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MaxHeight(width)).extent()
    }

    /// The size `child` would take if laid out with `constraints`, without
    /// laying it out. Zero if `child` is not a child.
    pub fn child_dry_layout(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        self.child_answer(child, IntrinsicQuery::DryLayout(constraints)).size()
    }

    fn child_answer(&mut self, child: RenderId, query: IntrinsicQuery) -> IntrinsicAnswer {
        if self.is_child(child) {
            answer(self.tree, self.pass, child, query)
        } else {
            match query {
                IntrinsicQuery::DryLayout(_) => IntrinsicAnswer::Size(Size::ZERO),
                _ => IntrinsicAnswer::Extent(0.0),
            }
        }
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }
}

impl RenderTree {
    /// The smallest width `id` can take at `height` without failing to
    /// paint its content, like Flutter's `getMinIntrinsicWidth`. `height`
    /// may be infinite. Zero for a stale id.
    ///
    /// Answers are cached in each node until it is marked as needing layout.
    /// Needs `&mut self` to write the cache and to lend the services to the
    /// objects; no node's layout state changes.
    pub fn min_intrinsic_width(&mut self, id: RenderId, height: f64) -> f64 {
        run_query(self, id, IntrinsicQuery::MinWidth(height)).extent()
    }

    /// The width beyond which more width does not reduce `id`'s height at
    /// `height`, like Flutter's `getMaxIntrinsicWidth`. Zero for a stale id.
    pub fn max_intrinsic_width(&mut self, id: RenderId, height: f64) -> f64 {
        run_query(self, id, IntrinsicQuery::MaxWidth(height)).extent()
    }

    /// The smallest height `id` can take at `width`, like Flutter's
    /// `getMinIntrinsicHeight`. Zero for a stale id.
    pub fn min_intrinsic_height(&mut self, id: RenderId, width: f64) -> f64 {
        run_query(self, id, IntrinsicQuery::MinHeight(width)).extent()
    }

    /// The height beyond which more height does not help `id` at `width`,
    /// like Flutter's `getMaxIntrinsicHeight`. Zero for a stale id.
    pub fn max_intrinsic_height(&mut self, id: RenderId, width: f64) -> f64 {
        run_query(self, id, IntrinsicQuery::MaxHeight(width)).extent()
    }

    /// The size `id` would take if laid out with `constraints`, computed
    /// without laying anything out, like Flutter's `getDryLayout`. Leaves
    /// every node's size, offset, constraints and dirty flags as they were.
    /// Non-normalized constraints are normalized first. Zero for a stale id.
    pub fn dry_layout(&mut self, id: RenderId, constraints: BoxConstraints) -> Size {
        run_query(self, id, IntrinsicQuery::DryLayout(constraints)).size()
    }
}
