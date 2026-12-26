//! [`RenderDecoratedBox`] and [`DecorationPosition`].

use molt_core::{BoxConstraints, Offset, Rect, Size};
use molt_paint::BoxDecoration;

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;
use crate::paint::PaintCtx;

/// Whether a [`RenderDecoratedBox`] paints its decoration behind or in front
/// of its child.
///
/// Mirrors Flutter's `DecorationPosition`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DecorationPosition {
    /// Paint the decoration behind the child.
    #[default]
    Background,
    /// Paint the decoration in front of the child.
    Foreground,
}

/// Paints a [`BoxDecoration`] behind or in front of its child, like
/// Flutter's `RenderDecoratedBox`.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one. The decoration fills the box. A
/// position hits the box when it hits the decoration's shape
/// ([`BoxDecoration::hit_test`]), so the corners outside a rounded rectangle
/// or a circle do not. Only the first child is laid out.
///
/// The decoration only affects paint, so change it with
/// [`RenderTree::update_paint_only`](crate::RenderTree::update_paint_only).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderDecoratedBox {
    /// What to paint.
    pub decoration: BoxDecoration,
    /// Behind or in front of the child.
    pub position: DecorationPosition,
}

impl RenderDecoratedBox {
    /// Creates a box that paints `decoration` at `position`.
    pub const fn new(decoration: BoxDecoration, position: DecorationPosition) -> Self {
        Self { decoration, position }
    }

    /// Creates a box that paints `decoration` behind its child.
    pub const fn background(decoration: BoxDecoration) -> Self {
        Self::new(decoration, DecorationPosition::Background)
    }

    /// Creates a box that paints `decoration` in front of its child.
    pub const fn foreground(decoration: BoxDecoration) -> Self {
        Self::new(decoration, DecorationPosition::Foreground)
    }
}

impl RenderObject for RenderDecoratedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let rect = Rect::from_origin_size(offset, ctx.size());
        if self.position == DecorationPosition::Background {
            self.decoration.paint(ctx.canvas(), rect);
        }
        ctx.paint_children(offset);
        if self.position == DecorationPosition::Foreground {
            self.decoration.paint(ctx.canvas(), rect);
        }
    }

    /// The default `hit_test` with Flutter's `hitTestSelf`, which needs the
    /// size that only the context knows.
    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let size = ctx.size();
        if !size.contains(position) {
            return false;
        }
        let hit = ctx.hit_test_children(position) || self.decoration.hit_test(size, position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Probe, counter, fill};
    use crate::{RenderId, RenderTree};
    use molt_core::{BorderRadius, Color, Radius};
    use molt_paint::{BoxShape, Canvas, DrawOp, Paint};

    const TIGHT_40: BoxConstraints = BoxConstraints::tight(Size::new(40.0, 40.0));

    fn decorated(
        t: &mut RenderTree,
        decoration: BoxDecoration,
        position: DecorationPosition,
        child: Option<Size>,
    ) -> (RenderId, Option<RenderId>) {
        let b = t.insert(RenderDecoratedBox::new(decoration, position));
        let c = child.map(|preferred| {
            let c = t.insert(Probe::new(preferred, Color::BLUE, counter()));
            t.append_child(b, c).unwrap();
            c
        });
        (b, c)
    }

    /// The ops `decoration.paint` records for `rect`.
    fn decoration_ops(decoration: &BoxDecoration, rect: Rect) -> Vec<DrawOp> {
        let mut canvas = Canvas::new();
        decoration.paint(&mut canvas, rect);
        canvas.finish().ops().to_vec()
    }

    #[test]
    fn sizes_to_its_child_or_to_the_smallest_size() {
        let mut t = RenderTree::new();
        let deco = BoxDecoration::new().with_color(Color::RED);
        let (b, c) = decorated(
            &mut t,
            deco.clone(),
            DecorationPosition::Background,
            Some(Size::new(30.0, 20.0)),
        );
        let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
        assert_eq!(t.layout(b, loose), Ok(Size::new(30.0, 20.0)));
        assert_eq!(t.constraints(c.unwrap()), Some(loose));
        assert_eq!(t.offset(c.unwrap()), Some(Offset::ZERO));

        let (lone, _) = decorated(&mut t, deco, DecorationPosition::Background, None);
        assert_eq!(
            t.layout(lone, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
    }

    #[test]
    fn background_paints_before_the_child_and_foreground_after() {
        let deco = BoxDecoration::new()
            .with_color(Color::RED)
            .with_border_radius(BorderRadius::circular(4.0));
        let rect = Rect::from_ltwh(0.0, 0.0, 40.0, 40.0);
        let child = fill(rect, Color::BLUE);
        let background = DrawOp::DrawRRect {
            rrect: BorderRadius::circular(4.0).to_rrect(rect),
            paint: Paint::fill(Color::RED),
        };
        assert_eq!(decoration_ops(&deco, rect), std::slice::from_ref(&background));

        let mut t = RenderTree::new();
        let (back, _) = decorated(
            &mut t,
            deco.clone(),
            DecorationPosition::Background,
            Some(Size::ZERO),
        );
        t.layout(back, TIGHT_40).unwrap();
        assert_eq!(t.paint(back).unwrap().ops(), &[background.clone(), child.clone()]);

        let (front, _) = decorated(&mut t, deco, DecorationPosition::Foreground, Some(Size::ZERO));
        t.layout(front, TIGHT_40).unwrap();
        assert_eq!(t.paint(front).unwrap().ops(), &[child, background]);
    }

    #[test]
    fn paints_at_its_offset_with_every_decoration_part() {
        // A parent padding moves the decorated box, which must paint there.
        let deco = BoxDecoration::new()
            .with_color(Color::RED)
            .with_border(molt_paint::Border::all(molt_paint::BorderSide::new(
                Color::BLACK,
                2.0,
            )))
            .with_shadow(molt_paint::BoxShadow::new(
                Color::BLACK,
                Offset::new(1.0, 1.0),
                0.0,
                0.0,
            ));
        let mut t = RenderTree::new();
        let pad = t.insert(crate::RenderPadding::new(molt_core::EdgeInsets::ltrb(
            5.0, 6.0, 0.0, 0.0,
        )));
        let (b, _) = decorated(&mut t, deco.clone(), DecorationPosition::Background, None);
        t.append_child(pad, b).unwrap();
        t.layout(pad, BoxConstraints::tight(Size::new(25.0, 26.0)))
            .unwrap();
        let expected = decoration_ops(&deco, Rect::from_ltwh(5.0, 6.0, 20.0, 20.0));
        assert_eq!(expected.len(), 3, "shadow, fill and border");
        assert_eq!(t.paint(pad).unwrap().ops(), expected.as_slice());
    }

    #[test]
    fn hit_test_follows_the_decoration_shape() {
        let mut t = RenderTree::new();
        let circle = BoxDecoration::new().with_shape(BoxShape::Circle);
        let (b, _) = decorated(&mut t, circle, DecorationPosition::Background, None);
        t.layout(b, TIGHT_40).unwrap();
        assert_eq!(t.hit_test(b, Offset::new(20.0, 20.0)).path(), [b]);
        assert_eq!(t.hit_test(b, Offset::new(20.0, 1.0)).path(), [b]);
        assert!(
            t.hit_test(b, Offset::new(2.0, 2.0)).is_empty(),
            "corner outside the circle"
        );
        assert!(t.hit_test(b, Offset::new(41.0, 20.0)).is_empty());

        let rounded = BoxDecoration::new().with_border_radius(BorderRadius::all(Radius::circular(10.0)));
        let (r, _) = decorated(&mut t, rounded, DecorationPosition::Foreground, None);
        t.layout(r, TIGHT_40).unwrap();
        assert!(t.hit_test(r, Offset::new(0.5, 0.5)).is_empty());
        assert_eq!(t.hit_test(r, Offset::new(10.0, 0.5)).path(), [r]);

        // A plain box is opaque everywhere inside it.
        let (p, _) = decorated(&mut t, BoxDecoration::new(), DecorationPosition::Background, None);
        t.layout(p, TIGHT_40).unwrap();
        assert_eq!(t.hit_test(p, Offset::new(0.0, 0.0)).path(), [p]);
    }

    #[test]
    fn children_are_hit_first() {
        let mut t = RenderTree::new();
        let (b, c) = decorated(
            &mut t,
            BoxDecoration::new().with_shape(BoxShape::Circle),
            DecorationPosition::Background,
            Some(Size::ZERO),
        );
        let c = c.unwrap();
        t.layout(b, TIGHT_40).unwrap();
        // The child fills the box, so even the corner hits it.
        assert_eq!(t.hit_test(b, Offset::new(1.0, 1.0)).path(), [c, b]);
    }
}
