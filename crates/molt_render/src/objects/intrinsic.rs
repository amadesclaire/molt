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
