//! The paint protocol: [`RenderTree::paint`], [`RenderTree::flush_paint`],
//! [`PaintCtx`] and [`PaintError`].
//!
//! Painting takes `&self` on every object and a shared borrow of the tree,
//! so nothing is taken out of the arena. Each object draws into a
//! [`Canvas`] and paints its children through the context.
//!
//! # Retained painting
//!
//! A node whose object is a repaint boundary records its own display list
//! with its origin at (0, 0). Its parent embeds that list as
//! `save, translate(offset), draw_display_list, restore` (just the
//! `draw_display_list` when the offset is zero) instead of calling the
//! boundary's `paint`. [`RenderTree::flush_paint`] caches each boundary's
//! list, plus the list of the node it was called on, and reuses a cached list
//! while its node is clean. See [`RenderTree::mark_needs_paint`] for how
//! invalidation reaches every boundary that embeds a changed one.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use molt_core::{Offset, Size};
use molt_paint::{Canvas, DisplayList};

use crate::object::RenderObject;
use crate::sliver::{SliverConstraints, SliverGeometry};
use crate::tree::{RenderId, RenderTree};

/// A broken rule of the paint protocol. The first error of a pass is
/// returned and nothing from that pass is cached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintError {
    /// An id does not refer to a live node.
    MissingNode(RenderId),
    /// A node that would be painted needs layout or was never laid out.
    NeedsLayout(RenderId),
    /// A node called [`PaintCtx::paint_child`] on a node that is not one of
    /// its direct children. That call painted nothing.
    NotAChild {
        /// The node whose `paint` made the call.
        parent: RenderId,
        /// The node it tried to paint.
        child: RenderId,
    },
}

impl fmt::Display for PaintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingNode(id) => write!(f, "render node {id:?} does not exist"),
            Self::NeedsLayout(id) => {
                write!(f, "render node {id:?} must be laid out before it is painted")
            }
            Self::NotAChild { parent, child } => {
                write!(f, "render node {child:?} is not a child of {parent:?}")
            }
        }
    }
}

impl std::error::Error for PaintError {}

/// State shared by every node painted in one pass.
#[derive(Debug, Default)]
struct PaintSession {
    /// Whether clean cached boundary lists may be reused.
    retained: bool,
    /// Lists recorded in this pass, by node. A boundary painted twice in one
    /// pass is recorded once.
    recorded: HashMap<RenderId, Arc<DisplayList>>,
    /// Every node whose `paint` ran, in order, possibly with repeats.
    painted: Vec<RenderId>,
    /// First error of the pass.
    error: Option<PaintError>,
}

impl PaintSession {
    fn new(retained: bool) -> Self {
        Self {
            retained,
            ..Self::default()
        }
    }

    fn report(&mut self, error: PaintError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }
}

/// What a render object sees of the tree during its `paint`.
///
/// It holds the tree immutably, the canvas being recorded into, and the id
/// of the node being painted. Child getters return zero or `None` for ids
/// that are not direct children of this node.
#[derive(Debug)]
pub struct PaintCtx<'a> {
    tree: &'a RenderTree,
    canvas: &'a mut Canvas,
    session: &'a mut PaintSession,
    id: RenderId,
}

impl<'a> PaintCtx<'a> {
    /// The id of the node being painted.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The canvas to draw on. Coordinates are in the current canvas space,
    /// where this node's origin is the `offset` passed to `paint`.
    pub fn canvas(&mut self) -> &mut Canvas {
        self.canvas
    }

    /// The size of this node from its last layout.
    pub fn size(&self) -> Size {
        self.tree.tree.get(self.id).map_or(Size::ZERO, |n| n.size)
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
    /// context, so children can be painted while iterating.
    pub fn children(&self) -> impl DoubleEndedIterator<Item = RenderId> + ExactSizeIterator + use<'a> {
        self.tree.children(self.id)
    }

    /// The size of `child` from its last layout. Zero if it is not a child.
    pub fn child_size(&self, child: RenderId) -> Size {
        self.child_node(child).map_or(Size::ZERO, |n| n.size)
    }

    /// The position of `child` in this node's coordinates. Zero if it is not
    /// a child.
    pub fn child_offset(&self, child: RenderId) -> Offset {
        self.child_node(child).map_or(Offset::ZERO, |n| n.offset)
    }

    /// The constraints of this node's last sliver layout. `None` for a box.
    pub fn sliver_constraints(&self) -> Option<SliverConstraints> {
        self.tree.sliver_constraints(self.id)
    }

    /// The geometry of this node's last sliver layout. `None` for a box.
    pub fn sliver_geometry(&self) -> Option<SliverGeometry> {
        self.tree.sliver_geometry(self.id)
    }

    /// The geometry of the sliver `child` from its last layout. `None` if it
    /// is not a sliver or not a child.
    pub fn child_sliver_geometry(&self, child: RenderId) -> Option<SliverGeometry> {
        if self.is_child(child) {
            self.tree.sliver_geometry(child)
        } else {
            None
        }
    }

    /// The parent data of `child`, if it is a `T` and `child` is a child.
    pub fn child_parent_data<T: std::any::Any>(&self, child: RenderId) -> Option<&'a T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree.parent_data(child)
    }

    /// Paints `child` with its origin at `offset` in the current canvas
    /// space. Normally `offset + ctx.child_offset(child)`.
    ///
    /// A repaint boundary is not painted directly: its own display list is
    /// embedded, translated to `offset`. Records [`PaintError::NotAChild`]
    /// (or [`PaintError::MissingNode`]) and paints nothing if `child` is not
    /// a live direct child.
    pub fn paint_child(&mut self, child: RenderId, offset: Offset) {
        if !self.tree.contains(child) {
            self.session.report(PaintError::MissingNode(child));
        } else if !self.is_child(child) {
            self.session.report(PaintError::NotAChild {
                parent: self.id,
                child,
            });
        } else {
            paint_node(self.tree, self.canvas, self.session, child, offset);
        }
    }

    /// Paints every child at `offset + child_offset`, in child order, so the
    /// first child ends up at the back.
    pub fn paint_children(&mut self, offset: Offset) {
        for child in self.children() {
            let child_offset = self.child_offset(child);
            self.paint_child(child, offset + child_offset);
        }
    }

    /// The service of type `T` stored on the tree, if any. See
    /// [`RenderTree::insert_service`].
    pub fn service<T: std::any::Any>(&self) -> Option<&'a T> {
        self.tree.services.get()
    }

    /// The whole tree, read-only, for objects whose paint depends on other
    /// nodes, such as a [`RenderFollowerLayer`](crate::RenderFollowerLayer).
    pub fn tree(&self) -> &'a RenderTree {
        self.tree
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }

    fn child_node(&self, child: RenderId) -> Option<&'a crate::tree::RenderNode> {
        if self.is_child(child) {
            self.tree.tree.get(child)
        } else {
            None
        }
    }
}

/// The object of `id` if the node can be painted, otherwise the error.
fn paintable(tree: &RenderTree, id: RenderId) -> Result<&dyn RenderObject, PaintError> {
    let node = tree.tree.get(id).ok_or(PaintError::MissingNode(id))?;
    if node.needs_layout || !node.has_layout() {
        return Err(PaintError::NeedsLayout(id));
    }
    // The object is only out of its node during layout, which needs the
    // tree mutably, so this cannot fail while painting.
    node.object.as_deref().ok_or(PaintError::MissingNode(id))
}

/// Paints one child: inline, or by embedding its list if it is a boundary.
fn paint_node(
    tree: &RenderTree,
    canvas: &mut Canvas,
    session: &mut PaintSession,
    id: RenderId,
    offset: Offset,
) {
    let object = match paintable(tree, id) {
        Ok(object) => object,
        Err(error) => {
            session.report(error);
            return;
        }
    };
    if !object.is_repaint_boundary() {
        paint_inline(tree, canvas, session, id, object, offset);
        return;
    }
    let list = boundary_list(tree, session, id, object);
    if offset == Offset::ZERO {
        canvas.draw_display_list(list);
    } else {
        canvas.save();
        canvas.translate(offset.dx, offset.dy);
        canvas.draw_display_list(list);
        canvas.restore();
    }
}

/// Runs `object.paint` for `id` at `offset`, closing any saves it left open.
fn paint_inline(
    tree: &RenderTree,
    canvas: &mut Canvas,
    session: &mut PaintSession,
    id: RenderId,
    object: &dyn RenderObject,
    offset: Offset,
) {
    let saves = canvas.save_count();
    object.paint(
        &mut PaintCtx {
            tree,
            canvas: &mut *canvas,
            session: &mut *session,
            id,
        },
        offset,
    );
    canvas.restore_to_count(saves);
    session.painted.push(id);
}

/// The list of the repaint boundary `id`: its clean cache in a retained
/// pass, the one already recorded in this pass, or a fresh recording.
fn boundary_list(
    tree: &RenderTree,
    session: &mut PaintSession,
    id: RenderId,
    object: &dyn RenderObject,
) -> Arc<DisplayList> {
    if session.retained
        && let Some(node) = tree.tree.get(id)
        && !node.needs_paint
        && let Some(cached) = &node.paint_cache
    {
        return Arc::clone(cached);
    }
    if let Some(recorded) = session.recorded.get(&id) {
        return Arc::clone(recorded);
    }
    let mut canvas = Canvas::new();
    paint_inline(tree, &mut canvas, session, id, object, Offset::ZERO);
    let list = Arc::new(canvas.finish());
    session.recorded.insert(id, Arc::clone(&list));
    list
}

/// Records the subtree at `id` with its origin at (0, 0).
fn record(tree: &RenderTree, session: &mut PaintSession, id: RenderId) -> Result<DisplayList, PaintError> {
    let object = paintable(tree, id)?;
    let mut canvas = Canvas::new();
    paint_inline(tree, &mut canvas, session, id, object, Offset::ZERO);
    match session.error.take() {
        Some(error) => Err(error),
        None => Ok(canvas.finish()),
    }
}

impl RenderTree {
    /// Paints the subtree rooted at `id`, with `id`'s origin at (0, 0).
    ///
    /// This is a from-scratch recording: it calls `paint` on every node it
    /// reaches and neither reads nor writes any cached list or paint flag.
    /// Repaint boundaries still show up as nested lists, exactly as in
    /// [`flush_paint`](Self::flush_paint), so for an up to date tree both
    /// give equal lists.
    ///
    /// # Errors
    ///
    /// The first [`PaintError`] of the pass: a stale `id`, a node that needs
    /// layout, or a `paint_child` call on a node that is not a child.
    pub fn paint(&self, id: RenderId) -> Result<DisplayList, PaintError> {
        record(self, &mut PaintSession::new(false), id)
    }

    /// Returns the up to date display list of `root`, re-recording only what
    /// changed.
    ///
    /// If `root` is clean and has a cached list, that same `Arc` is returned
    /// and no `paint` runs. Otherwise `root` is recorded again, reusing the
    /// cached list of every clean repaint boundary below it, and recording
    /// the dirty ones. Every node painted is marked clean, and the new lists
    /// of `root` and of the recorded boundaries are cached.
    ///
    /// `root` may be any node, attached or not; its list always has its own
    /// origin at (0, 0).
    ///
    /// # Errors
    ///
    /// Same as [`paint`](Self::paint). On error nothing is cached or marked
    /// clean.
    ///
    /// First marks every [`RenderFollowerLayer`](crate::RenderFollowerLayer)
    /// whose link transform changed since it was last painted as needing
    /// paint, so a follower inside a clean repaint boundary still moves
    /// with its leader.
    pub fn flush_paint(&mut self, root: RenderId) -> Result<Arc<DisplayList>, PaintError> {
        self.sync_layer_link_followers();
        let node = self.tree.get(root).ok_or(PaintError::MissingNode(root))?;
        if !node.needs_paint
            && let Some(cached) = &node.paint_cache
        {
            return Ok(Arc::clone(cached));
        }
        let mut session = PaintSession::new(true);
        let list = Arc::new(record(self, &mut session, root)?);
        session.recorded.insert(root, Arc::clone(&list));
        for id in session.painted {
            if let Some(node) = self.tree.get_mut(id) {
                node.needs_paint = false;
                // A node painted inline gets no list, which also drops any
                // list it cached as an earlier `flush_paint` root.
                node.paint_cache = session.recorded.get(&id).cloned();
            }
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Column, Counter, PaintRogue, Probe, Stack, Wrapper, counter, fill, flatten};
    use crate::{LayoutCtx, RenderColoredBox, RenderConstrainedBox, RenderPadding, RenderRepaintBoundary};
    use molt_core::{Affine, BoxConstraints, Color, EdgeInsets, Rect};
    use molt_paint::DrawOp;

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));
    const YELLOW: Color = Color::from_rgba8(255, 255, 0, 255);

    fn probe(t: &mut RenderTree, w: f64, h: f64, color: Color, paints: &Counter) -> RenderId {
        t.insert(Probe::new(Size::new(w, h), color, paints.clone()))
    }

    fn translate(dx: f64, dy: f64) -> DrawOp {
        DrawOp::Transform(Affine::translate(Offset::new(dx, dy)))
    }

    fn cache(t: &RenderTree, id: RenderId) -> Option<Arc<DisplayList>> {
        t.tree.get(id).and_then(|n| n.paint_cache.clone())
    }

    /// The nested list at `index` of `list`.
    fn nested(list: &DisplayList, index: usize) -> Arc<DisplayList> {
        match &list.ops()[index] {
            DrawOp::DrawDisplayList(inner) => Arc::clone(inner),
            other => panic!("expected a nested list at {index}, got {other:?}"),
        }
    }

    // ---- from-scratch paint ----

    #[test]
    fn colored_box_inside_padding_inside_colored_box() {
        let mut t = RenderTree::new();
        let root = t.insert(RenderPadding::new(EdgeInsets::all(3.0)));
        let outer = t.insert(RenderColoredBox::new(Color::RED));
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(5.0, 10.0, 15.0, 20.0)));
        let inner = t.insert(RenderColoredBox::new(Color::BLUE));
        t.append_child(root, outer).unwrap();
        t.append_child(outer, pad).unwrap();
        t.append_child(pad, inner).unwrap();
        t.layout(root, BoxConstraints::tight(Size::new(106.0, 86.0)))
            .unwrap();
        assert_eq!(t.size(inner), Some(Size::new(80.0, 50.0)));

        let mut expected = Canvas::new();
        expected.draw_rect(
            Rect::from_ltwh(3.0, 3.0, 100.0, 80.0),
            &molt_paint::Paint::fill(Color::RED),
        );
        expected.draw_rect(
            Rect::from_ltwh(8.0, 13.0, 80.0, 50.0),
            &molt_paint::Paint::fill(Color::BLUE),
        );
        let expected = expected.finish();
        assert_eq!(t.paint(root), Ok(expected.clone()));
        // Painting a subtree puts its own origin at (0, 0).
        assert_eq!(
            t.paint(pad),
            Ok(DisplayList::from_ops(vec![fill(
                Rect::from_ltwh(5.0, 10.0, 80.0, 50.0),
                Color::BLUE
            )]))
        );
        // The retained path gives the same list.
        assert_eq!(*t.flush_paint(root).unwrap(), expected);
    }

    #[test]
    fn empty_colored_box_draws_nothing() {
        let mut t = RenderTree::new();
        let b = t.insert(RenderColoredBox::new(Color::RED));
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::ZERO));
        assert_eq!(t.paint(b), Ok(DisplayList::new()));
        let wide = t.insert(RenderColoredBox::new(Color::RED));
        t.layout(wide, BoxConstraints::new(30.0, 30.0, 0.0, 0.0)).unwrap();
        assert_eq!(t.paint(wide), Ok(DisplayList::new()), "zero height is empty");
    }

    #[test]
    fn siblings_paint_back_to_front() {
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 0.0, 0.0)));
        let col = t.insert(Column::new(counter()));
        let a = probe(&mut t, 10.0, 10.0, Color::RED, &pc);
        let b = probe(&mut t, 20.0, 5.0, Color::GREEN, &pc);
        let c = probe(&mut t, 5.0, 5.0, Color::BLUE, &pc);
        t.append_child(root, col).unwrap();
        for k in [a, b, c] {
            t.append_child(col, k).unwrap();
        }
        t.layout(root, LOOSE_100).unwrap();
        assert_eq!(
            t.paint(root).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(1.0, 2.0, 10.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(1.0, 12.0, 20.0, 5.0), Color::GREEN),
                fill(Rect::from_ltwh(1.0, 17.0, 5.0, 5.0), Color::BLUE),
            ]
        );
        assert_eq!(pc.get(), 3);

        // Overlapping children: the last one is drawn last, on top.
        let stack = t.insert(Stack);
        let big = probe(&mut t, 20.0, 20.0, Color::RED, &pc);
        let small = probe(&mut t, 10.0, 10.0, Color::BLUE, &pc);
        t.append_child(stack, big).unwrap();
        t.append_child(stack, small).unwrap();
        t.layout(stack, LOOSE_100).unwrap();
        assert_eq!(
            t.paint(stack).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0), Color::RED),
                fill(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0), Color::BLUE),
            ]
        );
        // Reordering repaints in the new order.
        t.move_child_after(big, Some(small)).unwrap();
        t.flush_layout().unwrap();
        assert_eq!(
            t.paint(stack).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0), Color::BLUE),
                fill(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0), Color::RED),
            ]
        );
    }

    #[test]
    fn default_paint_of_padding_and_constrained_box() {
        let mut t = RenderTree::new();
        let pc = counter();
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            40.0, 30.0,
        ))));
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)));
        let leaf = probe(&mut t, 5.0, 5.0, Color::RED, &pc);
        t.append_child(cb, pad).unwrap();
        t.append_child(pad, leaf).unwrap();
        t.layout(cb, BoxConstraints::UNBOUNDED).unwrap();
        // Neither draws anything itself; the leaf lands at the padding inset.
        assert_eq!(
            t.paint(cb).unwrap().ops(),
            &[fill(Rect::from_ltwh(1.0, 2.0, 36.0, 24.0), Color::RED)]
        );

        let outer = t.insert(RenderPadding::new(EdgeInsets::all(7.0)));
        let cb2 = t.insert(RenderConstrainedBox::new(BoxConstraints::loose(Size::new(
            10.0, 10.0,
        ))));
        let leaf2 = probe(&mut t, 20.0, 20.0, Color::GREEN, &pc);
        t.append_child(outer, cb2).unwrap();
        t.append_child(cb2, leaf2).unwrap();
        t.layout(outer, LOOSE_100).unwrap();
        assert_eq!(
            t.paint(outer).unwrap().ops(),
            &[fill(Rect::from_ltwh(7.0, 7.0, 10.0, 10.0), Color::GREEN)]
        );
        // Childless padding and constrained box paint nothing.
        let lone = t.insert(RenderPadding::new(EdgeInsets::all(7.0)));
        t.layout(lone, LOOSE_100).unwrap();
        assert_eq!(t.paint(lone), Ok(DisplayList::new()));
    }

    #[test]
    fn paint_ctx_getters() {
        #[derive(Debug)]
        struct Inspector {
            foreign: RenderId,
        }
        impl RenderObject for Inspector {
            fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
                let mut y = 0.0;
                for child in ctx.children() {
                    let size = ctx.layout_child(child, constraints.loosen());
                    ctx.position_child(child, Offset::new(3.0, y));
                    y += size.height;
                }
                Size::new(50.0, 40.0)
            }
            fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
                let kids: Vec<RenderId> = ctx.children().collect();
                let [a, b] = kids[..] else {
                    panic!("expected two children");
                };
                assert_eq!(ctx.size(), Size::new(50.0, 40.0));
                assert_eq!(ctx.child_count(), 2);
                assert_eq!(ctx.child(), Some(a));
                assert_eq!(ctx.first_child(), Some(a));
                assert_eq!(ctx.last_child(), Some(b));
                assert_eq!(ctx.next_sibling(a), Some(b));
                assert_eq!(ctx.prev_sibling(b), Some(a));
                assert_eq!(ctx.next_sibling(b), None);
                assert_eq!(ctx.child_size(b), Size::new(4.0, 6.0));
                assert_eq!(ctx.child_offset(b), Offset::new(3.0, 2.0));
                assert_eq!(ctx.child_parent_data::<Color>(a), Some(&Color::GREEN));
                assert_eq!(ctx.child_parent_data::<f64>(a), None);
                assert_eq!(ctx.child_parent_data::<Color>(b), None);
                // Foreign ids read as nothing.
                let f = self.foreign;
                assert_eq!(ctx.child_size(f), Size::ZERO);
                assert_eq!(ctx.child_offset(f), Offset::ZERO);
                assert_eq!(ctx.next_sibling(f), None);
                assert_eq!(ctx.prev_sibling(f), None);
                assert_eq!(ctx.child_parent_data::<Color>(f), None);
                assert_eq!(ctx.children().rev().collect::<Vec<_>>(), [b, a]);
                // Tint each child with its parent data before painting it.
                for child in ctx.children() {
                    let o = offset + ctx.child_offset(child);
                    if let Some(color) = ctx.child_parent_data::<Color>(child).copied() {
                        let size = ctx.child_size(child);
                        ctx.canvas()
                            .draw_rect(Rect::from_origin_size(o, size), &molt_paint::Paint::fill(color));
                    }
                    ctx.paint_child(child, o);
                }
                let id = ctx.id();
                assert_eq!(ctx.child_offset(id), Offset::ZERO);
            }
        }
        let mut t = RenderTree::new();
        let pc = counter();
        let other = probe(&mut t, 1.0, 1.0, Color::RED, &pc);
        let foreign = probe(&mut t, 1.0, 1.0, Color::RED, &pc);
        t.append_child(other, foreign).unwrap();
        t.set_parent_data(foreign, Color::GREEN);
        let root = t.insert(Inspector { foreign });
        let a = probe(&mut t, 2.0, 2.0, Color::RED, &pc);
        let b = probe(&mut t, 4.0, 6.0, Color::BLUE, &pc);
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        t.set_parent_data(a, Color::GREEN);
        t.layout(root, LOOSE_100).unwrap();
        assert_eq!(
            t.paint(root).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(3.0, 0.0, 2.0, 2.0), Color::GREEN),
                fill(Rect::from_ltwh(3.0, 0.0, 2.0, 2.0), Color::RED),
                fill(Rect::from_ltwh(3.0, 2.0, 4.0, 6.0), Color::BLUE),
            ]
        );
    }

    #[test]
    fn open_saves_are_closed_after_each_paint() {
        #[derive(Debug)]
        struct Leaky;
        impl RenderObject for Leaky {
            fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
                constraints.constrain(Size::new(10.0, 10.0))
            }
            fn paint(&self, ctx: &mut PaintCtx<'_>, _offset: Offset) {
                ctx.canvas().save();
                ctx.canvas().translate(100.0, 100.0);
            }
        }
        let mut t = RenderTree::new();
        let col = t.insert(Column::new(counter()));
        let leaky = t.insert(Leaky);
        let after = probe(&mut t, 5.0, 5.0, Color::RED, &counter());
        t.append_child(col, leaky).unwrap();
        t.append_child(col, after).unwrap();
        t.layout(col, LOOSE_100).unwrap();
        assert_eq!(
            t.paint(col).unwrap().ops(),
            &[
                DrawOp::Save,
                translate(100.0, 100.0),
                DrawOp::Restore,
                fill(Rect::from_ltwh(0.0, 10.0, 5.0, 5.0), Color::RED),
            ]
        );
    }

    // ---- errors ----

    #[test]
    fn painting_needs_layout() {
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(Column::new(counter()));
        let leaf = probe(&mut t, 10.0, 10.0, Color::RED, &pc);
        t.append_child(root, leaf).unwrap();
        assert_eq!(t.paint(root), Err(PaintError::NeedsLayout(root)));
        assert_eq!(t.flush_paint(root), Err(PaintError::NeedsLayout(root)));
        assert!(t.needs_paint(root));
        t.layout(root, LOOSE_100).unwrap();
        assert!(t.flush_paint(root).is_ok());

        // An update without a flush: the leaf is not a relayout boundary, so
        // the root needs layout too and is reported first.
        assert!(t.update::<Probe>(leaf, |p| p.preferred = Size::new(20.0, 20.0)));
        assert_eq!(t.paint(root), Err(PaintError::NeedsLayout(root)));
        assert_eq!(t.flush_paint(root), Err(PaintError::NeedsLayout(root)));
        t.flush_layout().unwrap();
        assert_eq!(
            t.paint(root).unwrap().ops(),
            &[fill(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0), Color::RED)]
        );

        // Behind a tight relayout boundary only the leaf is dirty.
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            30.0, 30.0,
        ))));
        let inner = probe(&mut t, 1.0, 1.0, Color::BLUE, &pc);
        t.append_child(cb, inner).unwrap();
        t.layout(cb, LOOSE_100).unwrap();
        let before = t.flush_paint(cb).unwrap();
        assert!(t.update::<Probe>(inner, |p| p.preferred = Size::new(2.0, 2.0)));
        assert!(!t.needs_layout(cb));
        assert_eq!(t.paint(cb), Err(PaintError::NeedsLayout(inner)));
        assert_eq!(t.flush_paint(cb), Err(PaintError::NeedsLayout(inner)));
        // The failed flush cached nothing and cleaned nothing.
        assert!(t.needs_paint(cb) && t.needs_paint(inner));
        assert!(Arc::ptr_eq(&cache(&t, cb).unwrap(), &before));
        t.flush_layout().unwrap();
        assert_eq!(*t.flush_paint(cb).unwrap(), *before);

        // Marking layout by hand also refuses a cached list.
        t.mark_needs_layout(inner);
        assert_eq!(t.flush_paint(cb), Err(PaintError::NeedsLayout(inner)));
    }

    #[test]
    fn painting_a_child_that_was_never_laid_out() {
        // PaintRogue never lays out its children but paints them.
        let mut t = RenderTree::new();
        let lone = t.insert(Stack);
        let rogue = t.insert(PaintRogue { target: lone });
        t.remove_subtree(lone).unwrap();
        let child = probe(&mut t, 1.0, 1.0, Color::RED, &counter());
        t.append_child(rogue, child).unwrap();
        t.layout(rogue, LOOSE_100).unwrap();
        // The stale target is reported first, then the unlaid child.
        assert_eq!(t.paint(rogue), Err(PaintError::MissingNode(lone)));
        t.update::<PaintRogue>(rogue, |r| r.target = child);
        t.flush_layout().unwrap();
        assert_eq!(t.paint(rogue), Err(PaintError::NeedsLayout(child)));
    }

    #[test]
    fn painting_a_non_child_is_refused() {
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(Column::new(counter()));
        let sibling = probe(&mut t, 5.0, 5.0, Color::RED, &pc);
        let rogue = t.insert(PaintRogue { target: sibling });
        t.append_child(root, rogue).unwrap();
        t.append_child(root, sibling).unwrap();
        t.layout(root, LOOSE_100).unwrap();
        let not_a_child = PaintError::NotAChild {
            parent: rogue,
            child: sibling,
        };
        assert_eq!(t.paint(root), Err(not_a_child));
        assert_eq!(t.flush_paint(root), Err(not_a_child));
        assert!(t.needs_paint(root) && t.needs_paint(sibling));
        assert!(cache(&t, root).is_none());

        // Itself and its parent are not children either.
        t.update_paint_only::<PaintRogue>(rogue, |r| r.target = rogue);
        assert_eq!(
            t.paint(root),
            Err(PaintError::NotAChild {
                parent: rogue,
                child: rogue
            })
        );
        t.update_paint_only::<PaintRogue>(rogue, |r| r.target = root);
        assert_eq!(
            t.paint(root),
            Err(PaintError::NotAChild {
                parent: rogue,
                child: root
            })
        );

        // Stale ids.
        let dead = probe(&mut t, 1.0, 1.0, Color::RED, &pc);
        t.remove_subtree(dead).unwrap();
        assert_eq!(t.paint(dead), Err(PaintError::MissingNode(dead)));
        assert_eq!(t.flush_paint(dead), Err(PaintError::MissingNode(dead)));
        t.update_paint_only::<PaintRogue>(rogue, |r| r.target = dead);
        assert_eq!(t.paint(root), Err(PaintError::MissingNode(dead)));
        assert!(!t.needs_paint(dead));
        t.mark_needs_paint(dead);
    }

    #[test]
    fn every_error_displays() {
        let id = RenderId::default();
        for e in [
            PaintError::MissingNode(id),
            PaintError::NeedsLayout(id),
            PaintError::NotAChild {
                parent: id,
                child: id,
            },
        ] {
            assert!(!e.to_string().is_empty());
            let _: &dyn std::error::Error = &e;
        }
    }

    // ---- paint invalidation ----

    #[test]
    fn layout_and_tree_changes_mark_paint() {
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(Column::new(counter()));
        let a = probe(&mut t, 10.0, 10.0, Color::RED, &pc);
        let b = probe(&mut t, 10.0, 10.0, Color::GREEN, &pc);
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        assert!(
            [root, a, b].iter().all(|&n| t.needs_paint(n)),
            "new nodes need paint"
        );
        t.layout(root, LOOSE_100).unwrap();
        t.flush_paint(root).unwrap();
        assert!([root, a, b].iter().all(|&n| !t.needs_paint(n)));

        // `a` grows: it and the root are marked; `b` only moves, which is the
        // root's business.
        t.update::<Probe>(a, |p| p.preferred = Size::new(10.0, 20.0));
        t.flush_layout().unwrap();
        assert!(t.needs_paint(a) && t.needs_paint(root));
        assert!(!t.needs_paint(b));
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 20.0)));
        t.flush_paint(root).unwrap();

        // Same constraints and size: layout is skipped and paint stays clean.
        t.layout(root, LOOSE_100).unwrap();
        assert!(!t.needs_paint(root));

        // New constraints re-run layout, which marks paint even if the size
        // does not change.
        t.layout(root, BoxConstraints::loose(Size::new(100.0, 200.0)))
            .unwrap();
        assert!(t.needs_paint(root));
        assert!(
            !t.needs_paint(a),
            "children with unchanged constraints are skipped"
        );
        t.flush_paint(root).unwrap();

        let fresh = probe(&mut t, 1.0, 1.0, Color::BLUE, &pc);
        let check = |t: &mut RenderTree, f: &dyn Fn(&mut RenderTree)| {
            t.flush_layout().unwrap();
            t.flush_paint(root).unwrap();
            assert!(!t.needs_paint(root));
            f(t);
            assert!(t.needs_paint(root));
        };
        check(&mut t, &|t| t.append_child(root, fresh).unwrap());
        check(&mut t, &|t| t.move_child_after(fresh, None).unwrap());
        check(&mut t, &|t| {
            t.detach(fresh).unwrap();
        });
        check(&mut t, &|t| t.insert_child_after(root, fresh, Some(a)).unwrap());
        check(&mut t, &|t| {
            t.set_parent_data(fresh, 1_u8);
        });
        check(&mut t, &|t| t.clear_parent_data(fresh));
        check(&mut t, &|t| {
            t.remove_subtree(fresh).unwrap();
        });
        check(&mut t, &|t| {
            t.update_paint_only::<Probe>(b, |p| p.color = Color::BLACK);
        });
        assert!(!t.needs_layout(root), "a paint-only update leaves layout alone");
        check(&mut t, &|t| t.mark_needs_paint(b));
        // A no-op reorder, a refused update and clearing absent data mark nothing.
        t.flush_paint(root).unwrap();
        t.move_child_after(a, None).unwrap();
        assert!(!t.update_paint_only::<Stack>(a, |_| {}));
        t.clear_parent_data(a);
        assert!(!t.needs_paint(root));
    }

    #[test]
    fn detaching_does_not_mark_the_detached_subtree() {
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(Column::new(counter()));
        let mid = t.insert(Column::new(counter()));
        let leaf = probe(&mut t, 3.0, 3.0, Color::RED, &pc);
        t.append_child(root, mid).unwrap();
        t.append_child(mid, leaf).unwrap();
        t.layout(root, LOOSE_100).unwrap();
        t.flush_paint(root).unwrap();
        t.detach(mid).unwrap();
        assert!(t.needs_paint(root));
        assert!(!t.needs_paint(mid) && !t.needs_paint(leaf));
        // `mid` was painted inline, so it has no list of its own yet.
        assert!(cache(&t, mid).is_none());
        let list = t.flush_paint(mid).unwrap();
        assert_eq!(
            list.ops(),
            &[fill(Rect::from_ltwh(0.0, 0.0, 3.0, 3.0), Color::RED)]
        );
        assert!(Arc::ptr_eq(&list, &t.flush_paint(mid).unwrap()));
    }

    // ---- retained paint ----

    /// root Column [A boundary > a, B boundary > b, c, holder Wrapper(offset 5,5)]
    struct Scene {
        t: RenderTree,
        root: RenderId,
        bound_a: RenderId,
        a: RenderId,
        bound_b: RenderId,
        b: RenderId,
        c: RenderId,
        holder: RenderId,
        paints: [Counter; 3],
    }

    impl Scene {
        fn new() -> Self {
            let mut t = RenderTree::new();
            let paints = [counter(), counter(), counter()];
            let root = t.insert(Column::new(counter()));
            let bound_a = t.insert(RenderRepaintBoundary::new());
            let a = probe(&mut t, 10.0, 10.0, Color::RED, &paints[0]);
            let bound_b = t.insert(RenderRepaintBoundary::new());
            let b = probe(&mut t, 10.0, 10.0, Color::GREEN, &paints[1]);
            let c = probe(&mut t, 10.0, 10.0, Color::BLUE, &paints[2]);
            let mut holder = Wrapper::pass_through(counter());
            holder.offset = Offset::new(5.0, 5.0);
            let holder = t.insert(holder);
            t.append_child(bound_a, a).unwrap();
            t.append_child(bound_b, b).unwrap();
            for k in [bound_a, bound_b, c, holder] {
                t.append_child(root, k).unwrap();
            }
            t.layout(root, LOOSE_100).unwrap();
            Self {
                t,
                root,
                bound_a,
                a,
                bound_b,
                b,
                c,
                holder,
                paints,
            }
        }

        fn paints(&self) -> [usize; 3] {
            self.paints.each_ref().map(|c| c.get())
        }

        /// Flushes and checks the retained list against a fresh recording.
        fn flush(&mut self) -> Arc<DisplayList> {
            let list = self.t.flush_paint(self.root).unwrap();
            // The scratch paint must not show up in the counts.
            let counts = self.paints();
            assert_eq!(*list, self.t.paint(self.root).unwrap());
            for (c, n) in self.paints.iter().zip(counts) {
                c.set(n);
            }
            list
        }
    }

    fn rect_list(l: f64, t: f64, w: f64, h: f64, color: Color) -> Arc<DisplayList> {
        Arc::new(DisplayList::from_ops(vec![fill(
            Rect::from_ltwh(l, t, w, h),
            color,
        )]))
    }

    #[test]
    fn first_flush_embeds_boundaries() {
        let mut s = Scene::new();
        let list = s.flush();
        let expected = DisplayList::from_ops(vec![
            DrawOp::DrawDisplayList(rect_list(0.0, 0.0, 10.0, 10.0, Color::RED)),
            DrawOp::Save,
            translate(0.0, 10.0),
            DrawOp::DrawDisplayList(rect_list(0.0, 0.0, 10.0, 10.0, Color::GREEN)),
            DrawOp::Restore,
            fill(Rect::from_ltwh(0.0, 20.0, 10.0, 10.0), Color::BLUE),
        ]);
        assert_eq!(*list, expected);
        assert_eq!(s.paints(), [1, 1, 1]);
        // The embedded lists are the boundaries' cached ones, by pointer.
        assert!(Arc::ptr_eq(&nested(&list, 0), &cache(&s.t, s.bound_a).unwrap()));
        assert!(Arc::ptr_eq(&nested(&list, 3), &cache(&s.t, s.bound_b).unwrap()));
        assert!(Arc::ptr_eq(&list, &cache(&s.t, s.root).unwrap()));
        // Nodes painted inline keep no list.
        assert!(cache(&s.t, s.a).is_none() && cache(&s.t, s.c).is_none());
        for n in [s.root, s.bound_a, s.a, s.bound_b, s.b, s.c, s.holder] {
            assert!(!s.t.needs_paint(n));
        }
    }

    #[test]
    fn second_flush_is_free_and_pointer_equal() {
        let mut s = Scene::new();
        let first = s.t.flush_paint(s.root).unwrap();
        let second = s.t.flush_paint(s.root).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(s.paints(), [1, 1, 1]);
        // A boundary flushed on its own returns its cached list too.
        let b_list = s.t.flush_paint(s.bound_b).unwrap();
        assert!(Arc::ptr_eq(&b_list, &nested(&first, 3)));
        assert_eq!(s.paints(), [1, 1, 1]);
    }

    #[test]
    fn paint_only_update_repaints_only_its_boundary() {
        let mut s = Scene::new();
        let first = s.flush();
        let old_b = nested(&first, 3);

        assert!(s.t.update_paint_only::<Probe>(s.a, |p| p.color = YELLOW));
        assert!(s.t.needs_paint(s.a) && s.t.needs_paint(s.bound_a) && s.t.needs_paint(s.root));
        assert!(!s.t.needs_paint(s.bound_b) && !s.t.needs_paint(s.b) && !s.t.needs_paint(s.c));
        assert!(!s.t.needs_layout(s.a), "paint-only updates leave layout alone");

        let second = s.flush();
        // `a` re-recorded; `b` was not painted again; the root's own region
        // (here `c`) is painted again because the root re-records.
        assert_eq!(s.paints(), [2, 1, 2]);
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(*nested(&second, 0), *rect_list(0.0, 0.0, 10.0, 10.0, YELLOW));
        assert!(Arc::ptr_eq(&nested(&second, 3), &old_b));

        // Marking inside B leaves A alone.
        s.t.mark_needs_paint(s.b);
        let third = s.flush();
        assert_eq!(s.paints(), [2, 2, 3]);
        assert!(Arc::ptr_eq(&nested(&third, 0), &nested(&second, 0)));
    }

    #[test]
    fn moving_a_boundary_rerecords_the_parent_only() {
        let mut s = Scene::new();
        let first = s.flush();
        let old_b = nested(&first, 3);
        // `a` grows, which pushes B down without changing B.
        s.t.update::<Probe>(s.a, |p| p.preferred = Size::new(10.0, 30.0));
        s.t.flush_layout().unwrap();
        assert_eq!(s.t.offset(s.bound_b), Some(Offset::new(0.0, 30.0)));
        assert!(!s.t.needs_paint(s.bound_b) && !s.t.needs_paint(s.b));
        let second = s.flush();
        assert_eq!(s.paints(), [2, 1, 2]);
        assert_eq!(second.ops()[2], translate(0.0, 30.0));
        assert!(Arc::ptr_eq(&nested(&second, 3), &old_b));
        assert_eq!(
            second.ops()[5],
            fill(Rect::from_ltwh(0.0, 40.0, 10.0, 10.0), Color::BLUE)
        );
    }

    #[test]
    fn reattached_boundary_is_reused_where_it_lands() {
        let mut s = Scene::new();
        let first = s.flush();
        let old_b = nested(&first, 3);

        // Into the holder: same constraints, so B is neither laid out nor
        // painted again, only embedded at its new place.
        s.t.reparent(s.bound_b, s.holder).unwrap();
        s.t.flush_layout().unwrap();
        assert!(!s.t.needs_paint(s.bound_b));
        let second = s.flush();
        assert_eq!(s.paints(), [1, 1, 2]);
        // A at 0, c at 10, holder at 20, B at holder + (5, 5).
        let expected = DisplayList::from_ops(vec![
            DrawOp::DrawDisplayList(Arc::clone(&nested(&first, 0))),
            fill(Rect::from_ltwh(0.0, 10.0, 10.0, 10.0), Color::BLUE),
            DrawOp::Save,
            translate(5.0, 25.0),
            DrawOp::DrawDisplayList(Arc::clone(&old_b)),
            DrawOp::Restore,
        ]);
        assert_eq!(*second, expected);
        assert!(Arc::ptr_eq(&nested(&second, 4), &old_b));
        assert_eq!(
            flatten(&second),
            [
                fill(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(0.0, 10.0, 10.0, 10.0), Color::BLUE),
                fill(Rect::from_ltwh(5.0, 25.0, 10.0, 10.0), Color::GREEN),
            ]
        );

        // Detached, it is gone from the root's list; back at the end, it is
        // reused again.
        s.t.detach(s.bound_b).unwrap();
        s.t.flush_layout().unwrap();
        let third = s.flush();
        assert_eq!(flatten(&third).len(), 2);
        s.t.append_child(s.root, s.bound_b).unwrap();
        s.t.flush_layout().unwrap();
        let fourth = s.flush();
        assert_eq!(s.paints(), [1, 1, 4]);
        assert!(Arc::ptr_eq(&nested(&fourth, 4), &old_b));
        // The holder is empty now, so B lands right below it.
        assert_eq!(fourth.ops()[3], translate(0.0, 20.0));

        // Changing what is inside it while detached is picked up once it
        // is back in a painted tree.
        s.t.detach(s.bound_b).unwrap();
        s.t.update_paint_only::<Probe>(s.b, |p| p.color = YELLOW);
        s.t.reparent(s.bound_b, s.holder).unwrap();
        s.t.flush_layout().unwrap();
        let fifth = s.flush();
        assert_eq!(s.paints(), [1, 2, 5]);
        assert_eq!(*nested(&fifth, 4), *rect_list(0.0, 0.0, 10.0, 10.0, YELLOW));
    }

    #[test]
    fn flipping_repaint_boundary_marks_the_parent_boundary() {
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(Column::new(counter()));
        let outer = t.insert(Probe::new(Size::ZERO, Color::RED, pc.clone()).boundary());
        let inner_col = t.insert(Column::new(counter()));
        let x = t.insert(Probe::new(Size::new(4.0, 4.0), Color::GREEN, pc.clone()).boundary());
        let y = probe(&mut t, 6.0, 2.0, Color::BLUE, &pc);
        t.append_child(root, outer).unwrap();
        t.append_child(outer, inner_col).unwrap();
        t.append_child(inner_col, x).unwrap();
        t.append_child(inner_col, y).unwrap();
        t.layout(root, LOOSE_100).unwrap();
        let first = t.flush_paint(root).unwrap();
        assert!(cache(&t, x).is_some());

        // `x` stops being a boundary through a paint-only update. Its cache is
        // dropped and every boundary above it re-records.
        t.update_paint_only::<Probe>(x, |p| p.boundary = false);
        assert!(cache(&t, x).is_none());
        assert!(t.needs_paint(outer) && t.needs_paint(root));
        pc.set(0);
        let second = t.flush_paint(root).unwrap();
        assert_eq!(pc.get(), 3, "outer, x and y");
        assert_eq!(*second, t.paint(root).unwrap());
        assert_eq!(flatten(&first), flatten(&second));
        assert!(cache(&t, x).is_none(), "x is painted inline now");
        let outer_list = nested(&second, 0);
        assert!(
            !outer_list
                .ops()
                .iter()
                .any(|op| matches!(op, DrawOp::DrawDisplayList(_)))
        );

        // And back.
        t.update_paint_only::<Probe>(x, |p| p.boundary = true);
        let third = t.flush_paint(root).unwrap();
        assert_eq!(*third, *first);
        assert!(cache(&t, x).is_some());
    }

    #[test]
    fn retained_output_flattens_to_a_from_scratch_paint() {
        // Padding(2, 3) > Column [X boundary > Column [Y boundary, z], W boundary, v]
        let mut t = RenderTree::new();
        let pc = counter();
        let root = t.insert(RenderPadding::new(EdgeInsets::ltrb(2.0, 3.0, 0.0, 0.0)));
        let col = t.insert(Column::new(counter()));
        let x = t.insert(Probe::new(Size::ZERO, Color::RED, pc.clone()).boundary());
        let x_col = t.insert(Column::new(counter()));
        let y = t.insert(Probe::new(Size::new(5.0, 5.0), Color::GREEN, pc.clone()).boundary());
        let z = probe(&mut t, 7.0, 3.0, Color::BLUE, &pc);
        let w = t.insert(Probe::new(Size::new(8.0, 8.0), YELLOW, pc.clone()).boundary());
        let v = probe(&mut t, 2.0, 2.0, Color::BLACK, &pc);
        t.append_child(root, col).unwrap();
        for k in [x, w, v] {
            t.append_child(col, k).unwrap();
        }
        t.append_child(x, x_col).unwrap();
        t.append_child(x_col, y).unwrap();
        t.append_child(x_col, z).unwrap();
        t.layout(root, LOOSE_100).unwrap();

        let retained = t.flush_paint(root).unwrap();
        let boundaries = [x, y, w];
        for b in boundaries {
            t.update_paint_only::<Probe>(b, |p| p.boundary = false);
        }
        let scratch = t.paint(root).unwrap();
        assert!(
            scratch
                .ops()
                .iter()
                .all(|op| matches!(op, DrawOp::DrawRect { .. })),
            "without boundaries the list is flat"
        );
        assert_eq!(flatten(&retained), scratch.ops());
        assert_eq!(
            scratch.ops(),
            &[
                fill(Rect::from_ltwh(2.0, 3.0, 7.0, 8.0), Color::RED),
                fill(Rect::from_ltwh(2.0, 3.0, 5.0, 5.0), Color::GREEN),
                fill(Rect::from_ltwh(2.0, 8.0, 7.0, 3.0), Color::BLUE),
                fill(Rect::from_ltwh(2.0, 11.0, 8.0, 8.0), YELLOW),
                fill(Rect::from_ltwh(2.0, 19.0, 2.0, 2.0), Color::BLACK),
            ]
        );
        assert_eq!(*t.flush_paint(root).unwrap(), scratch);
    }

    /// Small deterministic generator for the stress test.
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from((self.0 >> 33) % n as u64).unwrap()
        }

        fn below_f64(&mut self, n: usize) -> f64 {
            f64::from(u32::try_from(self.below(n)).unwrap())
        }
    }

    #[test]
    fn retained_paint_matches_scratch_paint_under_random_edits() {
        let mut t = RenderTree::new();
        let pc = counter();
        let colors = [Color::RED, Color::GREEN, Color::BLUE, YELLOW, Color::BLACK];
        let root = t.insert(Column::new(counter()));
        // Containers that lay out every child.
        let col = t.insert(Column::new(counter()));
        let stack = t.insert(Stack);
        // A boundary that holds a fixed column.
        let boxed = t.insert(Probe::new(Size::ZERO, Color::WHITE, pc.clone()).boundary());
        let boxed_col = t.insert(Column::new(counter()));
        t.append_child(boxed, boxed_col).unwrap();
        for k in [col, stack, boxed] {
            t.append_child(root, k).unwrap();
        }
        let containers = [root, col, stack, boxed_col];
        let mut leaves = Vec::new();
        for i in 0..10_usize {
            let n = f64::from(u32::try_from(i).unwrap());
            let mut p = Probe::new(
                Size::new(3.0 + n, 2.0 + n % 3.0),
                colors[i % colors.len()],
                pc.clone(),
            );
            p.boundary = i % 3 == 0;
            let leaf = t.insert(p);
            t.append_child(containers[i % containers.len()], leaf).unwrap();
            leaves.push(leaf);
        }
        let movable: Vec<RenderId> = leaves.iter().copied().chain([col, stack]).collect();
        t.layout(root, BoxConstraints::loose(Size::new(200.0, 200.0)))
            .unwrap();

        let mut rng = Lcg(7);
        let (mut retained_calls, mut scratch_calls) = (0, 0);
        for step in 0..400 {
            match rng.below(7) {
                0 => {
                    let leaf = leaves[rng.below(leaves.len())];
                    let color = colors[rng.below(colors.len())];
                    t.update_paint_only::<Probe>(leaf, |p| p.color = color);
                }
                1 => {
                    let leaf = leaves[rng.below(leaves.len())];
                    let size = Size::new(rng.below_f64(12), rng.below_f64(12));
                    t.update::<Probe>(leaf, |p| p.preferred = size);
                }
                2 => {
                    let leaf = leaves[rng.below(leaves.len())];
                    t.update_paint_only::<Probe>(leaf, |p| p.boundary = !p.boundary);
                }
                3 => {
                    let node = movable[rng.below(movable.len())];
                    if let Some(parent) = t.parent(node) {
                        let siblings: Vec<RenderId> = t.children(parent).filter(|&k| k != node).collect();
                        let after = (!siblings.is_empty() && rng.below(3) > 0)
                            .then(|| siblings[rng.below(siblings.len())]);
                        t.move_child_after(node, after).unwrap();
                    }
                }
                4 | 5 => {
                    let node = movable[rng.below(movable.len())];
                    let target = containers[rng.below(containers.len())];
                    // Cycles are refused and change nothing.
                    let _ = t.reparent(node, target);
                }
                _ => {
                    let node = movable[rng.below(movable.len())];
                    t.detach(node).unwrap();
                }
            }
            t.flush_layout().unwrap();
            let before = pc.get();
            let retained = t.flush_paint(root).unwrap();
            let mid = pc.get();
            let scratch = t.paint(root).unwrap();
            retained_calls += mid - before;
            scratch_calls += pc.get() - mid;
            assert_eq!(*retained, scratch, "step {step}");
            assert_eq!(flatten(&retained), flatten(&scratch), "step {step}");
            let calls = pc.get();
            assert!(Arc::ptr_eq(&retained, &t.flush_paint(root).unwrap()));
            assert_eq!(pc.get(), calls, "a clean flush paints nothing");
        }
        // Clean boundaries were reused along the way.
        assert!(
            retained_calls * 2 < scratch_calls,
            "{retained_calls} vs {scratch_calls}"
        );
    }

    #[test]
    fn deep_chain_paints_and_marks() {
        // Paint is recursive like layout; see `two_thousand_deep_padding_chain`.
        const DEPTH: usize = 2_000;
        let handle = std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(|| {
                let mut t = RenderTree::new();
                let root = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
                let mut deepest = root;
                for _ in 1..DEPTH {
                    let p = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
                    t.append_child(deepest, p).unwrap();
                    deepest = p;
                }
                let leaf = t.insert(RenderColoredBox::new(Color::RED));
                t.append_child(deepest, leaf).unwrap();
                t.layout(root, BoxConstraints::tight(Size::new(5_000.0, 5_000.0)))
                    .unwrap();
                let list = t.flush_paint(root).unwrap();
                let d = f64::from(u32::try_from(DEPTH).unwrap());
                let expected = fill(
                    Rect::from_ltwh(d, d, 5_000.0 - 2.0 * d, 5_000.0 - 2.0 * d),
                    Color::RED,
                );
                assert_eq!(list.ops(), std::slice::from_ref(&expected));
                t.update_paint_only::<RenderColoredBox>(leaf, |b| b.color = Color::BLUE);
                assert!(t.needs_paint(root));
                assert!(!Arc::ptr_eq(&list, &t.flush_paint(root).unwrap()));
                let hit = t.hit_test(root, Offset::new(2_500.0, 2_500.0));
                assert_eq!(hit.entries.len(), DEPTH + 1);
                assert_eq!(hit.target(), Some(leaf));
            })
            .unwrap();
        handle.join().unwrap();
    }
}
