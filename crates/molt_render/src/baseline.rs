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

#[cfg(test)]
mod tests {
    use molt_core::{BoxConstraints, Color, EdgeInsets};

    use super::*;
    use crate::test_support::TextLike;
    use crate::{
        LayoutCtx, RenderColoredBox, RenderConstrainedBox, RenderObject, RenderPadding, RenderRepaintBoundary,
    };

    use TextBaseline::{Alphabetic, Ideographic};

    #[test]
    fn nested_padding_and_proxies_add_offsets() {
        let mut t = RenderTree::new();
        let outer = t.insert(RenderPadding::new(EdgeInsets::ltrb(0.0, 3.0, 0.0, 0.0)));
        let colored = t.insert(RenderColoredBox::new(Color::RED));
        let inner = t.insert(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)));
        let boundary = t.insert(RenderRepaintBoundary::new());
        let constrained = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            20.0, 20.0,
        ))));
        let leaf = t.insert(TextLike::new(10.0, 1.0, 5.0).with_baseline(7.0));
        for (parent, child) in [
            (outer, colored),
            (colored, inner),
            (inner, boundary),
            (boundary, constrained),
            (constrained, leaf),
        ] {
            t.append_child(parent, child).unwrap();
        }
        assert_eq!(t.distance_to_baseline(outer, Alphabetic), None, "never laid out");
        t.layout(outer, BoxConstraints::UNBOUNDED).unwrap();
        assert_eq!(t.distance_to_baseline(leaf, Alphabetic), Some(7.0));
        assert_eq!(t.distance_to_baseline(constrained, Alphabetic), Some(7.0));
        assert_eq!(t.distance_to_baseline(inner, Ideographic), Some(9.0));
        assert_eq!(t.distance_to_baseline(outer, Alphabetic), Some(12.0));

        // A dirty node has no valid baseline until it is laid out again.
        t.update::<RenderPadding>(inner, |p| p.padding = EdgeInsets::ltrb(0.0, 10.0, 0.0, 0.0));
        assert_eq!(t.distance_to_baseline(outer, Alphabetic), None);
        t.flush_layout().unwrap();
        assert_eq!(t.distance_to_baseline(outer, Alphabetic), Some(20.0));

        // A leaf without a baseline gives none all the way up.
        t.update::<TextLike>(leaf, |l| l.baseline = None);
        t.flush_layout().unwrap();
        assert_eq!(t.distance_to_baseline(outer, Alphabetic), None);

        let dead = t.insert(RenderColoredBox::new(Color::RED));
        t.remove_subtree(dead).unwrap();
        assert_eq!(t.distance_to_baseline(dead, Alphabetic), None);
    }

    /// What [`Reader`] saw.
    #[derive(Debug, Default, PartialEq)]
    struct Seen(Vec<Option<f64>>);

    /// Lays out each child at the `f64` offset in its parent data, records
    /// each child's baseline in the [`Seen`] service right after laying it
    /// out, and reports the first or the highest baseline.
    #[derive(Debug)]
    struct Reader {
        highest: bool,
    }

    impl RenderObject for Reader {
        fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
            for child in ctx.children() {
                ctx.layout_child(child, constraints.loosen());
                let dy = ctx.child_parent_data::<f64>(child).copied().unwrap_or(0.0);
                ctx.position_child(child, Offset::new(0.0, dy));
                let seen = ctx.child_baseline(child, Alphabetic);
                if let Some(s) = ctx.service_mut::<Seen>() {
                    s.0.push(seen);
                }
            }
            constraints.smallest()
        }

        fn compute_distance_to_actual_baseline(
            &self,
            ctx: &BaselineCtx<'_>,
            baseline: TextBaseline,
        ) -> Option<f64> {
            if self.highest {
                ctx.default_distance_to_highest_actual_baseline(baseline)
            } else {
                ctx.default_distance_to_first_actual_baseline(baseline)
            }
        }
    }

    #[test]
    fn layout_reads_baselines_and_default_helpers_combine_them() {
        let mut t = RenderTree::new();
        t.insert_service(Seen::default());
        let reader = t.insert(Reader { highest: false });
        let a = t.insert(TextLike::new(1.0, 1.0, 1.0).with_baseline(7.0));
        let b = t.insert(TextLike::new(1.0, 1.0, 1.0));
        let c = t.insert(TextLike::new(1.0, 1.0, 1.0).with_baseline(2.0));
        for (child, dy) in [(a, 10.0), (b, 0.0), (c, 5.0)] {
            t.append_child(reader, child).unwrap();
            t.set_parent_data(child, dy);
        }
        t.layout(reader, BoxConstraints::UNBOUNDED).unwrap();
        assert_eq!(t.service::<Seen>(), Some(&Seen(vec![Some(7.0), None, Some(2.0)])));
        assert_eq!(
            t.distance_to_baseline(reader, Alphabetic),
            Some(17.0),
            "first: a at 10"
        );
        t.update::<Reader>(reader, |r| r.highest = true);
        t.flush_layout().unwrap();
        assert_eq!(
            t.distance_to_baseline(reader, Alphabetic),
            Some(7.0),
            "highest: c at 5"
        );

        // No child has one.
        let empty = t.insert(Reader { highest: true });
        t.layout(empty, BoxConstraints::UNBOUNDED).unwrap();
        assert_eq!(t.distance_to_baseline(empty, Alphabetic), None);
    }

    #[test]
    fn baseline_ctx_getters() {
        #[derive(Debug)]
        struct Checker {
            foreign: RenderId,
        }
        impl RenderObject for Checker {
            fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, c: BoxConstraints) -> Size {
                for child in ctx.children() {
                    ctx.layout_child(child, c.loosen());
                    ctx.position_child(child, Offset::new(1.0, 2.0));
                }
                Size::new(30.0, 30.0)
            }
            fn compute_distance_to_actual_baseline(
                &self,
                ctx: &BaselineCtx<'_>,
                b: TextBaseline,
            ) -> Option<f64> {
                let f = self.foreign;
                assert_eq!(ctx.size(), Size::new(30.0, 30.0));
                assert_eq!(ctx.child_baseline(f, b), None);
                assert_eq!(ctx.child_size(f), Size::ZERO);
                assert_eq!(ctx.child_offset(f), Offset::ZERO);
                assert_eq!(ctx.child_parent_data::<u8>(f), None);
                assert_eq!(ctx.next_sibling(f), None);
                assert_eq!(ctx.prev_sibling(f), None);
                let first = ctx.child()?;
                assert_eq!(ctx.first_child(), Some(first));
                assert_eq!(ctx.last_child(), ctx.children().last());
                assert_eq!(ctx.child_count(), 2);
                assert_eq!(ctx.next_sibling(first), ctx.last_child());
                assert_eq!(ctx.prev_sibling(first), None);
                assert_eq!(ctx.child_parent_data::<u8>(first), Some(&9));
                assert_eq!(ctx.service::<u8>(), Some(&1));
                assert_eq!(ctx.child_offset(first), Offset::new(1.0, 2.0));
                assert_eq!(ctx.child_size(first), Size::new(4.0, 3.0));
                assert_ne!(ctx.id(), f);
                ctx.child_baseline(first, b)
            }
        }
        let mut t = RenderTree::new();
        t.insert_service(1_u8);
        let foreign = t.insert(TextLike::new(1.0, 1.0, 1.0).with_baseline(1.0));
        t.layout(foreign, BoxConstraints::UNBOUNDED).unwrap();
        let checker = t.insert(Checker { foreign });
        let a = t.insert(TextLike::new(2.0, 2.0, 3.0).with_baseline(2.5));
        let b = t.insert(TextLike::new(1.0, 1.0, 1.0));
        t.append_child(checker, a).unwrap();
        t.append_child(checker, b).unwrap();
        t.set_parent_data(a, 9_u8);
        t.layout(checker, BoxConstraints::UNBOUNDED).unwrap();
        assert_eq!(t.distance_to_baseline(checker, Alphabetic), Some(2.5));
    }
}
