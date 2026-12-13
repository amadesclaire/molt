//! Paint transforms between nodes: [`TransformCtx`],
//! [`RenderObject::child_paint_transform`] and the tree-level helpers
//! [`RenderTree::transform_to_ancestor`], [`RenderTree::local_to_global`],
//! [`RenderTree::global_to_local`] and [`RenderTree::global_rect`].
//!
//! Flutter answers "where is this render object on screen" with
//! `applyPaintTransform` on each parent and `getTransformTo`, which
//! multiplies them up the tree. molt does the same with one hook per
//! object, [`RenderObject::child_paint_transform`]. Its default is a
//! translation by the child's offset, which is right for every object that
//! paints its children with `ctx.paint_child(child, offset +
//! ctx.child_offset(child))`, including viewports and slivers (their
//! children's offsets are physical paint offsets, scroll offsets included).
//! Objects that paint through a canvas transform return that transform.
//!
//! "Global" here means the coordinate space of the topmost ancestor of the
//! node: the root of its tree, or the top of a detached subtree.

use molt_core::{Affine, Offset, Rect, Size};

use crate::object::RenderObject;
use crate::sliver::{SliverConstraints, SliverGeometry};
use crate::tree::{RenderId, RenderTree};

/// What a render object sees of the tree while it answers
/// [`RenderObject::child_paint_transform`].
///
/// Read-only, over a shared tree borrow. Child methods return zero or
/// `None` for ids that are not direct children of this node.
#[derive(Clone, Copy, Debug)]
pub struct TransformCtx<'a> {
    tree: &'a RenderTree,
    id: RenderId,
}

impl<'a> TransformCtx<'a> {
    pub(crate) const fn new(tree: &'a RenderTree, id: RenderId) -> Self {
        Self { tree, id }
    }

    /// The id of the node being asked.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The whole tree, for objects whose transform depends on another node,
    /// such as a [`RenderFollowerLayer`](crate::RenderFollowerLayer).
    pub fn tree(&self) -> &'a RenderTree {
        self.tree
    }

    /// The size of this node from its last layout.
    pub fn size(&self) -> Size {
        self.tree.tree.get(self.id).map_or(Size::ZERO, |n| n.size)
    }

    /// The size of `child` from its last layout. Zero if it is not a child.
    pub fn child_size(&self, child: RenderId) -> Size {
        if self.is_child(child) {
            self.tree.tree.get(child).map_or(Size::ZERO, |n| n.size)
        } else {
            Size::ZERO
        }
    }

    /// The position of `child` in this node's coordinates. Zero if it is not
    /// a child.
    pub fn child_offset(&self, child: RenderId) -> Offset {
        if self.is_child(child) {
            self.tree.tree.get(child).map_or(Offset::ZERO, |n| n.offset)
        } else {
            Offset::ZERO
        }
    }

    /// The parent data of `child`, if it is a `T` and `child` is a child.
    pub fn child_parent_data<T: std::any::Any>(&self, child: RenderId) -> Option<&'a T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree.parent_data(child)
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

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }
}

impl RenderTree {
    /// The transform from `child`'s coordinates to its parent's, as the
    /// parent paints it: the parent's
    /// [`child_paint_transform`](RenderObject::child_paint_transform).
    ///
    /// `None` for a stale or detached `child`. While the parent is running
    /// layout (its object is out of the arena) this is the translation by
    /// the child's offset.
    pub fn child_paint_transform(&self, child: RenderId) -> Option<Affine> {
        let parent = self.tree.parent(child)?;
        let offset = self.tree.get(child)?.offset;
        let object: Option<&dyn RenderObject> = self.tree.get(parent)?.object.as_deref();
        Some(object.map_or_else(
            || Affine::translate(offset),
            |object| object.child_paint_transform(&TransformCtx::new(self, parent), child),
        ))
    }

    /// The transform from `id`'s coordinates to `ancestor`'s, like
    /// Flutter's `RenderObject.getTransformTo`: the product of every
    /// [`child_paint_transform`](RenderObject::child_paint_transform) on the
    /// way up.
    ///
    /// With `None`, or an `ancestor` that is not an ancestor of `id`, the
    /// transform goes to the topmost ancestor (global coordinates). Identity
    /// for a stale id or when `ancestor == Some(id)`.
    pub fn transform_to_ancestor(&self, id: RenderId, ancestor: Option<RenderId>) -> Affine {
        let mut transform = Affine::IDENTITY;
        let mut current = id;
        while Some(current) != ancestor {
            let Some(step) = self.child_paint_transform(current) else {
                break;
            };
            transform = step * transform;
            let Some(parent) = self.tree.parent(current) else {
                break;
            };
            current = parent;
        }
        transform
    }

    /// `point`, given in `id`'s coordinates, in global coordinates (through
    /// [`transform_to_ancestor`](Self::transform_to_ancestor) with no
    /// ancestor). `point` itself for a stale id.
    pub fn local_to_global(&self, id: RenderId, point: Offset) -> Offset {
        self.transform_to_ancestor(id, None).transform_point(point)
    }

    /// `point`, given in global coordinates, in `id`'s coordinates, like
    /// Flutter's `RenderBox.globalToLocal`. `None` when the transform cannot
    /// be inverted (something on the way scales to zero).
    pub fn global_to_local(&self, id: RenderId, point: Offset) -> Option<Offset> {
        self.transform_to_ancestor(id, None)
            .inverse()
            .map(|inverse| inverse.transform_point(point))
    }

    /// The bounding box of `id` (its size from the last layout, at its own
    /// origin) in global coordinates, through every paint transform above
    /// it. `None` for a stale id or a node never laid out.
    pub fn global_rect(&self, id: RenderId) -> Option<Rect> {
        let size = self.size(id)?;
        let local = Rect::from_origin_size(Offset::ZERO, size);
        Some(self.transform_to_ancestor(id, None).transform_rect_bbox(local))
    }

    /// Whether `ancestor` is a strict ancestor of `id`.
    pub(crate) fn is_ancestor_of(&self, ancestor: RenderId, id: RenderId) -> bool {
        let mut current = self.tree.parent(id);
        while let Some(node) = current {
            if node == ancestor {
                return true;
            }
            current = self.tree.parent(node);
        }
        false
    }
}
