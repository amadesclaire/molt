//! Hit testing: [`RenderTree::hit_test`], [`HitTestCtx`] and
//! [`HitTestResult`].
//!
//! Positions go down in each node's local coordinates. A node that is hit
//! appends itself after its hit descendants, so the result runs from the
//! deepest target up to the node the test started at.

use molt_core::{Offset, Size};

use crate::tree::{RenderId, RenderTree};

/// One node on a hit test path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitTestEntry {
    /// The node that was hit.
    pub id: RenderId,
    /// The hit position in that node's local coordinates.
    pub local_position: Offset,
}

/// The nodes hit by one [`RenderTree::hit_test`], deepest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HitTestResult {
    /// The hit nodes, from the deepest target up to the root of the test.
    pub entries: Vec<HitTestEntry>,
}

impl HitTestResult {
    /// An empty result.
    pub const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    /// The ids of the hit nodes, deepest first.
    pub fn path(&self) -> Vec<RenderId> {
        self.entries.iter().map(|e| e.id).collect()
    }

    /// The deepest hit node.
    pub fn target(&self) -> Option<RenderId> {
        self.entries.first().map(|e| e.id)
    }

    /// Whether nothing was hit.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `id` was hit.
    pub fn contains(&self, id: RenderId) -> bool {
        self.entries.iter().any(|e| e.id == id)
    }
}

/// State shared by every node tested in one pass.
#[derive(Debug, Default)]
struct HitTestSession {
    result: HitTestResult,
    /// Set when a node reached by the test needs layout.
    stale: bool,
}

/// What a render object sees of the tree during its `hit_test`.
///
/// It holds the tree immutably, the result being built, and the id of the
/// node being tested. Child methods return zero or false for ids that are
/// not direct children of this node.
#[derive(Debug)]
pub struct HitTestCtx<'a> {
    tree: &'a RenderTree,
    session: &'a mut HitTestSession,
    id: RenderId,
}

impl<'a> HitTestCtx<'a> {
    /// The id of the node being tested.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The size of this node from its last layout.
    pub fn size(&self) -> Size {
        self.tree.tree.get(self.id).map_or(Size::ZERO, |n| n.size)
    }

    /// The children in order. Borrows the tree, not the context.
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

    /// Hit tests `child` at `position`, given in the child's coordinates.
    /// Returns whether it was hit. False, testing nothing, if `child` is not
    /// a live direct child.
    pub fn hit_test_child(&mut self, child: RenderId, position: Offset) -> bool {
        if !self.is_child(child) {
            return false;
        }
        hit_test_node(self.tree, self.session, child, position)
    }

    /// Hit tests the children front to back: the last child first, each at
    /// `position` minus its offset. Stops at the first child that is hit and
    /// returns true, so covered siblings are not tested.
    pub fn hit_test_children(&mut self, position: Offset) -> bool {
        for child in self.children().rev() {
            let child_offset = self.child_offset(child);
            if self.hit_test_child(child, position - child_offset) {
                return true;
            }
        }
        false
    }

    /// Appends this node to the result, with `local_position` in its own
    /// coordinates.
    pub fn add_self(&mut self, local_position: Offset) {
        self.session.result.entries.push(HitTestEntry {
            id: self.id,
            local_position,
        });
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }
}

/// Runs `id`'s `hit_test`, or flags the pass as stale if it needs layout.
fn hit_test_node(tree: &RenderTree, session: &mut HitTestSession, id: RenderId, position: Offset) -> bool {
    let Some(node) = tree.tree.get(id) else {
        return false;
    };
    if node.needs_layout || node.constraints.is_none() {
        session.stale = true;
        return false;
    }
    let Some(object) = node.object.as_deref() else {
        return false;
    };
    object.hit_test(&mut HitTestCtx { tree, session, id }, position)
}

impl RenderTree {
    /// Hit tests the subtree rooted at `root` at `position`, given in
    /// `root`'s local coordinates.
    ///
    /// The result is empty when nothing is hit, when `root` is stale, and
    /// when any node the test reaches needs layout, since its geometry
    /// cannot be trusted.
    pub fn hit_test(&self, root: RenderId, position: Offset) -> HitTestResult {
        let mut session = HitTestSession::default();
        hit_test_node(self, &mut session, root, position);
        if session.stale {
            HitTestResult::new()
        } else {
            session.result
        }
    }
}
