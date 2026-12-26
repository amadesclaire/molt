//! Services: a typed map on the [`RenderTree`](crate::RenderTree) for things
//! render objects need that do not belong to one node, such as the font
//! collection.
//!
//! This replaces the global singletons and shared handles Flutter uses. Each
//! type has at most one value, keyed by its [`TypeId`].
//!
//! During an intrinsic size or dry layout pass the map is moved out of the
//! tree into the pass, so objects can reach a service mutably while the tree
//! itself is only borrowed shared. It is put back when the pass ends.

use std::any::{Any, TypeId};
use std::collections::HashMap;

/// The typed service map. One value per type.
#[derive(Debug, Default)]
pub(crate) struct Services {
    map: HashMap<TypeId, Box<dyn Any>>,
}

impl Services {
    /// Stores `value`, returning the previous value of the same type.
    pub(crate) fn insert<T: Any>(&mut self, value: T) -> Option<T> {
        self.map
            .insert(TypeId::of::<T>(), Box::new(value))
            .and_then(|old| old.downcast::<T>().ok())
            .map(|old| *old)
    }

    /// The value of type `T`, if any.
    pub(crate) fn get<T: Any>(&self) -> Option<&T> {
        self.map.get(&TypeId::of::<T>())?.downcast_ref::<T>()
    }

    /// The value of type `T`, mutably, if any.
    pub(crate) fn get_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.map.get_mut(&TypeId::of::<T>())?.downcast_mut::<T>()
    }

    /// Takes the value of type `T` out of the map.
    pub(crate) fn remove<T: Any>(&mut self) -> Option<T> {
        self.map
            .remove(&TypeId::of::<T>())
            .and_then(|old| old.downcast::<T>().ok())
            .map(|old| *old)
    }

    /// How many services are stored.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}

#[cfg(test)]
mod tests {
    use molt_core::{BoxConstraints, Offset, Size};

    use crate::test_support::TextLike;
    use crate::{HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, RenderTree};

    /// A counter service.
    #[derive(Debug, Default, PartialEq)]
    struct Tally(usize);

    #[test]
    fn insert_replace_remove() {
        let mut t = RenderTree::new();
        assert_eq!(t.service::<Tally>(), None);
        assert_eq!(t.insert_service(Tally(1)), None);
        assert_eq!(
            t.insert_service(Tally(2)),
            Some(Tally(1)),
            "replacing returns the old one"
        );
        assert_eq!(t.service::<Tally>(), Some(&Tally(2)));
        if let Some(tally) = t.service_mut::<Tally>() {
            tally.0 += 1;
        }
        assert_eq!(t.service::<Tally>(), Some(&Tally(3)));
        assert_eq!(t.remove_service::<Tally>(), Some(Tally(3)));
        assert_eq!(t.remove_service::<Tally>(), None);
        assert_eq!(t.service::<Tally>(), None);
        assert_eq!(t.services.len(), 0);
    }

    #[test]
    fn services_are_keyed_by_exact_type() {
        let mut t = RenderTree::new();
        t.insert_service(7_u32);
        t.insert_service("name");
        assert_eq!(t.service::<u64>(), None);
        assert_eq!(t.service::<i32>(), None);
        assert!(t.service_mut::<u64>().is_none());
        assert_eq!(t.remove_service::<u64>(), None);
        assert_eq!(t.service::<u32>(), Some(&7));
        assert_eq!(t.service::<&str>(), Some(&"name"));
        assert_eq!(t.services.len(), 2);
    }

    /// Counts its layouts (1 each) and intrinsic computations (10 each) in
    /// the [`Tally`] service, asks its children for their min intrinsic
    /// width during layout, checks the service from paint and hit testing,
    /// and asks `stale` for its intrinsic sizes.
    #[derive(Debug)]
    struct Counting {
        stale: Option<RenderId>,
    }

    impl RenderObject for Counting {
        fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
            if let Some(tally) = ctx.service_mut::<Tally>() {
                tally.0 += 1;
            }
            assert!(ctx.service::<Tally>().is_some());
            for child in ctx.children() {
                assert_eq!(ctx.child_min_intrinsic_width(child, 1.0), 1.0);
                ctx.layout_child(child, constraints.loosen());
            }
            constraints.smallest()
        }

        fn paint(&self, ctx: &mut PaintCtx<'_>, _offset: Offset) {
            assert!(ctx.service::<Tally>().is_some());
        }

        fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
            assert!(ctx.service::<Tally>().is_some());
            ctx.add_self(position);
            true
        }

        fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
            if let Some(stale) = self.stale {
                assert_eq!(ctx.child_min_intrinsic_width(stale, height), 0.0);
                assert_eq!(ctx.child_dry_layout(stale, BoxConstraints::UNBOUNDED), Size::ZERO);
            }
            let Some(tally) = ctx.service_mut::<Tally>() else {
                return -1.0;
            };
            tally.0 += 10;
            let mut sum = 0.0;
            for child in ctx.children() {
                sum += ctx.child_min_intrinsic_width(child, height);
            }
            sum + 1.0
        }
    }

    #[test]
    fn reachable_from_every_context() {
        let mut t = RenderTree::new();
        t.insert_service(Tally(0));
        let root = t.insert(Counting { stale: None });
        let child = t.insert(Counting { stale: None });
        t.append_child(root, child).unwrap();
        t.layout(root, BoxConstraints::tight(Size::new(10.0, 10.0)))
            .unwrap();
        assert_eq!(
            t.service::<Tally>(),
            Some(&Tally(12)),
            "two layouts and the child's intrinsic width asked from layout"
        );
        t.paint(root).unwrap();
        assert_eq!(t.hit_test(root, Offset::new(1.0, 1.0)).path(), [root]);

        // Intrinsics reach the service mutably, and it is back afterwards.
        assert_eq!(t.min_intrinsic_width(root, 5.0), 2.0);
        assert_eq!(t.service::<Tally>(), Some(&Tally(32)));
        // Cached: no more counting.
        assert_eq!(t.min_intrinsic_width(root, 5.0), 2.0);
        assert_eq!(
            t.min_intrinsic_width(child, 1.0),
            1.0,
            "cached from the layout pass"
        );
        assert_eq!(t.service::<Tally>(), Some(&Tally(32)));
        assert_eq!(t.services.len(), 1);
    }

    #[test]
    fn restored_after_passes_that_visit_stale_ids() {
        let mut t = RenderTree::new();
        t.insert_service(Tally(0));
        t.insert_service(1.5_f64);
        let dead = t.insert(TextLike::new(1.0, 1.0, 1.0));
        t.remove_subtree(dead).unwrap();

        assert_eq!(t.min_intrinsic_width(dead, 1.0), 0.0);
        assert_eq!(t.max_intrinsic_height(dead, 1.0), 0.0);
        assert_eq!(t.dry_layout(dead, BoxConstraints::UNBOUNDED), Size::ZERO);
        assert_eq!(t.services.len(), 2);

        let probe = t.insert(Counting { stale: Some(dead) });
        assert_eq!(t.min_intrinsic_width(probe, 1.0), 1.0);
        assert_eq!(t.service::<Tally>(), Some(&Tally(10)));
        assert_eq!(t.service::<f64>(), Some(&1.5));

        // From inside layout too.
        let reader = t.insert(Counting { stale: None });
        let inner = t.insert(Counting { stale: Some(dead) });
        t.append_child(reader, inner).unwrap();
        t.layout(reader, BoxConstraints::UNBOUNDED).unwrap();
        assert_eq!(t.service::<Tally>(), Some(&Tally(22)));
        assert_eq!(t.services.len(), 2);
    }
}
