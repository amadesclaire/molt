//! [`RenderPadding`].

use molt_core::{BoxConstraints, EdgeInsets, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::shifted_baseline;

/// Insets its child by `padding`, like Flutter's `RenderPadding`.
///
/// The child is laid out with the incoming constraints deflated by the
/// padding and positioned at the padding's top-left corner. Without a child
/// the box takes the padding's collapsed size. Only the first child is laid
/// out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderPadding {
    /// Space around the child.
    pub padding: EdgeInsets,
}

impl RenderPadding {
    /// Creates a padding box.
    pub const fn new(padding: EdgeInsets) -> Self {
        Self { padding }
    }
}

impl RenderObject for RenderPadding {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.constrain(self.padding.collapsed_size());
        };
        let child_size = ctx.layout_child(child, constraints.deflate(self.padding));
        ctx.position_child(child, self.padding.top_left());
        constraints.constrain(self.padding.inflate_size(child_size))
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let (h, v) = (self.padding.horizontal(), self.padding.vertical());
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_width(c, (height - v).max(0.0)))
            + h
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let (h, v) = (self.padding.horizontal(), self.padding.vertical());
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_width(c, (height - v).max(0.0)))
            + h
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let (h, v) = (self.padding.horizontal(), self.padding.vertical());
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_height(c, (width - h).max(0.0)))
            + v
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let (h, v) = (self.padding.horizontal(), self.padding.vertical());
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_height(c, (width - h).max(0.0)))
            + v
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.constrain(self.padding.collapsed_size());
        };
        let child_size = ctx.child_dry_layout(child, constraints.deflate(self.padding));
        constraints.constrain(self.padding.inflate_size(child_size))
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        shifted_baseline(ctx, baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixed, counter};
    use crate::{RenderId, RenderTree};
    use molt_core::Offset;

    fn padded(t: &mut RenderTree, padding: EdgeInsets, child: Option<Size>) -> (RenderId, Option<RenderId>) {
        let p = t.insert(RenderPadding::new(padding));
        let c = child.map(|preferred| {
            let c = t.insert(Fixed::new(preferred, counter()));
            t.append_child(p, c).unwrap();
            c
        });
        (p, c)
    }

    #[test]
    fn no_child_takes_collapsed_size() {
        let mut t = RenderTree::new();
        let (p, _) = padded(&mut t, EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0), None);
        assert_eq!(
            t.layout(p, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(4.0, 6.0))
        );
        assert_eq!(
            t.layout(p, BoxConstraints::tight(Size::new(50.0, 50.0))),
            Ok(Size::new(50.0, 50.0))
        );
        assert_eq!(
            t.layout(p, BoxConstraints::loose(Size::new(3.0, 3.0))),
            Ok(Size::new(3.0, 3.0))
        );
    }

    #[test]
    fn child_is_inset_and_offset() {
        let mut t = RenderTree::new();
        let (p, c) = padded(
            &mut t,
            EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0),
            Some(Size::new(10.0, 20.0)),
        );
        let c = c.unwrap();
        assert_eq!(
            t.layout(p, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(14.0, 26.0))
        );
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 96.0, 0.0, 94.0)));
        assert_eq!(t.size(c), Some(Size::new(10.0, 20.0)));
        assert_eq!(t.offset(c), Some(Offset::new(1.0, 2.0)));
    }

    #[test]
    fn tight_constraints_are_deflated_and_stay_tight() {
        let mut t = RenderTree::new();
        let (p, c) = padded(
            &mut t,
            EdgeInsets::symmetric(10.0, 5.0),
            Some(Size::new(1.0, 1.0)),
        );
        let c = c.unwrap();
        assert_eq!(
            t.layout(p, BoxConstraints::tight(Size::new(100.0, 50.0))),
            Ok(Size::new(100.0, 50.0))
        );
        assert_eq!(t.size(c), Some(Size::new(80.0, 40.0)));
        assert_eq!(t.offset(c), Some(Offset::new(10.0, 5.0)));
    }

    #[test]
    fn unbounded_constraints() {
        let mut t = RenderTree::new();
        let (p, c) = padded(&mut t, EdgeInsets::all(10.0), Some(Size::new(30.0, 40.0)));
        assert_eq!(t.layout(p, BoxConstraints::UNBOUNDED), Ok(Size::new(50.0, 60.0)));
        assert_eq!(t.constraints(c.unwrap()), Some(BoxConstraints::UNBOUNDED));
    }

    #[test]
    fn padding_larger_than_available_space() {
        let mut t = RenderTree::new();
        let (p, c) = padded(&mut t, EdgeInsets::all(60.0), Some(Size::new(10.0, 10.0)));
        let c = c.unwrap();
        assert_eq!(
            t.layout(p, BoxConstraints::tight(Size::new(100.0, 100.0))),
            Ok(Size::new(100.0, 100.0))
        );
        assert_eq!(t.constraints(c), Some(BoxConstraints::tight(Size::ZERO)));
        assert_eq!(t.size(c), Some(Size::ZERO));
        assert_eq!(t.offset(c), Some(Offset::new(60.0, 60.0)));

        assert_eq!(
            t.layout(p, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(100.0, 100.0))
        );
        assert_eq!(t.size(c), Some(Size::ZERO));
    }
}
