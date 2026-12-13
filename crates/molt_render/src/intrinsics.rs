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
fn answer(
    tree: &RenderTree,
    pass: &mut IntrinsicPass,
    id: RenderId,
    query: IntrinsicQuery,
) -> IntrinsicAnswer {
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
        self.child_answer(child, IntrinsicQuery::MinWidth(height))
            .extent()
    }

    /// The width beyond which more width does not shrink `child`'s height at
    /// `height`. Zero if `child` is not a child.
    pub fn child_max_intrinsic_width(&mut self, child: RenderId, height: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MaxWidth(height))
            .extent()
    }

    /// The smallest height `child` can take at `width`. Zero if `child` is
    /// not a child.
    pub fn child_min_intrinsic_height(&mut self, child: RenderId, width: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MinHeight(width))
            .extent()
    }

    /// The height beyond which more height does not help `child` at
    /// `width`. Zero if `child` is not a child.
    pub fn child_max_intrinsic_height(&mut self, child: RenderId, width: f64) -> f64 {
        self.child_answer(child, IntrinsicQuery::MaxHeight(width))
            .extent()
    }

    /// The size `child` would take if laid out with `constraints`, without
    /// laying it out. Zero if `child` is not a child.
    pub fn child_dry_layout(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        self.child_answer(child, IntrinsicQuery::DryLayout(constraints))
            .size()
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

#[cfg(test)]
mod tests {
    use molt_core::{Color, EdgeInsets};

    use super::*;
    use crate::test_support::{TextLike, counter, layout_snapshot};
    use crate::{
        LayoutCtx, LayoutError, RenderColoredBox, RenderConstrainedBox, RenderIntrinsicHeight,
        RenderIntrinsicWidth, RenderPadding, RenderRepaintBoundary,
    };

    /// Ten words of width 10, lines 5 tall.
    fn text() -> TextLike {
        TextLike::new(10.0, 10.0, 5.0)
    }

    fn all_four(t: &mut RenderTree, id: RenderId, arg: f64) -> [f64; 4] {
        [
            t.min_intrinsic_width(id, arg),
            t.max_intrinsic_width(id, arg),
            t.min_intrinsic_height(id, arg),
            t.max_intrinsic_height(id, arg),
        ]
    }

    #[test]
    fn defaults_are_zero_and_smallest() {
        #[derive(Debug)]
        struct Plain;
        impl RenderObject for Plain {
            fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, c: BoxConstraints) -> Size {
                c.smallest()
            }
        }
        let mut t = RenderTree::new();
        let p = t.insert(Plain);
        assert_eq!(all_four(&mut t, p, 50.0), [0.0; 4]);
        assert_eq!(
            t.dry_layout(p, BoxConstraints::new(3.0, 10.0, 4.0, 10.0)),
            Size::new(3.0, 4.0)
        );
        // Non-normalized constraints are normalized before the object sees them.
        assert_eq!(
            t.dry_layout(p, BoxConstraints::new(-5.0, 10.0, 8.0, 2.0)),
            Size::new(0.0, 8.0)
        );
    }

    #[test]
    fn proxies_defer_to_the_child() {
        let mut t = RenderTree::new();
        for proxy in [
            t.insert(RenderColoredBox::new(Color::RED)),
            t.insert(RenderRepaintBoundary::new()),
        ] {
            assert_eq!(all_four(&mut t, proxy, 25.0), [0.0; 4], "no child");
            let c = BoxConstraints::new(2.0, 50.0, 3.0, 50.0);
            assert_eq!(t.dry_layout(proxy, c), Size::new(2.0, 3.0));
            let child = t.insert(text());
            t.append_child(proxy, child).unwrap();
            // 25 wide fits 2 words a line: 5 lines of 5.
            assert_eq!(all_four(&mut t, proxy, 25.0), [10.0, 100.0, 25.0, 25.0]);
            assert_eq!(t.dry_layout(proxy, c), Size::new(50.0, 10.0));
        }
    }

    #[test]
    fn answers_are_cached_per_query() {
        let mut t = RenderTree::new();
        let computes = counter();
        let leaf = t.insert(text().counting(computes.clone()));
        let pad = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
        t.append_child(pad, leaf).unwrap();

        assert_eq!(t.min_intrinsic_height(pad, 32.0), 22.0);
        assert_eq!(computes.get(), 1);
        assert_eq!(t.min_intrinsic_height(pad, 32.0), 22.0);
        assert_eq!(
            t.min_intrinsic_height(leaf, 30.0),
            20.0,
            "the child's answer was cached too"
        );
        assert_eq!(computes.get(), 1);
        // Another argument or another kind is another entry.
        assert_eq!(t.min_intrinsic_height(pad, 52.0), 12.0);
        assert_eq!(t.max_intrinsic_height(pad, 32.0), 22.0);
        assert_eq!(computes.get(), 3);
        let c = BoxConstraints::loose(Size::new(42.0, 100.0));
        // 40 wide inside: 4 words a line, 3 lines of 5, plus 2.
        assert_eq!(t.dry_layout(pad, c), Size::new(42.0, 17.0));
        assert_eq!(t.dry_layout(pad, c), Size::new(42.0, 17.0));
        assert_eq!(computes.get(), 4);
        assert_eq!(t.tree.get(leaf).map(|n| n.intrinsic_cache.len()), Some(4));
    }

    #[test]
    fn update_clears_the_node_and_its_ancestors() {
        let mut t = RenderTree::new();
        let computes = counter();
        let leaf = t.insert(text().counting(computes.clone()));
        let pad = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
        let outer = t.insert(RenderColoredBox::new(Color::RED));
        t.append_child(outer, pad).unwrap();
        t.append_child(pad, leaf).unwrap();
        assert_eq!(t.max_intrinsic_width(outer, 0.0), 102.0);
        assert_eq!(computes.get(), 1);

        // Updating the padding clears it and the box above, not the leaf.
        t.update::<RenderPadding>(pad, |p| p.padding = EdgeInsets::all(2.0));
        assert!(t.tree.get(outer).is_some_and(|n| n.intrinsic_cache.is_empty()));
        assert_eq!(t.max_intrinsic_width(outer, 0.0), 104.0);
        assert_eq!(computes.get(), 1, "the leaf answer was still valid");

        t.update::<TextLike>(leaf, |l| l.words = 3.0);
        assert_eq!(t.max_intrinsic_width(outer, 0.0), 34.0);
        assert_eq!(computes.get(), 2);

        // A paint-only update keeps the caches.
        t.update_paint_only::<RenderColoredBox>(outer, |o| o.color = Color::BLUE);
        assert_eq!(t.max_intrinsic_width(outer, 0.0), 34.0);
        assert_eq!(computes.get(), 2);

        // So does a tree mutation below: removing the leaf clears the chain.
        t.remove_subtree(leaf).unwrap();
        assert_eq!(t.max_intrinsic_width(outer, 0.0), 4.0);
    }

    #[test]
    fn a_boundary_whose_intrinsics_were_read_marks_its_parent() {
        let mut t = RenderTree::new();
        let root = t.insert(RenderIntrinsicHeight::new());
        let leaf = t.insert(text());
        t.append_child(root, leaf).unwrap();
        // The width is tight, so the leaf gets tight constraints and is a
        // relayout boundary of its own.
        let c = BoxConstraints::new(30.0, 30.0, 0.0, 100.0);
        assert_eq!(t.layout(root, c), Ok(Size::new(30.0, 20.0)));
        assert!(t.is_relayout_boundary(leaf));

        t.update::<TextLike>(leaf, |l| l.words = 4.0);
        assert!(t.needs_layout(root), "the walk went past the boundary");
        t.flush_layout().unwrap();
        assert_eq!(t.size(root), Some(Size::new(30.0, 10.0)));
        assert_eq!(t.size(leaf), Some(Size::new(30.0, 10.0)));

        // Without cached intrinsics a boundary stops the walk as before.
        let plain = t.insert(crate::test_support::Wrapper::tight(
            Size::new(30.0, 30.0),
            counter(),
        ));
        let inner = t.insert(text());
        t.append_child(plain, inner).unwrap();
        t.layout(plain, BoxConstraints::UNBOUNDED).unwrap();
        t.update::<TextLike>(inner, |l| l.words = 2.0);
        assert!(!t.needs_layout(plain));
        assert_eq!(t.dirty, [inner]);
    }

    #[test]
    fn layout_ctx_rejects_foreign_ids() {
        #[derive(Debug)]
        struct Asker {
            foreign: RenderId,
        }
        impl RenderObject for Asker {
            fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, c: BoxConstraints) -> Size {
                let f = self.foreign;
                assert_eq!(ctx.child_min_intrinsic_width(f, 1.0), 0.0);
                assert_eq!(ctx.child_max_intrinsic_width(f, 1.0), 0.0);
                assert_eq!(ctx.child_min_intrinsic_height(f, 1.0), 0.0);
                assert_eq!(ctx.child_max_intrinsic_height(f, 1.0), 0.0);
                assert_eq!(ctx.child_dry_layout(f, c), Size::ZERO);
                assert_eq!(ctx.child_baseline(f, crate::TextBaseline::Alphabetic), None);
                c.smallest()
            }
        }
        let mut t = RenderTree::new();
        let foreign = t.insert(text());
        let asker = t.insert(Asker { foreign });
        assert_eq!(
            t.layout(asker, BoxConstraints::UNBOUNDED),
            Err(LayoutError::NotAChild {
                parent: asker,
                child: foreign
            })
        );
        assert!(t.tree.get(foreign).is_some_and(|n| n.intrinsic_cache.is_empty()));
    }

    #[test]
    fn intrinsic_ctx_navigation() {
        #[derive(Debug)]
        struct Summer;
        impl RenderObject for Summer {
            fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, c: BoxConstraints) -> Size {
                c.smallest()
            }
            // Sums the children's widths, each scaled by its parent data,
            // walking with every navigation method.
            fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
                assert_eq!(ctx.child(), ctx.first_child());
                let ids: Vec<RenderId> = ctx.children().collect();
                assert_eq!(ids.len(), ctx.child_count());
                assert_eq!(ctx.last_child(), ids.last().copied());
                let mut sum = 0.0;
                let mut next = ctx.first_child();
                while let Some(c) = next {
                    let scale = ctx.child_parent_data::<f64>(c).copied().unwrap_or(1.0);
                    sum += scale * ctx.child_max_intrinsic_width(c, height);
                    assert_eq!(
                        ctx.prev_sibling(c),
                        ids.iter()
                            .position(|&i| i == c)
                            .and_then(|i| i.checked_sub(1))
                            .map(|i| ids[i])
                    );
                    next = ctx.next_sibling(c);
                }
                assert_eq!(ctx.id(), ctx.tree.parent(ids[0]).unwrap_or(ctx.id()));
                sum
            }
        }
        let mut t = RenderTree::new();
        let s = t.insert(Summer);
        let a = t.insert(TextLike::new(1.0, 5.0, 1.0));
        let b = t.insert(TextLike::new(1.0, 7.0, 1.0));
        t.append_child(s, a).unwrap();
        t.append_child(s, b).unwrap();
        assert_eq!(t.max_intrinsic_width(s, 0.0), 12.0);
        // Parent data changes mark the parent, which clears its cache.
        t.set_parent_data(b, 2.0_f64);
        assert_eq!(t.max_intrinsic_width(s, 0.0), 19.0);
    }

    /// Checks that `dry_layout` matches `layout` for `root` under each of
    /// `constraints`, and leaves all layout state alone.
    fn check_dry_matches_layout(t: &mut RenderTree, root: RenderId, constraints: &[BoxConstraints]) {
        for &c in constraints {
            let before = layout_snapshot(t);
            let dry = t.dry_layout(root, c);
            assert_eq!(layout_snapshot(t), before, "dry layout changed layout state");
            // Invalid extra constraints are reported, then laid out normalized.
            if let Err(error) = t.layout(root, c) {
                assert!(
                    matches!(error, LayoutError::ConstraintsNotNormalized { .. }),
                    "{error}"
                );
            }
            assert_eq!(t.size(root), Some(dry), "dry and real layout disagree for {c:?}");
        }
    }

    #[test]
    fn dry_layout_matches_layout_for_built_in_objects() {
        let constraints = [
            BoxConstraints::UNBOUNDED,
            BoxConstraints::loose(Size::new(45.0, 100.0)),
            BoxConstraints::tight(Size::new(70.0, 30.0)),
            BoxConstraints::new(20.0, 200.0, 0.0, 12.0),
            BoxConstraints::new(0.0, 15.0, 40.0, f64::INFINITY),
            BoxConstraints::loose(Size::ZERO),
        ];
        let objects: Vec<Box<dyn RenderObject>> = vec![
            Box::new(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0))),
            Box::new(RenderPadding::new(EdgeInsets::all(30.0))),
            Box::new(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
                50.0, 20.0,
            )))),
            Box::new(RenderConstrainedBox::new(BoxConstraints::new(
                30.0, 60.0, 0.0, 25.0,
            ))),
            Box::new(RenderConstrainedBox::new(BoxConstraints::expand(
                None,
                Some(40.0),
            ))),
            Box::new(RenderConstrainedBox::new(BoxConstraints::new(
                30.0, 10.0, 0.0, 10.0,
            ))),
            Box::new(RenderColoredBox::new(Color::RED)),
            Box::new(RenderRepaintBoundary::new()),
            Box::new(RenderIntrinsicWidth::new(None, None)),
            Box::new(RenderIntrinsicWidth::new(Some(16.0), Some(7.0))),
            Box::new(RenderIntrinsicHeight::new()),
        ];
        for object in objects {
            let name = format!("{object:?}");
            let mut t = RenderTree::new();
            let lone = t.insert_boxed(object);
            // An infinite extra minimum only lays out under bounded constraints.
            let mut usable = constraints.to_vec();
            if name.contains("inf") {
                usable.retain(|c| c.has_bounded_width() && c.has_bounded_height());
            }
            // Without a child, then with a text child, then nested under padding.
            check_dry_matches_layout(&mut t, lone, &usable);
            let child = t.insert(text());
            t.append_child(lone, child).unwrap();
            check_dry_matches_layout(&mut t, lone, &usable);
            let outer = t.insert(RenderPadding::new(EdgeInsets::symmetric(3.0, 1.0)));
            t.append_child(outer, lone).unwrap();
            check_dry_matches_layout(&mut t, outer, &usable);
        }
    }
}
