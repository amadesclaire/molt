//! [`RenderColoredBox`].

use molt_core::{BoxConstraints, Color, Offset, Rect, Size};
use molt_paint::Paint;

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;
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
}
