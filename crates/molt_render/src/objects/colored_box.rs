//! [`RenderColoredBox`].

use molt_core::{BoxConstraints, Color, Offset, Rect, Size};
use molt_paint::Paint;

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::objects::proxy::{self, proxy_layout};
use crate::paint::PaintCtx;

/// Fills its area with a color and paints its child on top, like the render
/// object behind Flutter's `ColoredBox`.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one. It is opaque to hit testing: any
/// position inside it hits it. Only the first child is laid out.
///
/// The color only affects paint, so change it with
/// [`RenderTree::update_paint_only`](crate::RenderTree::update_paint_only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderColoredBox {
    /// The fill color.
    pub color: Color,
}

impl RenderColoredBox {
    /// Creates a box filled with `color`.
    pub const fn new(color: Color) -> Self {
        Self { color }
    }
}

impl RenderObject for RenderColoredBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let size = ctx.size();
        if !size.is_empty() {
            ctx.canvas()
                .draw_rect(Rect::from_origin_size(offset, size), &Paint::fill(self.color));
        }
        ctx.paint_children(offset);
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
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
    use crate::test_support::{Fixed, counter, fill};
    use crate::{RenderId, RenderTree};

    fn colored(t: &mut RenderTree, child: Option<Size>) -> (RenderId, Option<RenderId>) {
        let b = t.insert(RenderColoredBox::new(Color::GREEN));
        let c = child.map(|preferred| {
            let c = t.insert(Fixed::new(preferred, counter()));
            t.append_child(b, c).unwrap();
            c
        });
        (b, c)
    }

    #[test]
    fn sizes_to_its_child_or_to_the_smallest_size() {
        let mut t = RenderTree::new();
        let (b, c) = colored(&mut t, Some(Size::new(30.0, 20.0)));
        let c = c.unwrap();
        let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
        assert_eq!(t.layout(b, loose), Ok(Size::new(30.0, 20.0)));
        assert_eq!(t.constraints(c), Some(loose), "constraints pass through");
        assert_eq!(t.offset(c), Some(Offset::ZERO));

        let (lone, _) = colored(&mut t, None);
        assert_eq!(
            t.layout(lone, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
    }

    #[test]
    fn paints_its_rect_under_its_child() {
        let mut t = RenderTree::new();
        let (outer, _) = colored(&mut t, None);
        let inner = t.insert(RenderColoredBox::new(Color::BLUE));
        t.append_child(outer, inner).unwrap();
        t.layout(outer, BoxConstraints::tight(Size::new(8.0, 6.0)))
            .unwrap();
        assert_eq!(
            t.paint(outer).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 8.0, 6.0), Color::GREEN),
                fill(Rect::from_ltwh(0.0, 0.0, 8.0, 6.0), Color::BLUE),
            ]
        );
    }

    #[test]
    fn is_opaque_to_hit_testing() {
        let mut t = RenderTree::new();
        let (b, c) = colored(&mut t, Some(Size::new(10.0, 10.0)));
        t.layout(b, BoxConstraints::tight(Size::new(10.0, 10.0))).unwrap();
        // The Fixed child is transparent, so only the box is hit.
        assert_eq!(t.hit_test(b, Offset::new(3.0, 3.0)).path(), [b]);
        assert!(!t.hit_test(b, Offset::new(3.0, 3.0)).contains(c.unwrap()));
        assert!(t.hit_test(b, Offset::new(10.0, 3.0)).is_empty());
    }

    #[test]
    fn color_change_is_paint_only() {
        let mut t = RenderTree::new();
        let (b, _) = colored(&mut t, None);
        t.layout(b, BoxConstraints::tight(Size::new(4.0, 4.0))).unwrap();
        t.flush_paint(b).unwrap();
        assert!(t.update_paint_only::<RenderColoredBox>(b, |o| o.color = Color::RED));
        assert!(!t.needs_layout(b) && t.needs_paint(b));
        assert_eq!(
            t.flush_paint(b).unwrap().ops(),
            &[fill(Rect::from_ltwh(0.0, 0.0, 4.0, 4.0), Color::RED)]
        );
    }
}
