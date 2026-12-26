//! [`RenderIgnorePointer`] and [`RenderAbsorbPointer`].

use molt_core::{BoxConstraints, Offset, Size};
use molt_semantics::SemanticsConfiguration;

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;

/// Makes its subtree invisible to hit testing while `ignoring`, like
/// Flutter's `RenderIgnorePointer`.
///
/// While ignoring, neither the box nor anything below it is hit, so
/// positions fall through to whatever is behind it. Otherwise it is a
/// transparent pass-through. Layout and paint are unaffected: the box sizes
/// itself to its child, laid out with the incoming constraints, or to the
/// smallest allowed size without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderIgnorePointer {
    /// Whether hit tests skip this subtree.
    pub ignoring: bool,
}

impl RenderIgnorePointer {
    /// Creates an ignore-pointer box.
    pub const fn new(ignoring: bool) -> Self {
        Self { ignoring }
    }
}

impl RenderObject for RenderIgnorePointer {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    /// Flutter's `RenderIgnorePointer`: while ignoring, the subtree offers
    /// no actions (other than focus changes) to assistive technology
    /// either.
    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_blocking_user_actions = self.ignoring;
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if self.ignoring {
            return false;
        }
        if !ctx.size().contains(position) {
            return false;
        }
        let hit = ctx.hit_test_children(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}

/// Stops hit tests at itself while `absorbing`, like Flutter's
/// `RenderAbsorbPointer`.
///
/// While absorbing, any position inside the box hits the box itself and
/// nothing below it, and nothing behind it either, since the hit stops the
/// search. Otherwise it is a transparent pass-through. Layout and paint are
/// unaffected: the box sizes itself to its child, laid out with the incoming
/// constraints, or to the smallest allowed size without one.
///
/// Flutter's absorbing box reports the hit without adding itself to the
/// result. Here it adds itself, so the hit path names the node that
/// absorbed the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderAbsorbPointer {
    /// Whether hit tests stop at this box.
    pub absorbing: bool,
}

impl RenderAbsorbPointer {
    /// Creates an absorb-pointer box.
    pub const fn new(absorbing: bool) -> Self {
        Self { absorbing }
    }
}

impl RenderObject for RenderAbsorbPointer {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    /// Flutter's `RenderAbsorbPointer`: while absorbing, the subtree offers
    /// no actions (other than focus changes) to assistive technology
    /// either.
    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_blocking_user_actions = self.absorbing;
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let hit = self.absorbing || ctx.hit_test_children(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Probe, Stack, counter, fill};
    use crate::{RenderId, RenderTree};
    use molt_core::{Color, Rect};

    /// A stack with an opaque `below` probe and, on top, `object` around an
    /// opaque `inner` probe. Both probes are 20 x 20.
    fn stacked(object: impl RenderObject) -> (RenderTree, [RenderId; 4]) {
        let mut t = RenderTree::new();
        let stack = t.insert(Stack);
        let below = t.insert(Probe::new(Size::new(20.0, 20.0), Color::RED, counter()));
        let o = t.insert(object);
        let inner = t.insert(Probe::new(Size::new(20.0, 20.0), Color::BLUE, counter()));
        t.append_child(stack, below).unwrap();
        t.append_child(stack, o).unwrap();
        t.append_child(o, inner).unwrap();
        t.layout(stack, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        (t, [stack, below, o, inner])
    }

    #[test]
    fn layout_and_paint_pass_through() {
        for object in [
            Box::new(RenderIgnorePointer::new(true)) as Box<dyn RenderObject>,
            Box::new(RenderAbsorbPointer::new(true)),
        ] {
            let mut t = RenderTree::new();
            let o = t.insert_boxed(object);
            let c = t.insert(Probe::new(Size::new(30.0, 20.0), Color::RED, counter()));
            t.append_child(o, c).unwrap();
            let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
            assert_eq!(t.layout(o, loose), Ok(Size::new(30.0, 20.0)));
            assert_eq!(t.constraints(c), Some(loose));
            assert_eq!(
                t.paint(o).unwrap().ops(),
                &[fill(Rect::from_ltwh(0.0, 0.0, 30.0, 20.0), Color::RED)]
            );
            t.detach(c).unwrap();
            assert_eq!(
                t.layout(o, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
                Ok(Size::new(5.0, 7.0))
            );
        }
    }

    #[test]
    fn ignoring_lets_hits_fall_through() {
        let p = Offset::new(5.0, 5.0);
        let (mut t, [stack, below, o, inner]) = stacked(RenderIgnorePointer::new(true));
        assert_eq!(t.hit_test(stack, p).path(), [below, stack]);
        assert!(t.hit_test(o, p).is_empty());

        t.update::<RenderIgnorePointer>(o, |r| r.ignoring = false);
        t.flush_layout().unwrap();
        assert_eq!(t.hit_test(stack, p).path(), [inner, o, stack]);
        assert!(t.hit_test(stack, Offset::new(25.0, 5.0)).is_empty());
    }

    #[test]
    fn absorbing_stops_hits_at_itself() {
        let p = Offset::new(5.0, 5.0);
        let (mut t, [stack, _below, o, inner]) = stacked(RenderAbsorbPointer::new(true));
        let hit = t.hit_test(stack, p);
        assert_eq!(hit.path(), [o, stack], "neither the child nor the box behind");
        assert_eq!(hit.entries[0].local_position, p);
        assert!(t.hit_test(stack, Offset::new(25.0, 5.0)).is_empty(), "outside");

        t.update::<RenderAbsorbPointer>(o, |r| r.absorbing = false);
        t.flush_layout().unwrap();
        assert_eq!(t.hit_test(stack, p).path(), [inner, o, stack]);
    }

    #[test]
    fn absorbing_without_a_child_still_absorbs() {
        let mut t = RenderTree::new();
        let o = t.insert(RenderAbsorbPointer::new(true));
        t.layout(o, BoxConstraints::tight(Size::new(10.0, 10.0))).unwrap();
        assert_eq!(t.hit_test(o, Offset::new(1.0, 1.0)).path(), [o]);
        t.update::<RenderAbsorbPointer>(o, |r| r.absorbing = false);
        t.flush_layout().unwrap();
        assert!(t.hit_test(o, Offset::new(1.0, 1.0)).is_empty());
    }
}
