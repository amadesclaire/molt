//! [`RenderOpacity`].

use molt_core::{BoxConstraints, Offset, Rect, Size};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;
use crate::paint::PaintCtx;
use crate::semantics::SemanticsCtx;
use crate::tree::RenderId;

/// Paints its child partially transparent, like Flutter's `RenderOpacity`.
///
/// The child is painted into a layer that is composited with `opacity`, so
/// overlapping parts of the child do not show through each other (group
/// opacity). An opacity of 0 paints nothing and an opacity of 1 paints the
/// child directly, with no layer. Values outside `0.0..=1.0` are clamped.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one. Hit testing ignores the opacity,
/// as in Flutter: a fully transparent child can still be hit.
///
/// The opacity only affects paint, so change it with
/// [`RenderTree::update_paint_only`](crate::RenderTree::update_paint_only).
///
/// As in Flutter, a fully transparent child is left out of the semantics
/// tree unless `always_include_semantics` is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOpacity {
    /// How opaque the child is, from 0 (invisible) to 1 (unchanged).
    pub opacity: f64,
    /// Whether the child's semantics are kept at opacity 0. Defaults to
    /// false, as in Flutter.
    pub always_include_semantics: bool,
}

impl RenderOpacity {
    /// Creates an opacity box.
    pub const fn new(opacity: f64) -> Self {
        Self {
            opacity,
            always_include_semantics: false,
        }
    }

    /// Returns a copy with `always_include_semantics` set.
    pub const fn with_always_include_semantics(mut self, always_include_semantics: bool) -> Self {
        self.always_include_semantics = always_include_semantics;
        self
    }

    /// The opacity clamped to `0.0..=1.0`, with NaN treated as 0.
    fn effective_opacity(self) -> f64 {
        if self.opacity.is_nan() {
            0.0
        } else {
            self.opacity.clamp(0.0, 1.0)
        }
    }
}

impl RenderObject for RenderOpacity {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if ctx.child().is_none() {
            return;
        }
        let opacity = self.effective_opacity();
        if opacity == 0.0 {
            return;
        }
        if opacity == 1.0 {
            ctx.paint_children(offset);
            return;
        }
        let bounds = Rect::from_origin_size(offset, ctx.size());
        // The display list stores opacity as `f32`. The value is in 0..=1,
        // so only precision is lost.
        #[allow(clippy::cast_possible_truncation)]
        let alpha = opacity as f32;
        ctx.canvas().save_layer(Some(bounds), alpha);
        ctx.paint_children(offset);
        ctx.canvas().restore();
    }

    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        if self.effective_opacity() == 0.0 && !self.always_include_semantics {
            return;
        }
        for child in ctx.children() {
            visit(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Probe, counter, fill};
    use crate::{RenderId, RenderPadding, RenderTree};
    use molt_core::{Color, EdgeInsets};
    use molt_paint::DrawOp;

    /// An opacity box inside a padding of (5, 6), with an opaque child.
    fn tree(opacity: f64) -> (RenderTree, RenderId, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(5.0, 6.0, 0.0, 0.0)));
        let o = t.insert(RenderOpacity::new(opacity));
        let child = t.insert(Probe::new(Size::ZERO, Color::RED, counter()));
        t.append_child(pad, o).unwrap();
        t.append_child(o, child).unwrap();
        t.layout(pad, BoxConstraints::tight(Size::new(25.0, 26.0)))
            .unwrap();
        (t, pad, o, child)
    }

    fn child_fill() -> DrawOp {
        fill(Rect::from_ltwh(5.0, 6.0, 20.0, 20.0), Color::RED)
    }

    #[test]
    fn layout_passes_through() {
        let mut t = RenderTree::new();
        let o = t.insert(RenderOpacity::new(0.5));
        let child = t.insert(Probe::new(Size::new(30.0, 20.0), Color::RED, counter()));
        t.append_child(o, child).unwrap();
        let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
        assert_eq!(t.layout(o, loose), Ok(Size::new(30.0, 20.0)));
        assert_eq!(t.constraints(child), Some(loose));
        t.detach(child).unwrap();
        assert_eq!(
            t.layout(o, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
        assert!(t.paint(o).unwrap().is_empty(), "nothing to paint without a child");
    }

    #[test]
    fn zero_paints_nothing() {
        let (t, pad, ..) = tree(0.0);
        assert!(t.paint(pad).unwrap().is_empty());
        let (t, pad, ..) = tree(-3.0);
        assert!(t.paint(pad).unwrap().is_empty(), "clamped to zero");
        let (t, pad, ..) = tree(f64::NAN);
        assert!(t.paint(pad).unwrap().is_empty(), "NaN counts as zero");
    }

    #[test]
    fn one_paints_the_child_directly() {
        let (t, pad, ..) = tree(1.0);
        assert_eq!(t.paint(pad).unwrap().ops(), &[child_fill()]);
        let (t, pad, ..) = tree(7.0);
        assert_eq!(t.paint(pad).unwrap().ops(), &[child_fill()], "clamped to one");
    }

    #[test]
    fn half_paints_through_a_layer() {
        let (t, pad, ..) = tree(0.5);
        assert_eq!(
            t.paint(pad).unwrap().ops(),
            &[
                DrawOp::SaveLayer {
                    bounds: Some(Rect::from_ltwh(5.0, 6.0, 20.0, 20.0)),
                    opacity: 0.5,
                    blend_mode: molt_paint::BlendMode::SrcOver,
                },
                child_fill(),
                DrawOp::Restore,
            ]
        );
    }

    #[test]
    fn hit_testing_ignores_opacity() {
        for opacity in [0.0, 0.5, 1.0] {
            let (t, pad, o, child) = tree(opacity);
            assert_eq!(t.hit_test(pad, Offset::new(10.0, 10.0)).path(), [child, o, pad]);
            assert!(t.hit_test(pad, Offset::new(1.0, 1.0)).is_empty());
        }
    }

    #[test]
    fn opacity_change_is_paint_only() {
        let (mut t, pad, o, _) = tree(1.0);
        t.flush_paint(pad).unwrap();
        assert!(t.update_paint_only::<RenderOpacity>(o, |r| r.opacity = 0.0));
        assert!(!t.needs_layout(o));
        assert!(t.flush_paint(pad).unwrap().is_empty());
    }
}
