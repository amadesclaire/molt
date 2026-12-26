//! Flutter's box layout protocol: [`RenderTree::layout`],
//! [`RenderTree::flush_layout`], [`LayoutCtx`] and [`LayoutError`].
//!
//! Layout is recursive. A parent lays out a child in the middle of its own
//! `perform_layout` and uses the size right away. To make that borrow work
//! without `RefCell`, the child's object is taken out of its node for the
//! duration of its `perform_layout` and put back afterwards. While it is out,
//! the context holds the whole tree mutably.

use std::any::Any;
use std::fmt;

use molt_core::{BoxConstraints, Offset, Size};

use crate::baseline::TextBaseline;
use crate::sliver::{LayoutProtocol, SliverConstraints, SliverGeometry};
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
    /// A node was laid out with a protocol it does not speak: a box object
    /// asked for a sliver geometry, or a sliver asked for a box size. It
    /// returned zero geometry or the smallest allowed size.
    WrongProtocol {
        /// The node that was misused.
        id: RenderId,
        /// The protocol the node speaks.
        expected: LayoutProtocol,
    },
    /// A sliver was handed constraints that are not normalized. It was laid
    /// out with [`SliverConstraints::normalize`] applied instead.
    SliverConstraintsNotNormalized {
        /// The node that received the constraints.
        id: RenderId,
        /// The constraints as handed down.
        constraints: SliverConstraints,
    },
    /// A sliver returned a geometry that breaks the rules of
    /// [`SliverGeometry::is_valid_for`]. It was replaced by
    /// [`SliverGeometry::sanitized`].
    InvalidSliverGeometry {
        /// The node that returned the geometry.
        id: RenderId,
        /// The geometry it returned.
        geometry: SliverGeometry,
    },
    /// A viewport was given unbounded constraints along its main axis, where
    /// it needs a finite extent. It took the smallest allowed extent.
    UnboundedViewport(RenderId),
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
                write!(
                    f,
                    "render node {id:?} was given non-normalized constraints {constraints:?}"
                )
            }
            Self::SizeViolatesConstraints {
                id,
                size,
                constraints,
            } => write!(
                f,
                "render node {id:?} returned size {size:?}, which violates {constraints:?}"
            ),
            Self::NonFiniteSize { id, size } => {
                write!(f, "render node {id:?} returned non-finite size {size:?}")
            }
            Self::Reentrant(id) => write!(f, "render node {id:?} is already being laid out"),
            Self::WrongProtocol { id, expected } => write!(
                f,
                "render node {id:?} speaks the {expected:?} layout protocol but was laid out with the other one"
            ),
            Self::SliverConstraintsNotNormalized { id, constraints } => write!(
                f,
                "render node {id:?} was given non-normalized sliver constraints {constraints:?}"
            ),
            Self::InvalidSliverGeometry { id, geometry } => {
                write!(
                    f,
                    "render node {id:?} returned invalid sliver geometry {geometry:?}"
                )
            }
            Self::UnboundedViewport(id) => write!(
                f,
                "viewport {id:?} was given unbounded constraints along its main axis"
            ),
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

    /// Lays out the sliver `child` with `constraints` and returns its
    /// geometry, like Flutter's `child.layout(constraints, parentUsesSize:
    /// true)` on a `RenderSliver`. This node depends on the geometry. A
    /// sliver is never a relayout boundary.
    ///
    /// Returns the cached geometry without running the child's
    /// `perform_sliver_layout` when the child is clean and the constraints
    /// are unchanged. Records an error and returns zero geometry if `child`
    /// is not a live direct child.
    pub fn layout_sliver_child(&mut self, child: RenderId, constraints: SliverConstraints) -> SliverGeometry {
        if !self.check_child(child) {
            return SliverGeometry::ZERO;
        }
        self.tree.layout_sliver_node(child, constraints)
    }

    /// The geometry of the sliver `child` from its last layout. `None` if it
    /// was never laid out as a sliver, or is not a direct child (which
    /// records an error).
    pub fn child_sliver_geometry(&mut self, child: RenderId) -> Option<SliverGeometry> {
        if !self.check_child(child) {
            return None;
        }
        self.tree.sliver_geometry(child)
    }

    /// The parent data of `child`, mutably, if it is a `T` and `child` is a
    /// direct child. Changing it marks nothing: it is for data the parent
    /// writes during its own layout, such as
    /// [`SliverMultiBoxParentData::layout_offset`](crate::SliverMultiBoxParentData::layout_offset).
    pub fn child_parent_data_mut<T: Any>(&mut self, child: RenderId) -> Option<&mut T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree
            .tree
            .get_mut(child)?
            .parent_data
            .as_deref_mut()?
            .downcast_mut::<T>()
    }

    /// Records [`LayoutError::WrongProtocol`] for this node, which speaks
    /// `expected` but was laid out with the other protocol. Sliver objects
    /// call this from `perform_layout`.
    pub fn report_wrong_protocol(&mut self, expected: LayoutProtocol) {
        self.tree.report(LayoutError::WrongProtocol {
            id: self.id,
            expected,
        });
    }

    /// Records `error` for this pass unless an earlier error is already
    /// recorded. For render objects that detect a broken rule themselves,
    /// such as [`LayoutError::UnboundedViewport`].
    pub fn report(&mut self, error: LayoutError) {
        self.tree.report(error);
    }

    /// Sets the position of `child` in this node's coordinates. A changed
    /// position marks this node as needing paint.
    pub fn position_child(&mut self, child: RenderId, offset: Offset) {
        if self.check_child(child)
            && let Some(node) = self.tree.tree.get_mut(child)
            && node.offset != offset
        {
            node.offset = offset;
            self.tree.mark_needs_paint(self.id);
        }
    }

    /// The parent data of `child`, if it is a `T`.
    ///
    /// `None` if there is none, it is another type, or `child` is not a
    /// direct child of this node. Unlike the other child methods this one
    /// does not record an error for a foreign id, so it can borrow `self`
    /// immutably.
    pub fn child_parent_data<T: Any>(&self, child: RenderId) -> Option<&T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree.parent_data(child)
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

    /// The min intrinsic width of `child` at `height`. See
    /// [`RenderTree::min_intrinsic_width`]. This node's layout then depends
    /// on it: a later change to `child` lays this node out again even if
    /// `child` is a relayout boundary.
    pub fn child_min_intrinsic_width(&mut self, child: RenderId, height: f64) -> f64 {
        if !self.check_child(child) {
            return 0.0;
        }
        self.tree.min_intrinsic_width(child, height)
    }

    /// The max intrinsic width of `child` at `height`. See
    /// [`RenderTree::max_intrinsic_width`].
    pub fn child_max_intrinsic_width(&mut self, child: RenderId, height: f64) -> f64 {
        if !self.check_child(child) {
            return 0.0;
        }
        self.tree.max_intrinsic_width(child, height)
    }

    /// The min intrinsic height of `child` at `width`. See
    /// [`RenderTree::min_intrinsic_height`].
    pub fn child_min_intrinsic_height(&mut self, child: RenderId, width: f64) -> f64 {
        if !self.check_child(child) {
            return 0.0;
        }
        self.tree.min_intrinsic_height(child, width)
    }

    /// The max intrinsic height of `child` at `width`. See
    /// [`RenderTree::max_intrinsic_height`].
    pub fn child_max_intrinsic_height(&mut self, child: RenderId, width: f64) -> f64 {
        if !self.check_child(child) {
            return 0.0;
        }
        self.tree.max_intrinsic_height(child, width)
    }

    /// The size `child` would take with `constraints`, without laying it
    /// out. See [`RenderTree::dry_layout`].
    pub fn child_dry_layout(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        if !self.check_child(child) {
            return Size::ZERO;
        }
        self.tree.dry_layout(child, constraints)
    }

    /// The distance from the top of `child` to its `baseline`, in the
    /// child's own coordinates (its offset is not added). Usable right after
    /// [`layout_child`](Self::layout_child). `None` if the child has no such
    /// baseline, needs layout, or is not a child.
    pub fn child_baseline(&mut self, child: RenderId, baseline: TextBaseline) -> Option<f64> {
        if !self.check_child(child) {
            return None;
        }
        self.tree.distance_to_baseline(child, baseline)
    }

    /// The service of type `T` stored on the tree, if any. See
    /// [`RenderTree::insert_service`].
    pub fn service<T: Any>(&self) -> Option<&T> {
        self.tree.services.get()
    }

    /// The service of type `T` stored on the tree, mutably, if any.
    pub fn service_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.tree.services.get_mut()
    }

    /// The whole tree, read-only.
    pub(crate) fn tree(&self) -> &RenderTree {
        self.tree
    }

    /// Stores a service, like [`RenderTree::insert_service`].
    pub(crate) fn insert_service<T: Any>(&mut self, value: T) -> Option<T> {
        self.tree.services.insert(value)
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
        node.sliver_constraints = None;
        // Mark paint before the object is taken out: `mark_needs_paint` may
        // stop early at a dirty node whose object is out, because such a node
        // marked all of its ancestors here. Marking on every layout covers a
        // changed size, and positions the object changes during its layout.
        self.mark_needs_paint(id);
        let Some(mut object) = self.tree.get_mut(id).and_then(|n| n.object.take()) else {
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

    /// Lays out one sliver node: the sliver counterpart of
    /// [`layout_node`](Self::layout_node), used by
    /// [`LayoutCtx::layout_sliver_child`].
    ///
    /// A sliver's parent always uses its geometry, so a sliver is never a
    /// relayout boundary: it records its parent's boundary.
    pub(crate) fn layout_sliver_node(
        &mut self,
        id: RenderId,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let constraints = if constraints.is_normalized() {
            constraints
        } else {
            self.report(LayoutError::SliverConstraintsNotNormalized { id, constraints });
            constraints.normalize()
        };
        let boundary = self
            .tree
            .parent(id)
            .and_then(|p| self.tree.get(p))
            .and_then(|p| p.relayout_boundary)
            .unwrap_or(id);

        let Some(node) = self.tree.get_mut(id) else {
            self.report(LayoutError::MissingNode(id));
            return SliverGeometry::ZERO;
        };
        if node.object.is_none() {
            let geometry = node.sliver_geometry;
            self.report(LayoutError::Reentrant(id));
            return geometry;
        }
        if !node.needs_layout && node.sliver_constraints == Some(constraints) {
            let geometry = node.sliver_geometry;
            if node.relayout_boundary != Some(boundary) {
                node.relayout_boundary = Some(boundary);
                self.propagate_boundary(id);
            }
            return geometry;
        }

        let boundary_changed = node.relayout_boundary.is_some_and(|old| old != boundary);
        node.relayout_boundary = Some(boundary);
        node.sliver_constraints = Some(constraints);
        node.constraints = None;
        self.mark_needs_paint(id);
        let Some(mut object) = self.tree.get_mut(id).and_then(|n| n.object.take()) else {
            return SliverGeometry::ZERO;
        };
        if boundary_changed {
            self.clean_descendant_boundaries(id);
        }

        let returned = object.perform_sliver_layout(&mut LayoutCtx { tree: self, id }, constraints);
        let geometry = if returned.is_valid_for(&constraints) {
            returned
        } else {
            self.report(LayoutError::InvalidSliverGeometry {
                id,
                geometry: returned,
            });
            returned.sanitized(&constraints)
        };

        if let Some(node) = self.tree.get_mut(id) {
            node.object = Some(object);
            node.sliver_geometry = geometry;
            node.size = Size::from_axes(
                constraints.axis(),
                geometry.paint_extent,
                constraints.cross_axis_extent,
            );
            node.needs_layout = false;
        }
        geometry
    }

    /// `size` if it is finite and satisfies `constraints`, otherwise a valid
    /// replacement, with the problem reported.
    fn checked_size(&mut self, id: RenderId, size: Size, constraints: BoxConstraints) -> Size {
        if !size.is_finite() {
            self.report(LayoutError::NonFiniteSize { id, size });
            return finite_or_zero(constraints.smallest());
        }
        if !constraints.is_satisfied_by(size) {
            self.report(LayoutError::SizeViolatesConstraints {
                id,
                size,
                constraints,
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{BadSize, Column, Counter, Fixed, Rogue, Wrapper, assert_consistent, counter};
    use crate::{RenderConstrainedBox, RenderObject, RenderPadding};
    use molt_core::EdgeInsets;

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));

    fn fixed(t: &mut RenderTree, w: f64, h: f64) -> (RenderId, Counter) {
        let calls = counter();
        (t.insert(Fixed::new(Size::new(w, h), calls.clone())), calls)
    }

    fn calls(counters: &[&Counter]) -> Vec<usize> {
        counters.iter().map(|c| c.get()).collect()
    }

    fn reset(counters: &[&Counter]) {
        for c in counters {
            c.set(0);
        }
    }

    // ---- constraint propagation ----

    #[test]
    fn tight_forces_size() {
        let mut t = RenderTree::new();
        let (a, _) = fixed(&mut t, 30.0, 40.0);
        let tight = BoxConstraints::tight(Size::new(100.0, 100.0));
        assert_eq!(t.layout(a, tight), Ok(Size::new(100.0, 100.0)));
        assert_eq!(t.constraints(a), Some(tight));
        assert!(t.is_relayout_boundary(a));
    }

    #[test]
    fn loose_allows_smaller_and_caps_larger() {
        let mut t = RenderTree::new();
        let (a, _) = fixed(&mut t, 30.0, 40.0);
        assert_eq!(t.layout(a, LOOSE_100), Ok(Size::new(30.0, 40.0)));
        let (b, _) = fixed(&mut t, 500.0, 500.0);
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 50.0))),
            Ok(Size::new(100.0, 50.0))
        );
        let (c, _) = fixed(&mut t, 10.0, 10.0);
        assert_eq!(
            t.layout(c, BoxConstraints::new(20.0, 100.0, 20.0, 100.0)),
            Ok(Size::new(20.0, 20.0))
        );
    }

    #[test]
    fn unbounded_uses_preference() {
        let mut t = RenderTree::new();
        let (a, _) = fixed(&mut t, 1234.0, 0.5);
        assert_eq!(t.layout(a, BoxConstraints::UNBOUNDED), Ok(Size::new(1234.0, 0.5)));
    }

    #[test]
    fn tight_parent_overrides_child_through_wrappers() {
        let mut t = RenderTree::new();
        let w = t.insert(Wrapper::pass_through(counter()));
        let (leaf, _) = fixed(&mut t, 5.0, 5.0);
        t.append_child(w, leaf).unwrap();
        let tight = BoxConstraints::tight(Size::new(70.0, 30.0));
        assert_eq!(t.layout(w, tight), Ok(Size::new(70.0, 30.0)));
        assert_eq!(t.size(leaf), Some(Size::new(70.0, 30.0)));
        // A loosening wrapper lets the child pick its own size inside.
        let l = t.insert(Wrapper::loosen(counter()));
        let (leaf2, _) = fixed(&mut t, 5.0, 5.0);
        t.append_child(l, leaf2).unwrap();
        assert_eq!(t.layout(l, tight), Ok(Size::new(70.0, 30.0)));
        assert_eq!(t.size(leaf2), Some(Size::new(5.0, 5.0)));
    }

    // ---- nested padding and constrained box ----

    #[test]
    fn padding_inside_constrained_box() {
        let mut t = RenderTree::new();
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            100.0, 80.0,
        ))));
        let p = t.insert(RenderPadding::new(EdgeInsets::ltrb(5.0, 10.0, 15.0, 20.0)));
        let (leaf, _) = fixed(&mut t, 1000.0, 1000.0);
        t.append_child(cb, p).unwrap();
        t.append_child(p, leaf).unwrap();

        assert_eq!(
            t.layout(cb, BoxConstraints::UNBOUNDED),
            Ok(Size::new(100.0, 80.0))
        );
        assert_eq!(t.size(p), Some(Size::new(100.0, 80.0)));
        assert_eq!(t.offset(p), Some(Offset::ZERO));
        assert_eq!(
            t.constraints(leaf),
            Some(BoxConstraints::tight(Size::new(80.0, 50.0)))
        );
        assert_eq!(t.size(leaf), Some(Size::new(80.0, 50.0)));
        assert_eq!(t.offset(leaf), Some(Offset::new(5.0, 10.0)));
    }

    #[test]
    fn constrained_box_inside_padding() {
        let mut t = RenderTree::new();
        let p = t.insert(RenderPadding::new(EdgeInsets::all(10.0)));
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::new(
            0.0, 50.0, 0.0, 30.0,
        )));
        let (leaf, _) = fixed(&mut t, 200.0, 200.0);
        t.append_child(p, cb).unwrap();
        t.append_child(cb, leaf).unwrap();

        let loose = BoxConstraints::loose(Size::new(300.0, 300.0));
        assert_eq!(t.layout(p, loose), Ok(Size::new(70.0, 50.0)));
        assert_eq!(
            t.constraints(cb),
            Some(BoxConstraints::new(0.0, 280.0, 0.0, 280.0))
        );
        assert_eq!(t.size(cb), Some(Size::new(50.0, 30.0)));
        assert_eq!(t.offset(cb), Some(Offset::new(10.0, 10.0)));
        assert_eq!(t.size(leaf), Some(Size::new(50.0, 30.0)));
        assert_eq!(t.offset(leaf), Some(Offset::ZERO));

        // Tight incoming constraints beat the box's own maximums.
        let tight = BoxConstraints::tight(Size::new(300.0, 300.0));
        assert_eq!(t.layout(p, tight), Ok(Size::new(300.0, 300.0)));
        assert_eq!(t.size(cb), Some(Size::new(280.0, 280.0)));
        assert_eq!(t.size(leaf), Some(Size::new(280.0, 280.0)));
        assert_eq!(t.offset(cb), Some(Offset::new(10.0, 10.0)));
    }

    #[test]
    fn two_paddings() {
        let mut t = RenderTree::new();
        let p1 = t.insert(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)));
        let p2 = t.insert(RenderPadding::new(EdgeInsets::all(5.0)));
        let (leaf, _) = fixed(&mut t, 10.0, 10.0);
        t.append_child(p1, p2).unwrap();
        t.append_child(p2, leaf).unwrap();

        assert_eq!(t.layout(p1, LOOSE_100), Ok(Size::new(24.0, 26.0)));
        assert_eq!(t.constraints(p2), Some(BoxConstraints::new(0.0, 96.0, 0.0, 94.0)));
        assert_eq!(t.size(p2), Some(Size::new(20.0, 20.0)));
        assert_eq!(t.offset(p2), Some(Offset::new(1.0, 2.0)));
        assert_eq!(
            t.constraints(leaf),
            Some(BoxConstraints::new(0.0, 86.0, 0.0, 84.0))
        );
        assert_eq!(t.size(leaf), Some(Size::new(10.0, 10.0)));
        assert_eq!(t.offset(leaf), Some(Offset::new(5.0, 5.0)));
    }

    #[test]
    fn padding_box_padding_stack() {
        // padding(4) > box(min 30x30, max 60x40) > padding(ltrb 2,3,4,5) > leaf 10x10
        let mut t = RenderTree::new();
        let outer = t.insert(RenderPadding::new(EdgeInsets::all(4.0)));
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::new(
            30.0, 60.0, 30.0, 40.0,
        )));
        let inner = t.insert(RenderPadding::new(EdgeInsets::ltrb(2.0, 3.0, 4.0, 5.0)));
        let (leaf, _) = fixed(&mut t, 10.0, 10.0);
        t.append_child(outer, cb).unwrap();
        t.append_child(cb, inner).unwrap();
        t.append_child(inner, leaf).unwrap();

        assert_eq!(t.layout(outer, LOOSE_100), Ok(Size::new(38.0, 38.0)));
        // outer deflates to (0..92, 0..92); the box narrows it to (30..60, 30..40).
        assert_eq!(t.constraints(cb), Some(BoxConstraints::new(0.0, 92.0, 0.0, 92.0)));
        assert_eq!(
            t.constraints(inner),
            Some(BoxConstraints::new(30.0, 60.0, 30.0, 40.0))
        );
        // inner deflates by (6, 8) to (24..54, 22..32); the leaf is pushed up to 24x22.
        assert_eq!(
            t.constraints(leaf),
            Some(BoxConstraints::new(24.0, 54.0, 22.0, 32.0))
        );
        assert_eq!(t.size(leaf), Some(Size::new(24.0, 22.0)));
        assert_eq!(t.offset(leaf), Some(Offset::new(2.0, 3.0)));
        assert_eq!(t.size(inner), Some(Size::new(30.0, 30.0)));
        assert_eq!(t.size(cb), Some(Size::new(30.0, 30.0)));
        assert_eq!(t.offset(inner), Some(Offset::ZERO));
        assert_eq!(t.offset(cb), Some(Offset::new(4.0, 4.0)));
    }

    #[test]
    fn nested_without_leaf() {
        let mut t = RenderTree::new();
        let p = t.insert(RenderPadding::new(EdgeInsets::symmetric(3.0, 7.0)));
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::new(
            10.0, 20.0, 5.0, 6.0,
        )));
        t.append_child(p, cb).unwrap();
        assert_eq!(t.layout(p, LOOSE_100), Ok(Size::new(16.0, 19.0)));
        assert_eq!(t.size(cb), Some(Size::new(10.0, 5.0)));
        assert_eq!(t.offset(cb), Some(Offset::new(3.0, 7.0)));
    }

    // ---- moving subtrees ----

    #[test]
    fn moved_subtree_lays_out_under_new_parent() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let p1 = t.insert(RenderPadding::new(EdgeInsets::all(10.0)));
        let p2 = t.insert(RenderPadding::new(EdgeInsets::ltrb(30.0, 0.0, 0.0, 5.0)));
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::new(
            0.0, 1000.0, 0.0, 20.0,
        )));
        let (leaf, _) = fixed(&mut t, 1000.0, 1000.0);
        t.append_child(root, p1).unwrap();
        t.append_child(root, p2).unwrap();
        t.append_child(p1, cb).unwrap();
        t.append_child(cb, leaf).unwrap();
        t.set_root(root).unwrap();

        // root max width 100: p1 gives cb 0..80, cb caps height at 20.
        assert_eq!(t.layout(root, LOOSE_100), Ok(Size::new(100.0, 45.0)));
        assert_eq!(t.size(cb), Some(Size::new(80.0, 20.0)));
        assert_eq!(t.size(p1), Some(Size::new(100.0, 40.0)));
        assert_eq!(t.size(p2), Some(Size::new(30.0, 5.0)));
        assert_eq!(t.offset(p2), Some(Offset::new(0.0, 40.0)));
        assert_eq!(t.offset(cb), Some(Offset::new(10.0, 10.0)));

        t.reparent(cb, p2).unwrap();
        assert_eq!(
            t.offset(cb),
            Some(Offset::ZERO),
            "offset is reset on a parent change"
        );
        t.flush_layout().unwrap();
        // p2 gives cb 0..70 wide.
        assert_eq!(t.size(cb), Some(Size::new(70.0, 20.0)));
        assert_eq!(t.size(leaf), Some(Size::new(70.0, 20.0)));
        assert_eq!(t.offset(cb), Some(Offset::new(30.0, 0.0)));
        assert_eq!(t.size(p1), Some(Size::new(20.0, 20.0)));
        assert_eq!(t.size(p2), Some(Size::new(100.0, 25.0)));
        assert_eq!(t.offset(p2), Some(Offset::new(0.0, 20.0)));
        assert_eq!(t.size(root), Some(Size::new(100.0, 45.0)));
        assert_eq!(t.len(), 5);
        assert_consistent(&t);

        // Detach and re-attach elsewhere by hand.
        assert_eq!(t.detach(cb), Ok(Some(p2)));
        t.flush_layout().unwrap();
        assert_eq!(t.size(p2), Some(Size::new(30.0, 5.0)));
        assert_eq!(t.size(root), Some(Size::new(30.0, 25.0)));
        assert_eq!(t.len(), 5, "a detached subtree is not orphaned or dropped");
        assert_eq!(t.tree.roots().count(), 2);
        t.insert_child_after(root, cb, None).unwrap();
        t.flush_layout().unwrap();
        assert_eq!(t.children(root).collect::<Vec<_>>(), [cb, p1, p2]);
        assert_eq!(t.size(cb), Some(Size::new(100.0, 20.0)));
        assert_eq!(t.offset(p1), Some(Offset::new(0.0, 20.0)));
        assert_eq!(t.offset(p2), Some(Offset::new(0.0, 40.0)));
        assert_eq!(t.size(root), Some(Size::new(100.0, 45.0)));
        assert_consistent(&t);
    }

    #[test]
    fn moving_relays_out_both_parents_and_reuses_the_subtree() {
        let mut t = RenderTree::new();
        let (rc, w1c, w2c) = (counter(), counter(), counter());
        let root = t.insert(Column::new(rc.clone()));
        let w1 = t.insert(Wrapper::pass_through(w1c.clone()));
        let w2 = t.insert(Wrapper::pass_through(w2c.clone()));
        let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
        t.append_child(root, w1).unwrap();
        t.append_child(root, w2).unwrap();
        t.append_child(w1, leaf).unwrap();
        t.layout(root, LOOSE_100).unwrap();
        assert_eq!(calls(&[&rc, &w1c, &w2c, &lc]), [1, 1, 1, 1]);
        reset(&[&rc, &w1c, &w2c, &lc]);

        t.reparent(leaf, w2).unwrap();
        t.flush_layout().unwrap();
        // Both parents and their common ancestor run again. The leaf gets the
        // same constraints from w2 as it got from w1, so it is not laid out.
        assert_eq!(calls(&[&rc, &w1c, &w2c, &lc]), [1, 1, 1, 0]);
        assert_eq!(t.size(w1), Some(Size::ZERO));
        assert_eq!(t.size(w2), Some(Size::new(10.0, 10.0)));
        assert_eq!(t.offset(w2), Some(Offset::ZERO));
        // The boundary record was restored by propagation.
        assert_eq!(t.relayout_boundary(leaf), Some(root));
        assert_consistent(&t);
    }

    #[test]
    fn reattached_subtree_with_new_constraints_is_relaid_out() {
        let mut t = RenderTree::new();
        let a = t.insert(Wrapper::tight(Size::new(50.0, 50.0), counter()));
        let b = t.insert(Wrapper::tight(Size::new(20.0, 20.0), counter()));
        let mid = t.insert(Wrapper::loosen(counter()));
        let (leaf, lc) = fixed(&mut t, 30.0, 30.0);
        t.append_child(a, mid).unwrap();
        t.append_child(mid, leaf).unwrap();
        t.layout(a, LOOSE_100).unwrap();
        t.layout(b, LOOSE_100).unwrap();
        assert_eq!(t.size(leaf), Some(Size::new(30.0, 30.0)));
        assert_eq!(t.relayout_boundary(leaf), Some(mid));

        t.reparent(mid, b).unwrap();
        assert_eq!(t.relayout_boundary(mid), None);
        assert_eq!(
            t.relayout_boundary(leaf),
            None,
            "inherited records are cleared on a move"
        );
        t.flush_layout().unwrap();
        // `a` and `b` are detached roots and their own boundaries, so the flush got both.
        assert_eq!(t.size(mid), Some(Size::new(20.0, 20.0)));
        assert_eq!(t.size(leaf), Some(Size::new(20.0, 20.0)));
        assert_eq!(lc.get(), 2);
        assert_eq!(t.relayout_boundary(mid), Some(mid));
        assert_eq!(t.relayout_boundary(leaf), Some(mid));
        assert_eq!(t.size(a), Some(Size::ZERO));
        assert_consistent(&t);
    }

    #[test]
    fn detached_subtree_waits_for_explicit_layout() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let w = t.insert(Wrapper::loosen(counter()));
        let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
        t.append_child(root, w).unwrap();
        t.append_child(w, leaf).unwrap();
        t.layout(root, LOOSE_100).unwrap();
        t.detach(w).unwrap();
        t.flush_layout().unwrap();
        lc.set(0);

        // `w` lost its parent; marking inside it queues nothing.
        assert!(t.update::<Fixed>(leaf, |f| f.preferred = Size::new(40.0, 40.0)));
        assert!(t.needs_layout(w));
        t.flush_layout().unwrap();
        assert_eq!(lc.get(), 0);
        assert_eq!(t.size(leaf), Some(Size::new(10.0, 10.0)));

        // Laying out the detached subtree picks the change up.
        assert_eq!(t.layout(w, LOOSE_100), Ok(Size::new(40.0, 40.0)));
        assert_eq!(lc.get(), 1);
        assert!(t.is_relayout_boundary(w));
        assert_consistent(&t);
    }

    // ---- incremental layout ----

    #[test]
    fn second_layout_with_same_constraints_is_free() {
        let mut t = RenderTree::new();
        let (rc, pc) = (counter(), counter());
        let root = t.insert(Column::new(rc.clone()));
        let w = t.insert(Wrapper::loosen(pc.clone()));
        let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
        let (leaf2, lc2) = fixed(&mut t, 20.0, 5.0);
        t.append_child(root, w).unwrap();
        t.append_child(w, leaf).unwrap();
        t.append_child(root, leaf2).unwrap();
        assert_eq!(t.layout(root, LOOSE_100), Ok(Size::new(20.0, 15.0)));
        assert_eq!(calls(&[&rc, &pc, &lc, &lc2]), [1, 1, 1, 1]);
        assert_eq!(t.layout(root, LOOSE_100), Ok(Size::new(20.0, 15.0)));
        assert_eq!(calls(&[&rc, &pc, &lc, &lc2]), [1, 1, 1, 1]);
        t.flush_layout().unwrap();
        assert_eq!(calls(&[&rc, &pc, &lc, &lc2]), [1, 1, 1, 1]);

        // New constraints re-run the root; children whose constraints did not
        // change are skipped.
        assert_eq!(
            t.layout(root, BoxConstraints::loose(Size::new(100.0, 200.0))),
            Ok(Size::new(20.0, 15.0))
        );
        assert_eq!(calls(&[&rc, &pc, &lc, &lc2]), [2, 1, 1, 1]);
        // A narrower max width reaches everyone.
        t.layout(root, BoxConstraints::loose(Size::new(15.0, 200.0)))
            .unwrap();
        assert_eq!(calls(&[&rc, &pc, &lc, &lc2]), [3, 2, 2, 2]);
        assert_eq!(t.size(leaf2), Some(Size::new(15.0, 5.0)));
    }

    /// root (Wrapper pass-through) > a (Wrapper loosen) > b (Wrapper loosen) > leaf
    fn chain(t: &mut RenderTree) -> ([RenderId; 4], [Counter; 4]) {
        let cs = [counter(), counter(), counter(), counter()];
        let root = t.insert(Wrapper::pass_through(cs[0].clone()));
        let a = t.insert(Wrapper::loosen(cs[1].clone()));
        let b = t.insert(Wrapper::loosen(cs[2].clone()));
        let leaf = t.insert(Fixed::new(Size::new(10.0, 10.0), cs[3].clone()));
        t.append_child(root, a).unwrap();
        t.append_child(a, b).unwrap();
        t.append_child(b, leaf).unwrap();
        ([root, a, b, leaf], cs)
    }

    #[test]
    fn update_relays_out_up_to_tight_boundary_only() {
        let mut t = RenderTree::new();
        let ([root, a, b, leaf], cs) = chain(&mut t);
        let cs: Vec<&Counter> = cs.iter().collect();
        // Tight root constraints pass through to `a`, which makes it a boundary.
        t.layout(root, BoxConstraints::tight(Size::new(200.0, 200.0)))
            .unwrap();
        assert_eq!(calls(&cs), [1, 1, 1, 1]);
        assert!(t.is_relayout_boundary(root));
        assert!(t.is_relayout_boundary(a));
        assert!(!t.is_relayout_boundary(b));
        assert_eq!(t.relayout_boundary(b), Some(a));
        assert_eq!(t.relayout_boundary(leaf), Some(a));
        reset(&cs);

        assert!(t.update::<Fixed>(leaf, |f| f.preferred = Size::new(50.0, 60.0)));
        assert!(t.needs_layout(leaf) && t.needs_layout(b) && t.needs_layout(a));
        assert!(!t.needs_layout(root));
        assert_eq!(t.dirty, [a]);
        t.flush_layout().unwrap();
        assert_eq!(calls(&cs), [0, 1, 1, 1]);
        assert_eq!(t.size(leaf), Some(Size::new(50.0, 60.0)));
        assert_eq!(t.size(b), Some(Size::new(50.0, 60.0)));
        assert_eq!(t.size(a), Some(Size::new(200.0, 200.0)));
        assert!(t.dirty.is_empty());

        // Flushing again does nothing.
        reset(&cs);
        t.flush_layout().unwrap();
        assert_eq!(calls(&cs), [0, 0, 0, 0]);

        // Updating `b` itself stops at `a` too.
        assert!(t.update::<Wrapper>(b, |w| w.offset = Offset::new(1.0, 1.0)));
        t.flush_layout().unwrap();
        assert_eq!(calls(&cs), [0, 1, 1, 0]);
        assert_eq!(t.offset(leaf), Some(Offset::new(1.0, 1.0)));
        assert_consistent(&t);
    }

    #[test]
    fn update_without_boundary_relays_out_to_root() {
        let mut t = RenderTree::new();
        let ([root, a, _, leaf], cs) = chain(&mut t);
        let cs: Vec<&Counter> = cs.iter().collect();
        t.layout(root, LOOSE_100).unwrap();
        assert!(!t.is_relayout_boundary(a));
        assert_eq!(t.relayout_boundary(leaf), Some(root));
        reset(&cs);
        t.update::<Fixed>(leaf, |f| f.preferred = Size::new(1.0, 2.0));
        assert_eq!(t.dirty, [root]);
        t.flush_layout().unwrap();
        assert_eq!(calls(&cs), [1, 1, 1, 1]);
        assert_eq!(t.size(root), Some(Size::new(1.0, 2.0)));
    }

    #[test]
    fn layout_flushes_dirty_boundaries_inside_its_subtree() {
        let mut t = RenderTree::new();
        let ([root, _, _, leaf], cs) = chain(&mut t);
        let cs: Vec<&Counter> = cs.iter().collect();
        let tight = BoxConstraints::tight(Size::new(200.0, 200.0));
        t.layout(root, tight).unwrap();
        let ([other, _, _, o_leaf], ocs) = chain(&mut t);
        t.layout(other, tight).unwrap();
        reset(&cs);
        t.update::<Fixed>(leaf, |f| f.preferred = Size::new(3.0, 3.0));
        t.update::<Fixed>(o_leaf, |f| f.preferred = Size::new(4.0, 4.0));
        ocs[3].set(0);

        // Root is clean with the same constraints, but the queued boundary
        // inside it is still laid out.
        assert_eq!(t.layout(root, tight), Ok(Size::new(200.0, 200.0)));
        assert_eq!(calls(&cs), [0, 1, 1, 1]);
        assert_eq!(t.size(leaf), Some(Size::new(3.0, 3.0)));
        // The other tree's boundary is still queued.
        assert_eq!(ocs[3].get(), 0);
        assert_eq!(t.dirty.len(), 1);
        t.flush_layout().unwrap();
        assert_eq!(ocs[3].get(), 1);
        assert_eq!(t.size(o_leaf), Some(Size::new(4.0, 4.0)));
    }

    #[test]
    fn tight_child_shields_parent() {
        // parent sizes itself to its child, but the child's constraints are tight.
        let mut t = RenderTree::new();
        let (pc, cc) = (counter(), counter());
        let parent = t.insert(Wrapper::tight(Size::new(40.0, 40.0), pc.clone()));
        let child = t.insert(Wrapper::loosen(cc.clone()));
        let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
        t.append_child(parent, child).unwrap();
        t.append_child(child, leaf).unwrap();
        t.layout(parent, LOOSE_100).unwrap();
        assert!(t.is_relayout_boundary(child));
        reset(&[&pc, &cc, &lc]);

        t.update::<Fixed>(leaf, |f| f.preferred = Size::new(20.0, 30.0));
        t.flush_layout().unwrap();
        assert_eq!(calls(&[&pc, &cc, &lc]), [0, 1, 1]);
        assert!(!t.needs_layout(parent));
        assert_eq!(t.size(leaf), Some(Size::new(20.0, 30.0)));
        assert_eq!(t.size(child), Some(Size::new(40.0, 40.0)));
    }

    #[test]
    fn layout_child_ignoring_size_makes_a_boundary() {
        let mut t = RenderTree::new();
        let (pc, cc) = (counter(), counter());
        let parent = t.insert(Wrapper::loosen(pc.clone()).ignoring_size(Size::new(80.0, 80.0)));
        let child = t.insert(Wrapper::pass_through(cc.clone()));
        let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
        t.append_child(parent, child).unwrap();
        t.append_child(child, leaf).unwrap();
        assert_eq!(t.layout(parent, LOOSE_100), Ok(Size::new(80.0, 80.0)));
        // Loose constraints, but the parent ignores the size.
        assert!(!t.constraints(child).unwrap().is_tight());
        assert!(t.is_relayout_boundary(child));
        assert_eq!(t.relayout_boundary(leaf), Some(child));
        reset(&[&pc, &cc, &lc]);

        t.update::<Fixed>(leaf, |f| f.preferred = Size::new(20.0, 30.0));
        t.flush_layout().unwrap();
        assert_eq!(calls(&[&pc, &cc, &lc]), [0, 1, 1]);
        assert_eq!(t.size(child), Some(Size::new(20.0, 30.0)));
        assert_eq!(t.size(parent), Some(Size::new(80.0, 80.0)));
    }

    #[test]
    fn boundary_change_on_skipped_child_is_propagated() {
        let mut t = RenderTree::new();
        let (pc, cc, gc) = (counter(), counter(), counter());
        let parent = t.insert(Wrapper::loosen(pc.clone()).ignoring_size(Size::new(80.0, 80.0)));
        let child = t.insert(Wrapper::loosen(cc.clone()));
        let grand = t.insert(Wrapper::loosen(gc.clone()));
        let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
        t.append_child(parent, child).unwrap();
        t.append_child(child, grand).unwrap();
        t.append_child(grand, leaf).unwrap();
        t.layout(parent, LOOSE_100).unwrap();
        assert_eq!(t.relayout_boundary(leaf), Some(child));
        reset(&[&pc, &cc, &gc, &lc]);

        // The parent starts using the size. The child is clean with the same
        // constraints, so it is skipped, but it is no longer a boundary.
        t.update::<Wrapper>(parent, |w| w.uses_size = true);
        t.flush_layout().unwrap();
        assert_eq!(calls(&[&pc, &cc, &gc, &lc]), [1, 0, 0, 0]);
        assert!(!t.is_relayout_boundary(child));
        assert_eq!(t.relayout_boundary(child), Some(parent));
        assert_eq!(t.relayout_boundary(grand), Some(parent));
        assert_eq!(t.relayout_boundary(leaf), Some(parent));
        assert_eq!(t.size(parent), Some(Size::new(10.0, 10.0)));
        assert_consistent(&t);

        // So a change deep down now reaches the parent.
        t.update::<Fixed>(leaf, |f| f.preferred = Size::new(25.0, 25.0));
        assert_eq!(t.dirty, [parent]);
        t.flush_layout().unwrap();
        assert_eq!(calls(&[&pc, &cc, &gc, &lc]), [2, 1, 1, 1]);
        assert_eq!(t.size(parent), Some(Size::new(25.0, 25.0)));

        // And back: ignoring the size again makes the child a boundary, and
        // its descendants follow.
        t.update::<Wrapper>(parent, |w| w.uses_size = false);
        t.flush_layout().unwrap();
        assert_eq!(calls(&[&pc, &cc, &gc, &lc]), [3, 1, 1, 1]);
        assert_eq!(t.relayout_boundary(leaf), Some(child));
        assert_consistent(&t);
    }

    #[test]
    fn boundary_change_on_relaid_child_cleans_descendants() {
        // The child's constraints change from tight to loose at the same time
        // as it stops being a boundary.
        let mut t = RenderTree::new();
        let parent = t.insert(Wrapper::pass_through(counter()));
        let child = t.insert(Wrapper::loosen(counter()));
        let (leaf, _) = fixed(&mut t, 10.0, 10.0);
        t.append_child(parent, child).unwrap();
        t.append_child(child, leaf).unwrap();
        t.layout(parent, BoxConstraints::tight(Size::new(50.0, 50.0)))
            .unwrap();
        assert!(t.is_relayout_boundary(child));
        assert_eq!(t.relayout_boundary(leaf), Some(child));

        t.layout(parent, LOOSE_100).unwrap();
        assert!(!t.is_relayout_boundary(child));
        assert_eq!(t.relayout_boundary(child), Some(parent));
        assert_eq!(t.relayout_boundary(leaf), Some(parent));
        assert_consistent(&t);
    }

    #[test]
    fn deep_dirty_boundaries_are_flushed_shallowest_first() {
        // Two queued boundaries, one inside the other: the inner one is
        // laid out by the outer one and must not run twice.
        let mut t = RenderTree::new();
        let ([root, a, b, leaf], cs) = chain(&mut t);
        let cs: Vec<&Counter> = cs.iter().collect();
        t.update::<Wrapper>(a, |w| {
            w.mode = crate::test_support::ChildConstraints::Tight(Size::new(30.0, 30.0));
        });
        t.layout(root, BoxConstraints::tight(Size::new(90.0, 90.0)))
            .unwrap();
        assert!(t.is_relayout_boundary(a) && t.is_relayout_boundary(b));
        reset(&cs);

        t.mark_needs_layout(leaf); // queues b
        t.mark_needs_layout(a); // queues a
        assert_eq!(t.dirty, [b, a]);
        t.flush_layout().unwrap();
        assert_eq!(calls(&cs), [0, 1, 1, 1]);
        assert!(t.dirty.is_empty());
    }

    #[test]
    fn marking_twice_queues_once() {
        let mut t = RenderTree::new();
        let ([root, _, _, leaf], cs) = chain(&mut t);
        t.layout(root, LOOSE_100).unwrap();
        reset(&cs.iter().collect::<Vec<_>>());
        t.mark_needs_layout(leaf);
        t.mark_needs_layout(leaf);
        t.mark_needs_layout(root);
        assert_eq!(t.dirty, [root]);
        t.flush_layout().unwrap();
        assert_eq!(cs[0].get(), 1);
    }

    // ---- errors ----

    #[test]
    fn layout_refuses_attached_nodes() {
        let mut t = RenderTree::new();
        let p = t.insert(Column::new(counter()));
        let (c, cc) = fixed(&mut t, 1.0, 1.0);
        t.append_child(p, c).unwrap();
        assert_eq!(t.layout(c, LOOSE_100), Err(LayoutError::Attached(c)));
        assert_eq!(cc.get(), 0);
        assert!(t.needs_layout(c));
    }

    #[test]
    fn size_violating_constraints_is_clamped_and_siblings_still_lay_out() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let (a, _) = fixed(&mut t, 10.0, 10.0);
        let bad = t.insert(BadSize {
            size: Size::new(500.0, 7.0),
        });
        let (b, _) = fixed(&mut t, 20.0, 20.0);
        for c in [a, bad, b] {
            t.append_child(root, c).unwrap();
        }
        let result = t.layout(root, LOOSE_100);
        assert_eq!(
            result,
            Err(LayoutError::SizeViolatesConstraints {
                id: bad,
                size: Size::new(500.0, 7.0),
                constraints: BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY),
            })
        );
        assert_eq!(t.size(bad), Some(Size::new(100.0, 7.0)));
        assert_eq!(t.size(a), Some(Size::new(10.0, 10.0)));
        assert_eq!(t.size(b), Some(Size::new(20.0, 20.0)));
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 17.0)));
        assert_eq!(t.size(root), Some(Size::new(100.0, 37.0)));
        assert!(!t.needs_layout(bad));
        // The error does not stick to later passes.
        assert_eq!(t.layout(root, LOOSE_100), Ok(Size::new(100.0, 37.0)));
    }

    #[test]
    fn every_error_displays() {
        {
            let id = RenderId::default();
            let errors = [
                LayoutError::MissingNode(id),
                LayoutError::Attached(id),
                LayoutError::NotAChild {
                    parent: id,
                    child: id,
                },
                LayoutError::ConstraintsNotNormalized {
                    id,
                    constraints: BoxConstraints::UNBOUNDED,
                },
                LayoutError::SizeViolatesConstraints {
                    id,
                    size: Size::ZERO,
                    constraints: BoxConstraints::UNBOUNDED,
                },
                LayoutError::NonFiniteSize { id, size: Size::ZERO },
                LayoutError::Reentrant(id),
            ];
            for e in errors {
                assert!(!e.to_string().is_empty());
                let _: &dyn std::error::Error = &e;
            }
        }
    }

    #[test]
    fn non_finite_size_is_replaced() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let inf = t.insert(BadSize {
            size: Size::new(5.0, f64::INFINITY),
        });
        let nan = t.insert(BadSize {
            size: Size::new(f64::NAN, 1.0),
        });
        let (after, _) = fixed(&mut t, 3.0, 4.0);
        for c in [inf, nan, after] {
            t.append_child(root, c).unwrap();
        }
        let result = t.layout(root, LOOSE_100);
        assert!(matches!(
            result,
            Err(LayoutError::NonFiniteSize { id, size }) if id == inf && size.height.is_infinite()
        ));
        assert_eq!(t.size(inf), Some(Size::ZERO));
        assert_eq!(t.size(nan), Some(Size::ZERO));
        assert_eq!(t.size(after), Some(Size::new(3.0, 4.0)));
        assert_eq!(t.size(root), Some(Size::new(3.0, 4.0)));

        // Infinite minimums cannot be met by any finite size; still finite.
        let expand = t.insert(BadSize {
            size: Size::new(1.0, 1.0),
        });
        let result = t.layout(expand, BoxConstraints::EXPAND);
        assert!(matches!(result, Err(LayoutError::SizeViolatesConstraints { .. })));
        assert_eq!(t.size(expand), Some(Size::ZERO));
        // A layout that returns infinity under unbounded constraints is reported too.
        let unbounded = t.insert(BadSize { size: Size::INFINITE });
        assert!(matches!(
            t.layout(unbounded, BoxConstraints::UNBOUNDED),
            Err(LayoutError::NonFiniteSize { .. })
        ));
        assert_eq!(t.size(unbounded), Some(Size::ZERO));
    }

    #[test]
    fn non_normalized_constraints_are_normalized() {
        let mut t = RenderTree::new();
        let (a, _) = fixed(&mut t, 10.0, 10.0);
        let bad = BoxConstraints::new(50.0, 20.0, -5.0, 30.0);
        assert_eq!(
            t.layout(a, bad),
            Err(LayoutError::ConstraintsNotNormalized {
                id: a,
                constraints: bad
            })
        );
        assert_eq!(t.constraints(a), Some(BoxConstraints::new(50.0, 50.0, 0.0, 30.0)));
        assert_eq!(t.size(a), Some(Size::new(50.0, 10.0)));

        // Handed down by a parent: the child is named, siblings carry on.
        let root = t.insert(Column::new(counter()));
        let (c, _) = fixed(&mut t, 1.0, 1.0);
        let rogue = t.insert(Rogue {
            target: c,
            child_constraints: BoxConstraints::new(f64::NAN, 5.0, 0.0, 5.0),
        });
        let (sib, _) = fixed(&mut t, 2.0, 2.0);
        t.append_child(root, rogue).unwrap();
        t.append_child(rogue, c).unwrap();
        t.append_child(root, sib).unwrap();
        let result = t.layout(root, LOOSE_100);
        assert!(matches!(result, Err(LayoutError::ConstraintsNotNormalized { id, .. }) if id == c));
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 5.0, 0.0, 5.0)));
        assert_eq!(t.size(c), Some(Size::new(1.0, 1.0)));
        assert_eq!(t.size(sib), Some(Size::new(2.0, 2.0)));
    }

    #[test]
    fn laying_out_a_non_child_is_refused() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let (sibling, sc) = fixed(&mut t, 9.0, 9.0);
        let (grandchild, gc) = fixed(&mut t, 9.0, 9.0);
        let holder = t.insert(Column::new(counter()));
        let rogue = t.insert(Rogue {
            target: sibling,
            child_constraints: LOOSE_100,
        });
        let (own, oc) = fixed(&mut t, 4.0, 4.0);
        t.append_child(root, rogue).unwrap();
        t.append_child(root, sibling).unwrap();
        t.append_child(rogue, own).unwrap();
        t.append_child(rogue, holder).unwrap();
        t.append_child(holder, grandchild).unwrap();

        let result = t.layout(root, LOOSE_100);
        assert_eq!(
            result,
            Err(LayoutError::NotAChild {
                parent: rogue,
                child: sibling,
            })
        );
        // The sibling was laid out once, by root, not by the rogue.
        assert_eq!(sc.get(), 1);
        assert_eq!(oc.get(), 1);
        assert_eq!(gc.get(), 1);
        assert_eq!(t.size(sibling), Some(Size::new(9.0, 9.0)));

        // A grandchild is not a direct child either.
        t.update::<Rogue>(rogue, |r| r.target = grandchild);
        assert_eq!(
            t.flush_layout(),
            Err(LayoutError::NotAChild {
                parent: rogue,
                child: grandchild,
            })
        );
        // Laying out yourself is refused the same way.
        t.update::<Rogue>(rogue, |r| r.target = rogue);
        assert_eq!(
            t.flush_layout(),
            Err(LayoutError::NotAChild {
                parent: rogue,
                child: rogue,
            })
        );
        assert_consistent(&t);
    }

    #[test]
    fn laying_out_a_stale_child_is_refused() {
        let mut t = RenderTree::new();
        let (gone, _) = fixed(&mut t, 1.0, 1.0);
        t.remove_subtree(gone).unwrap();
        let rogue = t.insert(Rogue {
            target: gone,
            child_constraints: LOOSE_100,
        });
        let (own, _) = fixed(&mut t, 4.0, 4.0);
        t.append_child(rogue, own).unwrap();
        assert_eq!(t.layout(rogue, LOOSE_100), Err(LayoutError::MissingNode(gone)));
        assert_eq!(t.size(own), Some(Size::new(4.0, 4.0)));
        assert_eq!(t.size(rogue), Some(Size::ZERO));
    }

    #[test]
    fn ctx_rejects_foreign_ids_everywhere() {
        #[derive(Debug)]
        struct Prober {
            foreign: RenderId,
            seen: Vec<String>,
        }
        impl RenderObject for Prober {
            fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
                let f = self.foreign;
                ctx.position_child(f, Offset::new(5.0, 5.0));
                self.seen.push(format!(
                    "{:?} {:?} {:?} {:?}",
                    ctx.child_size(f),
                    ctx.child_offset(f),
                    ctx.next_sibling(f),
                    ctx.prev_sibling(f)
                ));
                ctx.layout_child_ignoring_size(f, constraints);
                assert_eq!(ctx.child_count(), 0);
                assert!(ctx.children().is_empty());
                assert_eq!(ctx.child(), None);
                constraints.smallest()
            }
        }
        let mut t = RenderTree::new();
        let other_root = t.insert(Column::new(counter()));
        let (foreign, fc) = fixed(&mut t, 1.0, 1.0);
        let (foreign_sib, _) = fixed(&mut t, 1.0, 1.0);
        t.append_child(other_root, foreign).unwrap();
        t.append_child(other_root, foreign_sib).unwrap();
        t.layout(other_root, LOOSE_100).unwrap();
        let p = t.insert(Prober {
            foreign,
            seen: Vec::new(),
        });
        let result = t.layout(p, LOOSE_100);
        assert_eq!(
            result,
            Err(LayoutError::NotAChild {
                parent: p,
                child: foreign
            })
        );
        assert_eq!(t.offset(foreign), Some(Offset::ZERO));
        assert_eq!(fc.get(), 1);
        let seen = &t.object::<Prober>(p).unwrap().seen;
        assert_eq!(seen, &[format!("{:?} {:?} None None", Size::ZERO, Offset::ZERO)]);
    }

    #[test]
    fn reentrant_layout_is_reported() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let (a, ac) = fixed(&mut t, 10.0, 10.0);
        let (b, bc) = fixed(&mut t, 20.0, 20.0);
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        t.layout(root, LOOSE_100).unwrap();

        // Simulate `a` being mid-layout by taking its object out, as
        // `layout_node` does, then force the root to lay it out again.
        let taken = t.tree.get_mut(a).unwrap().object.take();
        t.update::<Column>(root, |_| {});
        t.update::<Fixed>(b, |f| f.preferred = Size::new(30.0, 30.0));
        t.tree.get_mut(a).unwrap().needs_layout = true;
        assert_eq!(t.flush_layout(), Err(LayoutError::Reentrant(a)));
        assert_eq!(t.size(a), Some(Size::new(10.0, 10.0)), "keeps its previous size");
        assert_eq!(ac.get(), 1);
        assert_eq!(bc.get(), 2);
        assert_eq!(t.size(b), Some(Size::new(30.0, 30.0)));
        assert_eq!(t.size(root), Some(Size::new(30.0, 40.0)));

        // The same check guards the top-level entry point.
        let lone = t.insert(Fixed::new(Size::ZERO, counter()));
        let lone_obj = t.tree.get_mut(lone).unwrap().object.take();
        assert_eq!(t.layout(lone, LOOSE_100), Err(LayoutError::Reentrant(lone)));
        // Typed access sees nothing while the object is out.
        assert!(t.object::<Fixed>(lone).is_none());
        assert!(!t.update::<Fixed>(lone, |_| {}));

        // Put the objects back and everything recovers.
        t.tree.get_mut(a).unwrap().object = taken;
        t.tree.get_mut(lone).unwrap().object = lone_obj;
        t.mark_needs_layout(a);
        assert_eq!(t.flush_layout(), Ok(()));
        assert_eq!(ac.get(), 2);
        assert_eq!(t.layout(lone, LOOSE_100), Ok(Size::ZERO));
        assert_consistent(&t);
    }

    #[test]
    fn errors_report_the_first_one() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let first = t.insert(BadSize {
            size: Size::new(f64::NAN, 0.0),
        });
        let second = t.insert(BadSize {
            size: Size::new(1000.0, 0.0),
        });
        t.append_child(root, first).unwrap();
        t.append_child(root, second).unwrap();
        assert!(matches!(
            t.layout(root, LOOSE_100),
            Err(LayoutError::NonFiniteSize { id, .. }) if id == first
        ));
        assert_eq!(t.size(second), Some(Size::new(100.0, 0.0)));
    }

    #[test]
    fn reverse_walk_uses_last_child_and_prev_sibling() {
        let mut t = RenderTree::new();
        let col = t.insert(Column {
            reverse: true,
            calls: counter(),
        });
        let (a, _) = fixed(&mut t, 1.0, 1.0);
        let (b, _) = fixed(&mut t, 2.0, 2.0);
        let (c, _) = fixed(&mut t, 3.0, 3.0);
        for k in [a, b, c] {
            t.append_child(col, k).unwrap();
        }
        assert_eq!(t.layout(col, LOOSE_100), Ok(Size::new(3.0, 6.0)));
        assert_eq!(t.offset(c), Some(Offset::new(0.0, 0.0)));
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 3.0)));
        assert_eq!(t.offset(a), Some(Offset::new(0.0, 5.0)));

        // Reordering re-runs the parent and updates offsets.
        t.move_child_after(c, Some(a)).unwrap();
        t.flush_layout().unwrap();
        assert_eq!(t.children(col).collect::<Vec<_>>(), [a, c, b]);
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 0.0)));
        assert_eq!(t.offset(c), Some(Offset::new(0.0, 2.0)));
        assert_eq!(t.offset(a), Some(Offset::new(0.0, 5.0)));
    }

    // ---- depth ----

    #[test]
    fn two_thousand_deep_padding_chain() {
        // Layout is recursive by design (see ARCHITECTURE.md). Each level
        // costs a few stack frames, which in debug builds overflows the 2 MiB
        // default test thread stack at this depth, so run on a 256 MiB stack.
        const DEPTH: usize = 2_000;
        let handle = std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(|| {
                let mut t = RenderTree::new();
                let root = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
                let mut chain = vec![root];
                for _ in 1..DEPTH {
                    let p = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
                    t.append_child(*chain.last().unwrap(), p).unwrap();
                    chain.push(p);
                }
                let (leaf, lc) = fixed(&mut t, 10.0, 10.0);
                t.append_child(*chain.last().unwrap(), leaf).unwrap();

                let expected = 10.0 + 2.0 * 2_000.0;
                assert_eq!(
                    t.layout(root, BoxConstraints::loose(Size::new(10_000.0, 10_000.0))),
                    Ok(Size::new(expected, expected))
                );
                assert_eq!(t.size(*chain.last().unwrap()), Some(Size::new(12.0, 12.0)));
                assert_eq!(t.size(chain[1]), Some(Size::new(expected - 2.0, expected - 2.0)));
                assert!(
                    chain[1..]
                        .iter()
                        .all(|&p| t.offset(p) == Some(Offset::new(1.0, 1.0)))
                );
                assert_eq!(t.size(leaf), Some(Size::new(10.0, 10.0)));
                assert_eq!(t.relayout_boundary(leaf), Some(root));

                // A change at the bottom walks all the way up and back down.
                t.update::<Fixed>(leaf, |f| f.preferred = Size::new(20.0, 20.0));
                t.flush_layout().unwrap();
                assert_eq!(lc.get(), 2);
                assert_eq!(t.size(root), Some(Size::new(expected + 10.0, expected + 10.0)));

                // Moving the deep half under a fresh root works too.
                let other = t.insert(RenderPadding::new(EdgeInsets::ZERO));
                t.reparent(chain[1_000], other).unwrap();
                t.flush_layout().unwrap();
                assert_eq!(t.size(chain[999]), Some(Size::new(2.0, 2.0)));
                assert_eq!(
                    t.layout(other, BoxConstraints::UNBOUNDED),
                    Ok(Size::new(2_020.0, 2_020.0))
                );

                assert_eq!(t.remove_subtree(root).unwrap().len(), 1_000);
                assert_eq!(t.remove_subtree(other).unwrap().len(), 1_002);
                assert!(t.is_empty());
                assert!(t.dirty.is_empty());
            })
            .unwrap();
        handle.join().unwrap();
    }
}
