//! [`RenderIntrinsicWidth`] and [`RenderIntrinsicHeight`].

use molt_core::{BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy;
use crate::tree::RenderId;

/// Rounds `input` up to a multiple of `step`, like Flutter's `_applyStep`.
/// A step that is not a positive finite number is ignored, where Flutter
/// would assert.
fn apply_step(input: f64, step: Option<f64>) -> f64 {
    match step {
        Some(step) if step > 0.0 && step.is_finite() => (input / step).ceil() * step,
        _ => input,
    }
}

/// Sizes its child to the child's max intrinsic width, like Flutter's
/// `RenderIntrinsicWidth`.
///
/// Useful when unlimited width is available and the child would otherwise
/// try to expand. With `step_width`, the width is rounded up to a multiple
/// of it. With `step_height`, the height is also fixed to the child's max
/// intrinsic height, rounded up to a multiple of it.
///
/// This is relatively expensive, because it asks the child for its
/// intrinsic sizes during layout. Only the first child is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderIntrinsicWidth {
    /// If set, the width is rounded up to a multiple of this.
    pub step_width: Option<f64>,
    /// If set, the height is fixed to the child's max intrinsic height,
    /// rounded up to a multiple of this.
    pub step_height: Option<f64>,
}

impl RenderIntrinsicWidth {
    /// Creates an intrinsic width box with optional steps.
    pub const fn new(step_width: Option<f64>, step_height: Option<f64>) -> Self {
        Self {
            step_width,
            step_height,
        }
    }

    /// The constraints the child is laid out with. A non-finite intrinsic
    /// size, which Flutter would assert on, leaves that axis untightened.
    fn child_constraints(
        &self,
        ask: &mut impl AskChild,
        child: RenderId,
        constraints: BoxConstraints,
    ) -> BoxConstraints {
        let mut constraints = constraints;
        if !constraints.has_tight_width() {
            let width = ask.max_width(child, constraints.max_height);
            if width.is_finite() {
                constraints = constraints.tighten(Some(apply_step(width, self.step_width)), None);
            }
        }
        if self.step_height.is_some() {
            let height = ask.max_height(child, constraints.max_width);
            if height.is_finite() {
                constraints = constraints.tighten(None, Some(apply_step(height, self.step_height)));
            }
        }
        constraints
    }
}

impl RenderObject for RenderIntrinsicWidth {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let inner = self.child_constraints(ctx, child, constraints);
        let size = ctx.layout_child(child, inner);
        ctx.position_child(child, Offset::ZERO);
        constraints.constrain(size)
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.compute_max_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        apply_step(ctx.child_max_intrinsic_width(child, height), self.step_width)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        let width = if width.is_finite() {
            width
        } else {
            self.compute_max_intrinsic_width(ctx, f64::INFINITY)
        };
        apply_step(ctx.child_min_intrinsic_height(child, width), self.step_height)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        let width = if width.is_finite() {
            width
        } else {
            self.compute_max_intrinsic_width(ctx, f64::INFINITY)
        };
        apply_step(ctx.child_max_intrinsic_height(child, width), self.step_height)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let inner = self.child_constraints(ctx, child, constraints);
        constraints.constrain(ctx.child_dry_layout(child, inner))
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }
}

/// Asks a child for its max intrinsic sizes, during layout or during an
/// intrinsic pass, so both can share the same constraint logic.
trait AskChild {
    fn max_width(&mut self, child: RenderId, height: f64) -> f64;
    fn max_height(&mut self, child: RenderId, width: f64) -> f64;
}

impl AskChild for LayoutCtx<'_> {
    fn max_width(&mut self, child: RenderId, height: f64) -> f64 {
        self.child_max_intrinsic_width(child, height)
    }

    fn max_height(&mut self, child: RenderId, width: f64) -> f64 {
        self.child_max_intrinsic_height(child, width)
    }
}

impl AskChild for IntrinsicCtx<'_> {
    fn max_width(&mut self, child: RenderId, height: f64) -> f64 {
        self.child_max_intrinsic_width(child, height)
    }

    fn max_height(&mut self, child: RenderId, width: f64) -> f64 {
        self.child_max_intrinsic_height(child, width)
    }
}

/// The constraints [`RenderIntrinsicHeight`] lays its child out with.
fn intrinsic_height_constraints(
    ask: &mut impl AskChild,
    child: RenderId,
    constraints: BoxConstraints,
) -> BoxConstraints {
    if constraints.has_tight_height() {
        return constraints;
    }
    let height = ask.max_height(child, constraints.max_width);
    if height.is_finite() {
        constraints.tighten(None, Some(height))
    } else {
        constraints
    }
}

/// Sizes its child to the child's max intrinsic height, like Flutter's
/// `RenderIntrinsicHeight`.
///
/// Useful when unlimited height is available and the child would otherwise
/// try to expand. Relatively expensive, because it asks the child for its
/// intrinsic sizes during layout. Only the first child is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderIntrinsicHeight;

impl RenderIntrinsicHeight {
    /// Creates an intrinsic height box.
    pub const fn new() -> Self {
        Self
    }
}

impl RenderObject for RenderIntrinsicHeight {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let inner = intrinsic_height_constraints(ctx, child, constraints);
        let size = ctx.layout_child(child, inner);
        ctx.position_child(child, Offset::ZERO);
        constraints.constrain(size)
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        let height = if height.is_finite() {
            height
        } else {
            ctx.child_max_intrinsic_height(child, f64::INFINITY)
        };
        ctx.child_min_intrinsic_width(child, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        let height = if height.is_finite() {
            height
        } else {
            ctx.child_max_intrinsic_height(child, f64::INFINITY)
        };
        ctx.child_max_intrinsic_width(child, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.compute_max_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let inner = intrinsic_height_constraints(ctx, child, constraints);
        constraints.constrain(ctx.child_dry_layout(child, inner))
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
    use crate::test_support::TextLike;
    use crate::{RenderTree, TextBaseline};

    /// Six words 10 wide, lines 5 tall, baseline 4.
    fn text() -> TextLike {
        TextLike::new(10.0, 6.0, 5.0).with_baseline(4.0)
    }

    fn with_text(t: &mut RenderTree, object: impl RenderObject) -> (RenderId, RenderId) {
        let id = t.insert(object);
        let child = t.insert(text());
        t.append_child(id, child).unwrap();
        (id, child)
    }

    fn intrinsics(t: &mut RenderTree, id: RenderId, arg: f64) -> [f64; 4] {
        [
            t.min_intrinsic_width(id, arg),
            t.max_intrinsic_width(id, arg),
            t.min_intrinsic_height(id, arg),
            t.max_intrinsic_height(id, arg),
        ]
    }

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));

    #[test]
    fn apply_step_rounds_up() {
        assert_eq!(apply_step(60.0, None), 60.0);
        assert_eq!(apply_step(60.0, Some(25.0)), 75.0);
        assert_eq!(apply_step(75.0, Some(25.0)), 75.0);
        assert_eq!(apply_step(60.0, Some(0.0)), 60.0, "a zero step is ignored");
        assert_eq!(apply_step(60.0, Some(-3.0)), 60.0);
        assert_eq!(apply_step(60.0, Some(f64::NAN)), 60.0);
    }

    #[test]
    fn intrinsic_width_sizes_to_the_max_intrinsic_width() {
        let mut t = RenderTree::new();
        let (w, child) = with_text(&mut t, RenderIntrinsicWidth::new(None, None));
        assert_eq!(t.layout(w, LOOSE_100), Ok(Size::new(60.0, 5.0)));
        assert_eq!(
            t.constraints(child),
            Some(BoxConstraints::new(60.0, 60.0, 0.0, 100.0))
        );
        assert_eq!(t.layout(w, BoxConstraints::UNBOUNDED), Ok(Size::new(60.0, 5.0)));
        // A tight width is kept: 3 words a line, 2 lines.
        assert_eq!(
            t.layout(w, BoxConstraints::new(30.0, 30.0, 0.0, 100.0)),
            Ok(Size::new(30.0, 10.0))
        );
        assert_eq!(intrinsics(&mut t, w, 15.0), [60.0, 60.0, 30.0, 30.0]);
        // An infinite width argument is replaced by its own max width.
        assert_eq!(t.min_intrinsic_height(w, f64::INFINITY), 5.0);

        let lone = t.insert(RenderIntrinsicWidth::default());
        assert_eq!(intrinsics(&mut t, lone, 15.0), [0.0; 4]);
        assert_eq!(
            t.layout(lone, BoxConstraints::new(3.0, 50.0, 4.0, 50.0)),
            Ok(Size::new(3.0, 4.0))
        );
    }

    #[test]
    fn intrinsic_width_steps() {
        let mut t = RenderTree::new();
        let (w, child) = with_text(&mut t, RenderIntrinsicWidth::new(Some(25.0), None));
        assert_eq!(t.layout(w, LOOSE_100), Ok(Size::new(75.0, 5.0)));

        t.update::<RenderIntrinsicWidth>(w, |o| o.step_height = Some(4.0));
        t.flush_layout().unwrap();
        assert_eq!(t.layout(w, LOOSE_100), Ok(Size::new(75.0, 8.0)));
        assert_eq!(
            t.constraints(child),
            Some(BoxConstraints::tight(Size::new(75.0, 8.0)))
        );
        // Widths are stepped; heights at 15 (1 word a line, 30) are stepped to 32.
        assert_eq!(intrinsics(&mut t, w, 15.0), [75.0, 75.0, 32.0, 32.0]);
        // At an infinite width the height is asked at the stepped width 75.
        assert_eq!(t.max_intrinsic_height(w, f64::INFINITY), 8.0);
        assert_eq!(t.distance_to_baseline(w, TextBaseline::Alphabetic), Some(4.0));
    }

    #[test]
    fn intrinsic_height_sizes_to_the_max_intrinsic_height() {
        let mut t = RenderTree::new();
        let (h, child) = with_text(&mut t, RenderIntrinsicHeight::new());
        // 25 wide: 2 words a line, 3 lines.
        let narrow = BoxConstraints::loose(Size::new(25.0, 100.0));
        assert_eq!(t.layout(h, narrow), Ok(Size::new(25.0, 15.0)));
        assert_eq!(
            t.constraints(child),
            Some(BoxConstraints::new(0.0, 25.0, 15.0, 15.0))
        );
        assert_eq!(t.layout(h, BoxConstraints::UNBOUNDED), Ok(Size::new(60.0, 5.0)));
        // A tight height is kept.
        assert_eq!(
            t.layout(h, BoxConstraints::new(0.0, 100.0, 40.0, 40.0)),
            Ok(Size::new(60.0, 40.0))
        );
        assert_eq!(intrinsics(&mut t, h, 25.0), [10.0, 60.0, 15.0, 15.0]);
        // An infinite height argument is replaced by the child's max height.
        assert_eq!(t.min_intrinsic_width(h, f64::INFINITY), 10.0);
        assert_eq!(t.distance_to_baseline(h, TextBaseline::Ideographic), Some(4.0));

        let lone = t.insert(RenderIntrinsicHeight);
        assert_eq!(intrinsics(&mut t, lone, 15.0), [0.0; 4]);
        assert_eq!(t.layout(lone, LOOSE_100), Ok(Size::ZERO));
    }
}
