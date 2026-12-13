//! Hit testing: [`RenderTree::hit_test`], [`HitTestCtx`] and
//! [`HitTestResult`].
//!
//! Positions go down in each node's local coordinates. A node that is hit
//! appends itself after its hit descendants, so the result runs from the
//! deepest target up to the node the test started at.
//!
//! # Transforms
//!
//! Every entry also gets the transform from the coordinates the test
//! started in (the root's) to the node's own, like Flutter's
//! `HitTestEntry.transform`, read with [`HitTestResult::transform`]. It is
//! accumulated during the walk: [`HitTestCtx::hit_test_child`] treats the
//! step from a node to its child as the translation between the two
//! positions (exact for offsets, scroll offsets and translations), and
//! [`HitTestCtx::hit_test_child_with_paint_transform`] takes the full
//! transform, which the built-in transforming objects use.

use molt_core::{Affine, Offset, Size};

use crate::sliver::{SliverConstraints, SliverGeometry};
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
    /// The global-to-local transform of each entry, by index. Shorter than
    /// `entries` only if entries were pushed from outside.
    transforms: Vec<Affine>,
}

impl HitTestResult {
    /// An empty result.
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            transforms: Vec::new(),
        }
    }

    /// The transform from the coordinates the test started in to the
    /// coordinates of entry `index`, accumulated during the walk, like
    /// Flutter's `HitTestEntry.transform`. Maps the hit position to the
    /// entry's `local_position`. `None` for an index out of range, or an
    /// entry pushed onto `entries` from outside the hit test.
    pub fn transform(&self, index: usize) -> Option<Affine> {
        self.transforms.get(index).copied()
    }

    /// The global-to-local transform recorded for the first entry of `id`.
    pub fn transform_of(&self, id: RenderId) -> Option<Affine> {
        let index = self.entries.iter().position(|e| e.id == id)?;
        self.transform(index)
    }

    /// The entries with their global-to-local transforms, deepest first.
    /// Entries pushed from outside get the identity.
    pub fn entries_with_transforms(&self) -> impl Iterator<Item = (HitTestEntry, Affine)> + '_ {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, e)| (*e, self.transform(i).unwrap_or(Affine::IDENTITY)))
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
    /// The position this node was tested at, physical for a sliver.
    position: Offset,
    /// Maps the test's starting coordinates to this node's.
    transform: Affine,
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

    /// The whole tree.
    pub fn tree(&self) -> &'a RenderTree {
        self.tree
    }

    /// The transform from the coordinates the test started in to this
    /// node's, as accumulated so far.
    pub fn transform(&self) -> Affine {
        self.transform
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

    /// Hit tests `child` at `position`, given in the child's coordinates.
    /// Returns whether it was hit. False, testing nothing, if `child` is not
    /// a live direct child.
    ///
    /// For a sliver child `position` is physical, relative to the top-left
    /// corner of the region it paints, and the tree converts it to main and
    /// cross axis positions for [`RenderObject::hit_test_sliver`](crate::RenderObject::hit_test_sliver).
    ///
    /// The child's entry transform is this node's followed by the
    /// translation from this node's position to `position`. For a child
    /// painted through a scale, rotation or skew use
    /// [`hit_test_child_with_paint_transform`](Self::hit_test_child_with_paint_transform).
    pub fn hit_test_child(&mut self, child: RenderId, position: Offset) -> bool {
        if !self.is_child(child) {
            return false;
        }
        let transform = Affine::translate(position - self.position) * self.transform;
        hit_test_node(self.tree, self.session, child, position, transform)
    }

    /// Hit tests `child` painted with `paint_transform` (from the child's
    /// coordinates to this node's, child offset included), at `position` in
    /// this node's coordinates, like Flutter's
    /// `BoxHitTestResult.addWithPaintTransform`. The position is mapped
    /// through the inverse, and so is the entry transform. False, testing
    /// nothing, when the transform cannot be inverted or `child` is not a
    /// live direct child.
    pub fn hit_test_child_with_paint_transform(
        &mut self,
        child: RenderId,
        paint_transform: Affine,
        position: Offset,
    ) -> bool {
        if !self.is_child(child) {
            return false;
        }
        let Some(inverse) = invertible(paint_transform) else {
            return false;
        };
        let local = inverse.transform_point(position);
        let transform = inverse * Affine::translate(position - self.position) * self.transform;
        hit_test_node(self.tree, self.session, child, local, transform)
    }

    /// Hit tests the children front to back, each painted with `transform`
    /// (from this node's content coordinates to its own) times the
    /// translation by its offset. Stops at the first hit. See
    /// [`hit_test_child_with_paint_transform`](Self::hit_test_child_with_paint_transform).
    pub fn hit_test_children_with_paint_transform(&mut self, transform: Affine, position: Offset) -> bool {
        for child in self.children().rev() {
            let child_offset = self.child_offset(child);
            if self.hit_test_child_with_paint_transform(
                child,
                transform * Affine::translate(child_offset),
                position,
            ) {
                return true;
            }
        }
        false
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
    ///
    /// The entry's transform is this node's accumulated one, adjusted by
    /// the translation from the position the node was tested at to
    /// `local_position` (zero in the usual case where they are equal).
    pub fn add_self(&mut self, local_position: Offset) {
        let transform = Affine::translate(local_position - self.position) * self.transform;
        self.session.result.entries.push(HitTestEntry {
            id: self.id,
            local_position,
        });
        self.session.result.transforms.push(transform);
    }

    /// The service of type `T` stored on the tree, if any. See
    /// [`RenderTree::insert_service`].
    pub fn service<T: std::any::Any>(&self) -> Option<&'a T> {
        self.tree.services.get()
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }
}

/// `transform`'s inverse, if it has a finite, non-zero determinant.
fn invertible(transform: Affine) -> Option<Affine> {
    let det = transform.determinant();
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    transform.inverse()
}

/// Runs `id`'s `hit_test`, or flags the pass as stale if it needs layout.
fn hit_test_node(
    tree: &RenderTree,
    session: &mut HitTestSession,
    id: RenderId,
    position: Offset,
    transform: Affine,
) -> bool {
    let Some(node) = tree.tree.get(id) else {
        return false;
    };
    if node.needs_layout || !node.has_layout() {
        session.stale = true;
        return false;
    }
    let Some(object) = node.object.as_deref() else {
        return false;
    };
    let mut ctx = HitTestCtx {
        tree,
        session,
        id,
        position,
        transform,
    };
    match node.sliver_constraints {
        Some(constraints) => {
            let (main, cross) = constraints.sliver_position(node.sliver_geometry.paint_extent, position);
            object.hit_test_sliver(&mut ctx, main, cross)
        }
        None => object.hit_test(&mut ctx, position),
    }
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
        hit_test_node(self, &mut session, root, position, Affine::IDENTITY);
        if session.stale {
            HitTestResult::new()
        } else {
            session.result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Column, Probe, Stack, counter};
    use crate::{
        LayoutCtx, RenderColoredBox, RenderConstrainedBox, RenderObject, RenderPadding, RenderRepaintBoundary,
    };
    use molt_core::{BoxConstraints, Color, EdgeInsets};

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));

    fn entry(id: RenderId, x: f64, y: f64) -> HitTestEntry {
        HitTestEntry {
            id,
            local_position: Offset::new(x, y),
        }
    }

    fn probe(t: &mut RenderTree, w: f64, h: f64) -> RenderId {
        t.insert(Probe::new(Size::new(w, h), Color::RED, counter()))
    }

    /// `root` colored box > `pad` padding(10) > `inner` colored box, 100 x 100.
    fn nested() -> (RenderTree, [RenderId; 3]) {
        let mut t = RenderTree::new();
        let root = t.insert(RenderColoredBox::new(Color::RED));
        let pad = t.insert(RenderPadding::new(EdgeInsets::all(10.0)));
        let inner = t.insert(RenderColoredBox::new(Color::BLUE));
        t.append_child(root, pad).unwrap();
        t.append_child(pad, inner).unwrap();
        t.layout(root, BoxConstraints::tight(Size::new(100.0, 100.0)))
            .unwrap();
        (t, [root, pad, inner])
    }

    #[test]
    fn nested_hit_gives_the_full_path_deepest_first() {
        let (t, [root, pad, inner]) = nested();
        let hit = t.hit_test(root, Offset::new(50.0, 40.0));
        assert_eq!(
            hit.entries,
            [
                entry(inner, 40.0, 30.0),
                entry(pad, 50.0, 40.0),
                entry(root, 50.0, 40.0)
            ]
        );
        assert_eq!(hit.path(), [inner, pad, root]);
        assert_eq!(hit.target(), Some(inner));
        assert!(!hit.is_empty());
        assert!(hit.contains(pad));
        // Edges: top-left inclusive, bottom-right exclusive.
        assert_eq!(t.hit_test(root, Offset::new(10.0, 10.0)).target(), Some(inner));
        assert_eq!(t.hit_test(root, Offset::new(90.0, 50.0)).path(), [root]);
        // Starting from a subtree uses its local coordinates.
        assert_eq!(
            t.hit_test(pad, Offset::new(15.0, 15.0)).entries,
            [entry(inner, 5.0, 5.0), entry(pad, 15.0, 15.0)]
        );
    }

    #[test]
    fn padding_area_hits_the_outer_box_only() {
        let (t, [root, pad, inner]) = nested();
        let hit = t.hit_test(root, Offset::new(5.0, 50.0));
        assert_eq!(hit.entries, [entry(root, 5.0, 50.0)]);
        assert!(!hit.contains(pad) && !hit.contains(inner));
    }

    #[test]
    fn outside_the_root_is_empty() {
        let (t, [root, ..]) = nested();
        for p in [
            Offset::new(-0.1, 50.0),
            Offset::new(50.0, -1.0),
            Offset::new(100.0, 50.0),
            Offset::new(50.0, 100.0),
            Offset::new(500.0, 500.0),
        ] {
            let hit = t.hit_test(root, p);
            assert!(hit.is_empty(), "{p:?}");
            assert_eq!(hit.target(), None);
            assert_eq!(hit, HitTestResult::new());
        }
    }

    #[test]
    fn overlapping_siblings_hit_the_top_one_only() {
        let mut t = RenderTree::new();
        let stack = t.insert(Stack);
        let below = probe(&mut t, 50.0, 50.0);
        let above = probe(&mut t, 30.0, 30.0);
        t.append_child(stack, below).unwrap();
        t.append_child(stack, above).unwrap();
        t.layout(stack, LOOSE_100).unwrap();

        let hit = t.hit_test(stack, Offset::new(10.0, 10.0));
        assert_eq!(hit.entries, [entry(above, 10.0, 10.0), entry(stack, 10.0, 10.0)]);
        assert!(!hit.contains(below));
        // Where only the lower one is, it is hit.
        assert_eq!(t.hit_test(stack, Offset::new(40.0, 40.0)).path(), [below, stack]);
        // Swapping the order swaps the winner.
        t.move_child_after(below, Some(above)).unwrap();
        t.flush_layout().unwrap();
        assert_eq!(t.hit_test(stack, Offset::new(10.0, 10.0)).path(), [below, stack]);
    }

    #[test]
    fn transparent_nodes_are_not_in_the_path() {
        let mut t = RenderTree::new();
        let root = t.insert(RenderColoredBox::new(Color::RED));
        let stack = t.insert(Stack);
        let glass = t.insert(Probe::new(Size::new(50.0, 50.0), Color::RED, counter()).transparent());
        t.append_child(root, stack).unwrap();
        t.append_child(stack, glass).unwrap();
        t.layout(root, LOOSE_100).unwrap();
        assert_eq!(t.hit_test(root, Offset::new(10.0, 10.0)).path(), [root]);
        assert!(t.hit_test(stack, Offset::new(10.0, 10.0)).is_empty());

        // A column is transparent between and beside its children.
        let col = t.insert(Column::new(counter()));
        let a = probe(&mut t, 10.0, 10.0);
        let b = probe(&mut t, 20.0, 10.0);
        t.append_child(col, a).unwrap();
        t.append_child(col, b).unwrap();
        t.layout(col, LOOSE_100).unwrap();
        assert!(t.hit_test(col, Offset::new(15.0, 5.0)).is_empty());
        assert_eq!(
            t.hit_test(col, Offset::new(15.0, 15.0)).entries,
            [entry(b, 15.0, 5.0), entry(col, 15.0, 15.0)]
        );
    }

    #[test]
    fn constrained_box_and_repaint_boundary_pass_through() {
        let mut t = RenderTree::new();
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            40.0, 40.0,
        ))));
        let rb = t.insert(RenderRepaintBoundary::new());
        let leaf = probe(&mut t, 1.0, 1.0);
        t.append_child(cb, rb).unwrap();
        t.append_child(rb, leaf).unwrap();
        t.layout(cb, LOOSE_100).unwrap();
        assert_eq!(t.hit_test(cb, Offset::new(39.0, 1.0)).path(), [leaf, rb, cb]);
        // Childless, both are transparent.
        let lone = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            40.0, 40.0,
        ))));
        t.layout(lone, LOOSE_100).unwrap();
        assert!(t.hit_test(lone, Offset::new(1.0, 1.0)).is_empty());
    }

    #[test]
    fn stale_root_and_dirty_layout_give_empty_results() {
        let (mut t, [root, pad, inner]) = nested();
        let p = Offset::new(50.0, 50.0);
        let gone = probe(&mut t, 1.0, 1.0);
        t.remove_subtree(gone).unwrap();
        assert!(t.hit_test(gone, p).is_empty());

        // Never laid out.
        let fresh = probe(&mut t, 10.0, 10.0);
        assert!(t.hit_test(fresh, Offset::new(1.0, 1.0)).is_empty());

        // Dirty after an update, clean after the flush.
        t.update::<RenderPadding>(pad, |p| p.padding = EdgeInsets::all(20.0));
        assert!(t.hit_test(root, p).is_empty());
        t.flush_layout().unwrap();
        assert_eq!(t.hit_test(root, p).entries[0], entry(inner, 30.0, 30.0));

        // A dirty node deep inside, behind a clean relayout boundary.
        assert!(t.is_relayout_boundary(inner));
        t.mark_needs_layout(inner);
        assert!(!t.needs_layout(root));
        assert!(t.hit_test(root, p).is_empty());
        t.flush_layout().unwrap();
        assert_eq!(t.hit_test(root, p).path(), [inner, pad, root]);
    }

    #[test]
    fn ctx_methods_and_overrides() {
        /// Shifts hit positions by `shift` before testing its children, like
        /// a translation transform would, and never hits itself.
        #[derive(Debug)]
        struct Shifter {
            shift: Offset,
            foreign: RenderId,
        }
        impl RenderObject for Shifter {
            fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
                let mut x = 0.0;
                for child in ctx.children() {
                    ctx.layout_child(child, constraints.loosen());
                    ctx.position_child(child, Offset::new(x, 0.0));
                    x += 10.0;
                }
                constraints.constrain(Size::new(60.0, 60.0))
            }
            fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
                let kids: Vec<RenderId> = ctx.children().collect();
                assert_eq!(kids.len(), 2);
                assert_eq!(ctx.size(), Size::new(60.0, 60.0));
                assert_eq!(ctx.child_offset(kids[1]), Offset::new(10.0, 0.0));
                assert_eq!(ctx.child_size(kids[1]), Size::new(5.0, 5.0));
                let f = self.foreign;
                assert_eq!(ctx.child_offset(f), Offset::ZERO);
                assert_eq!(ctx.child_size(f), Size::ZERO);
                assert!(!ctx.hit_test_child(f, Offset::ZERO), "foreign ids are never hit");
                let id = ctx.id();
                assert!(!ctx.hit_test_child(id, position), "nor is the node itself");
                let hit = ctx.hit_test_children(position - self.shift);
                if hit {
                    ctx.add_self(position);
                }
                hit
            }
        }
        let mut t = RenderTree::new();
        let foreign = probe(&mut t, 1.0, 1.0);
        t.layout(foreign, LOOSE_100).unwrap();
        let s = t.insert(Shifter {
            shift: Offset::new(100.0, 100.0),
            foreign,
        });
        let a = probe(&mut t, 5.0, 5.0);
        let b = probe(&mut t, 5.0, 5.0);
        t.append_child(s, a).unwrap();
        t.append_child(s, b).unwrap();
        t.layout(s, LOOSE_100).unwrap();
        // Outside its own size, but the override does not check.
        assert_eq!(
            t.hit_test(s, Offset::new(112.0, 101.0)).entries,
            [entry(b, 2.0, 1.0), entry(s, 112.0, 101.0)]
        );
        assert!(t.hit_test(s, Offset::new(12.0, 1.0)).is_empty());
    }
}
