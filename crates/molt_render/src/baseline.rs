//! Baselines, ported from Flutter's `RenderBox.getDistanceToActualBaseline`:
//! [`TextBaseline`], [`BaselineCtx`] and [`RenderTree::distance_to_baseline`].
//!
//! A baseline is read after layout, from the sizes and offsets layout
//! stored. Every object is read with `&self` over a shared tree borrow.

use std::any::Any;

use molt_core::{Offset, Size};

use crate::tree::{RenderId, RenderTree};

/// Which horizontal line to align text on, like Flutter's `TextBaseline`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextBaseline {
    /// The line the bottoms of most Latin glyphs sit on.
    Alphabetic,
    /// The line ideographic (CJK) glyphs sit on, near their bottom edge.
    Ideographic,
}

/// What a render object sees of the tree while it reports its baseline.
///
/// It holds the tree shared and the id of the node being asked. Child
/// getters return zero or `None` for ids that are not direct children.
#[derive(Debug)]
pub struct BaselineCtx<'a> {
    tree: &'a RenderTree,
    id: RenderId,
}

impl<'a> BaselineCtx<'a> {
    /// The id of the node being asked.
    pub fn id(&self) -> RenderId {
        self.id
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

    /// The children in order.
    pub fn children(&self) -> impl DoubleEndedIterator<Item = RenderId> + ExactSizeIterator + use<'a> {
        self.tree.children(self.id)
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
    pub fn child_parent_data<T: Any>(&self, child: RenderId) -> Option<&'a T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree.parent_data(child)
    }

    /// The service of type `T`, if any. See [`RenderTree::insert_service`].
    pub fn service<T: Any>(&self) -> Option<&'a T> {
        self.tree.services.get()
    }

    /// The distance from the top of `child` (its own coordinates, offset not
    /// added) to its `baseline`. `None` if it has none, needs layout, or is
    /// not a child.
    pub fn child_baseline(&self, child: RenderId, baseline: TextBaseline) -> Option<f64> {
        if !self.is_child(child) {
            return None;
        }
        baseline_of(self.tree, child, baseline)
    }

    /// The baseline of the first child that has one, plus that child's
    /// vertical offset, like Flutter's
    /// `defaultComputeDistanceToFirstActualBaseline`.
    pub fn default_distance_to_first_actual_baseline(&self, baseline: TextBaseline) -> Option<f64> {
        self.children()
            .find_map(|c| Some(self.child_baseline(c, baseline)? + self.child_offset(c).dy))
    }

    /// The smallest baseline over all children, each plus its vertical
    /// offset, like Flutter's `defaultComputeDistanceToHighestActualBaseline`.
    pub fn default_distance_to_highest_actual_baseline(&self, baseline: TextBaseline) -> Option<f64> {
        self.children()
            .filter_map(|c| Some(self.child_baseline(c, baseline)? + self.child_offset(c).dy))
            .reduce(f64::min)
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }
}

/// The baseline of `id` in its own coordinates, if it is laid out and has
/// one.
pub(crate) fn baseline_of(tree: &RenderTree, id: RenderId, baseline: TextBaseline) -> Option<f64> {
    let node = tree.tree.get(id)?;
    if node.needs_layout || node.constraints.is_none() {
        return None;
    }
    node.object
        .as_deref()?
        .compute_distance_to_actual_baseline(&BaselineCtx { tree, id }, baseline)
}

impl RenderTree {
    /// The distance from the top of `id` to its `baseline`, like Flutter's
    /// `getDistanceToActualBaseline` (`getDistanceToBaseline` with
    /// `onlyReal: true`).
    ///
    /// Only valid after layout: `None` for a stale id, a node whose layout
    /// is dirty or was never run, or a subtree without that baseline.
    pub fn distance_to_baseline(&self, id: RenderId, baseline: TextBaseline) -> Option<f64> {
        baseline_of(self, id, baseline)
    }
}
