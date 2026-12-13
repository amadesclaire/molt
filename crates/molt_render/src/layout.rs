//! Flutter's box layout protocol: [`RenderTree::layout`],
//! [`RenderTree::flush_layout`], [`LayoutCtx`] and [`LayoutError`].
//!
//! Layout is recursive. A parent lays out a child in the middle of its own
//! `perform_layout` and uses the size right away. To make that borrow work
//! without `RefCell`, the child's object is taken out of its node for the
//! duration of its `perform_layout` and put back afterwards. While it is out,
//! the context holds the whole tree mutably.

use std::fmt;

use molt_core::{BoxConstraints, Offset, Size};

use crate::tree::{RenderId, RenderTree};

/// A broken rule of the layout protocol.
///
/// Layout does not stop at the first error. The offending node gets a
/// clamped or zero size and layout carries on, so one bad node does not
/// poison the frame. The first error of a pass is returned from
/// [`RenderTree::layout`] or [`RenderTree::flush_layout`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayoutError {
    /// An id does not refer to a live node.
    MissingNode(RenderId),
    /// [`RenderTree::layout`] was called on a node that has a parent. Only
    /// detached nodes can be laid out from outside; attached ones are laid
    /// out by their parent.
    Attached(RenderId),
    /// A node used a [`LayoutCtx`] child method on a node that is not one of
    /// its direct children.
    NotAChild {
        /// The node whose `perform_layout` made the call.
        parent: RenderId,
        /// The node it tried to use.
        child: RenderId,
    },
    /// A node was handed constraints that are not normalized. It was laid
    /// out with [`BoxConstraints::normalize`] applied instead.
    ConstraintsNotNormalized {
        /// The node that received the constraints.
        id: RenderId,
        /// The constraints as handed down.
        constraints: BoxConstraints,
    },
    /// A node returned a size its constraints do not allow. The size was
    /// clamped into the constraints.
    SizeViolatesConstraints {
        /// The node that returned the size.
        id: RenderId,
        /// The size it returned.
        size: Size,
        /// The constraints it was given.
        constraints: BoxConstraints,
    },
    /// A node returned an infinite or NaN size. It was given the smallest
    /// size its constraints allow instead, with any infinite minimum read as
    /// zero.
    NonFiniteSize {
        /// The node that returned the size.
        id: RenderId,
        /// The size it returned.
        size: Size,
    },
    /// A node was asked to lay out while its object was already taken out,
    /// meaning it is in the middle of its own layout. It keeps its previous
    /// size.
    Reentrant(RenderId),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingNode(id) => write!(f, "render node {id:?} does not exist"),
            Self::Attached(id) => write!(
                f,
                "render node {id:?} has a parent, so only its parent can lay it out"
            ),
            Self::NotAChild { parent, child } => {
                write!(f, "render node {child:?} is not a child of {parent:?}")
            }
            Self::ConstraintsNotNormalized { id, constraints } => {
                write!(f, "render node {id:?} was given non-normalized constraints {constraints:?}")
            }
            Self::SizeViolatesConstraints { id, size, constraints } => write!(
                f,
                "render node {id:?} returned size {size:?}, which violates {constraints:?}"
            ),
            Self::NonFiniteSize { id, size } => {
                write!(f, "render node {id:?} returned non-finite size {size:?}")
            }
            Self::Reentrant(id) => write!(f, "render node {id:?} is already being laid out"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// What a render object sees of the tree during its `perform_layout`.
///
/// It holds the whole [`RenderTree`] mutably plus the id of the node being
/// laid out, and only lets that node touch its own direct children. Child
/// methods called with anything else record a [`LayoutError`] and do nothing
/// (sizes and offsets read back as zero).
#[derive(Debug)]
pub struct LayoutCtx<'a> {
    tree: &'a mut RenderTree,
    id: RenderId,
}

impl LayoutCtx<'_> {
    /// The id of the node being laid out.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The first child, for render objects that have at most one, like
    /// Flutter's `RenderObjectWithChildMixin.child`.
    pub fn child(&self) -> Option<RenderId> {
        self.first_child()
    }

    /// The first child.
    pub fn first_child(&self) -> Option<RenderId> {
        self.tree.tree.first_child(self.id)
    }

    /// The last child.
    pub fn last_child(&self) -> Option<RenderId> {
        self.tree.tree.last_child(self.id)
    }

    /// The child after `child`. `None` if `child` is the last child or not a
    /// child of this node.
    pub fn next_sibling(&self, child: RenderId) -> Option<RenderId> {
        self.is_child(child)
            .then(|| self.tree.tree.next_sibling(child))
            .flatten()
    }

    /// The child before `child`. `None` if `child` is the first child or not
    /// a child of this node.
    pub fn prev_sibling(&self, child: RenderId) -> Option<RenderId> {
        self.is_child(child)
            .then(|| self.tree.tree.prev_sibling(child))
            .flatten()
    }

    /// How many children this node has.
    pub fn child_count(&self) -> usize {
        self.tree.tree.child_count(self.id)
    }

    /// The children in order, collected so the tree can be mutated while
    /// iterating.
    pub fn children(&self) -> Vec<RenderId> {
        self.tree.tree.children(self.id).collect()
    }

    /// Lays out `child` with `constraints` and returns its size. This node
    /// depends on the size, so if the child changes later this node is laid
    /// out again too (unless the constraints are tight).
    ///
    /// Returns the cached size without running the child's `perform_layout`
    /// when the child is clean and the constraints are unchanged.
    pub fn layout_child(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        if !self.check_child(child) {
            return Size::ZERO;
        }
        self.tree.layout_node(child, constraints, true)
    }

    /// Lays out `child` with `constraints` when this node does not depend
    /// on the child's size. That makes the child a relayout boundary: when
    /// it changes later, only it is laid out again.
    pub fn layout_child_ignoring_size(&mut self, child: RenderId, constraints: BoxConstraints) {
        if self.check_child(child) {
            self.tree.layout_node(child, constraints, false);
        }
    }

    /// Sets the position of `child` in this node's coordinates.
    pub fn position_child(&mut self, child: RenderId, offset: Offset) {
        if self.check_child(child)
            && let Some(node) = self.tree.tree.get_mut(child)
        {
            node.offset = offset;
        }
    }

    /// The size of `child` from its last layout.
    pub fn child_size(&mut self, child: RenderId) -> Size {
        if !self.check_child(child) {
            return Size::ZERO;
        }
        self.tree.tree.get(child).map_or(Size::ZERO, |n| n.size)
    }

    /// The position of `child` in this node's coordinates.
    pub fn child_offset(&mut self, child: RenderId) -> Offset {
        if !self.check_child(child) {
            return Offset::ZERO;
        }
        self.tree.tree.get(child).map_or(Offset::ZERO, |n| n.offset)
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.tree.parent(child) == Some(self.id)
    }

    /// Whether `child` is a live direct child. Records an error if not.
    fn check_child(&mut self, child: RenderId) -> bool {
        if !self.tree.tree.contains(child) {
            self.tree.report(LayoutError::MissingNode(child));
            false
        } else if !self.is_child(child) {
            self.tree.report(LayoutError::NotAChild {
                parent: self.id,
                child,
            });
            false
        } else {
            true
        }
    }
}

impl RenderTree {
    /// Lays out the detached node `id` with `constraints` and returns its size.
    ///
    /// Only detached nodes (the root, or any other subtree that is not
    /// attached) can be laid out from outside. An attached node is laid out
    /// by its parent, so asking for it is refused with
    /// [`LayoutError::Attached`].
    ///
    /// Layout is skipped when `id` is clean and `constraints` equal the last
    /// ones. Afterwards, any relayout boundaries inside the subtree that are
    /// still queued are flushed too, so the whole subtree is clean when this
    /// returns. Boundaries in other subtrees stay queued for
    /// [`flush_layout`](Self::flush_layout).
    ///
    /// # Errors
    ///
    /// - [`LayoutError::MissingNode`] or [`LayoutError::Attached`] before
    ///   anything is laid out.
    /// - Otherwise the first error of the pass. Layout still completes, and
    ///   every node has a valid size.
    pub fn layout(&mut self, id: RenderId, constraints: BoxConstraints) -> Result<Size, LayoutError> {
        if !self.tree.contains(id) {
            return Err(LayoutError::MissingNode(id));
        }
        if self.tree.parent(id).is_some() {
            return Err(LayoutError::Attached(id));
        }
        self.error = None;
        let size = self.layout_node(id, constraints, false);
        self.flush_dirty(Some(id));
        match self.error.take() {
            Some(error) => Err(error),
            None => Ok(size),
        }
    }

    /// Lays out every queued relayout boundary, shallowest first, each with
    /// the constraints of its last layout.
    ///
    /// Queued ids that were removed, are clean by now, or are no longer
    /// their own boundary (because they moved) are skipped. A moved subtree
    /// is laid out by its new parent, or by the next [`layout`](Self::layout)
    /// call if it is detached.
    ///
    /// # Errors
    ///
    /// The first error of the pass. Layout still completes.
    pub fn flush_layout(&mut self) -> Result<(), LayoutError> {
        self.error = None;
        self.flush_dirty(None);
        match self.error.take() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Lays out queued boundaries. With `scope`, only those inside the
    /// detached subtree rooted there; the rest stay queued.
    fn flush_dirty(&mut self, scope: Option<RenderId>) {
        let pending = std::mem::take(&mut self.dirty);
        let (mut queue, rest): (Vec<RenderId>, Vec<RenderId>) = match scope {
            Some(scope) => pending
                .into_iter()
                .partition(|&d| self.tree.root_of(d) == Some(scope)),
            None => (pending, Vec::new()),
        };
        self.dirty = rest;
        queue.retain(|&d| self.tree.contains(d));
        queue.sort_by_cached_key(|&d| (self.tree.depth(d), d));
        queue.dedup();
        for id in queue {
            let Some(node) = self.tree.get(id) else {
                continue;
            };
            if !node.needs_layout || node.relayout_boundary != Some(id) {
                continue;
            }
            let Some(constraints) = node.constraints else {
                continue;
            };
            // `false`: the node is a boundary, so whether its parent uses its
            // size does not matter, and passing false keeps it one.
            self.layout_node(id, constraints, false);
        }
    }

    /// Records `error` unless an earlier one is already recorded.
    pub(crate) fn report(&mut self, error: LayoutError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    /// Lays out one node. The core of the protocol, shared by
    /// [`layout`](Self::layout), [`flush_layout`](Self::flush_layout) and
    /// [`LayoutCtx::layout_child`].
    pub(crate) fn layout_node(
        &mut self,
        id: RenderId,
        constraints: BoxConstraints,
        parent_uses_size: bool,
    ) -> Size {
        let constraints = if constraints.is_normalized() {
            constraints
        } else {
            self.report(LayoutError::ConstraintsNotNormalized { id, constraints });
            constraints.normalize()
        };

        let parent = self.tree.parent(id);
        let boundary = match parent {
            Some(parent) if parent_uses_size && !constraints.is_tight() => self
                .tree
                .get(parent)
                .and_then(|p| p.relayout_boundary)
                // The parent is mid-layout, so its boundary is always set.
                // Falling back to `id` keeps the walk-up finite regardless.
                .unwrap_or(id),
            _ => id,
        };

        let Some(node) = self.tree.get_mut(id) else {
            self.report(LayoutError::MissingNode(id));
            return Size::ZERO;
        };
        if node.object.is_none() {
            let size = node.size;
            self.report(LayoutError::Reentrant(id));
            return size;
        }

        if !node.needs_layout && node.constraints == Some(constraints) {
            let size = node.size;
            if node.relayout_boundary != Some(boundary) {
                node.relayout_boundary = Some(boundary);
                self.propagate_boundary(id);
            }
            return size;
        }

        let boundary_changed = node.relayout_boundary.is_some_and(|old| old != boundary);
        node.relayout_boundary = Some(boundary);
        node.constraints = Some(constraints);
        let Some(mut object) = node.object.take() else {
            return Size::ZERO;
        };
        if boundary_changed {
            self.clean_descendant_boundaries(id);
        }

        let returned = object.perform_layout(&mut LayoutCtx { tree: self, id }, constraints);
        let size = self.checked_size(id, returned, constraints);

        if let Some(node) = self.tree.get_mut(id) {
            node.object = Some(object);
            node.size = size;
            node.needs_layout = false;
        }
        size
    }

    /// `size` if it is finite and satisfies `constraints`, otherwise a valid
    /// replacement, with the problem reported.
    fn checked_size(&mut self, id: RenderId, size: Size, constraints: BoxConstraints) -> Size {
        if !size.is_finite() {
            self.report(LayoutError::NonFiniteSize { id, size });
            return finite_or_zero(constraints.smallest());
        }
        if !constraints.is_satisfied_by(size) {
            self.report(LayoutError::SizeViolatesConstraints { id, size, constraints });
            return finite_or_zero(constraints.constrain(size));
        }
        size
    }
}

/// `size` with any non-finite dimension replaced by zero. Only reachable
/// with constraints whose minimum is infinite, which no finite size satisfies.
fn finite_or_zero(size: Size) -> Size {
    let fix = |v: f64| if v.is_finite() { v } else { 0.0 };
    Size::new(fix(size.width), fix(size.height))
}
