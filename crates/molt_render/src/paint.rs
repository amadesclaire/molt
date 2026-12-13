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
//! while its node is clean. See the [tree module](crate::RenderTree) docs for
//! how invalidation reaches every boundary that embeds a changed one.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use molt_core::{Offset, Size};
use molt_paint::{Canvas, DisplayList};

use crate::object::RenderObject;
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
    if node.needs_layout || node.constraints.is_none() {
        return Err(PaintError::NeedsLayout(id));
    }
    // The object is only out of its node during layout, which needs the
    // tree mutably, so this cannot fail while painting.
    node.object.as_deref().ok_or(PaintError::MissingNode(id))
}

/// Paints one child: inline, or by embedding its list if it is a boundary.
fn paint_node(tree: &RenderTree, canvas: &mut Canvas, session: &mut PaintSession, id: RenderId, offset: Offset) {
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
    pub fn flush_paint(&mut self, root: RenderId) -> Result<Arc<DisplayList>, PaintError> {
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
