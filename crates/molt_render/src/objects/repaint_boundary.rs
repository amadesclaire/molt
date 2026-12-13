//! [`RenderRepaintBoundary`].

use molt_core::{BoxConstraints, Size};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::objects::proxy::{self, proxy_layout};

/// Isolates the painting of its child, like Flutter's
/// `RenderRepaintBoundary`.
///
/// Layout, paint and hit testing pass straight through to the child. The
/// difference is that it records its own display list, which its parent
/// embeds and reuses until something inside the boundary needs paint, and
/// changes inside it do not re-run `paint` on anything outside it beyond
/// the non-boundary nodes on the way up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderRepaintBoundary;

impl RenderRepaintBoundary {
    /// Creates a repaint boundary.
    pub const fn new() -> Self {
        Self
    }
}

impl RenderObject for RenderRepaintBoundary {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    fn is_repaint_boundary(&self) -> bool {
        true
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy::proxy_dry_layout(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RenderTree;
    use crate::test_support::{Fixed, counter};
    use molt_core::Offset;
    use molt_paint::{DisplayList, DrawOp};

    #[test]
    fn passes_layout_through_and_is_a_boundary() {
        let mut t = RenderTree::new();
        let rb = t.insert(RenderRepaintBoundary::new());
        assert!(
            t.object::<RenderRepaintBoundary>(rb)
                .unwrap()
                .is_repaint_boundary()
        );
        let c = t.insert(Fixed::new(Size::new(12.0, 9.0), counter()));
        t.append_child(rb, c).unwrap();
        let loose = BoxConstraints::loose(Size::new(50.0, 50.0));
        assert_eq!(t.layout(rb, loose), Ok(Size::new(12.0, 9.0)));
        assert_eq!(t.constraints(c), Some(loose));
        assert_eq!(t.offset(c), Some(Offset::ZERO));
        let lone = t.insert(RenderRepaintBoundary);
        assert_eq!(t.layout(lone, loose), Ok(Size::ZERO));
        // Painted as the root of a recording, its content is inline; under
        // a parent at offset zero it is one nested list.
        assert_eq!(t.paint(lone), Ok(DisplayList::new()));
        let parent = t.insert(RenderRepaintBoundary::new());
        t.append_child(parent, lone).unwrap();
        t.layout(parent, loose).unwrap();
        assert_eq!(
            t.paint(parent).unwrap().ops(),
            &[DrawOp::DrawDisplayList(std::sync::Arc::new(DisplayList::new()))]
        );
    }
}
