//! Layout, intrinsic sizes and baselines shared by single-child
//! pass-through objects, like Flutter's `RenderProxyBoxMixin`.
//!
//! A proxy object implements the protocol methods by calling these:
//!
//! ```text
//! fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
//!     proxy_min_intrinsic_width(ctx, height)
//! }
//! ```

use molt_core::{BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;

/// Lays out the first child the way Flutter's `RenderProxyBox` does: with
/// the incoming constraints, at offset zero, taking the child's size. Without
/// a child, takes the smallest size the constraints allow.
pub(crate) fn proxy_layout(ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
    match ctx.child() {
        Some(child) => {
            let size = ctx.layout_child(child, constraints);
            ctx.position_child(child, Offset::ZERO);
            size
        }
        None => constraints.smallest(),
    }
}

/// The first child's min intrinsic width at `height`, or 0 without one.
pub(crate) fn proxy_min_intrinsic_width(ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
    ctx.child()
        .map_or(0.0, |c| ctx.child_min_intrinsic_width(c, height))
}

/// The first child's max intrinsic width at `height`, or 0 without one.
pub(crate) fn proxy_max_intrinsic_width(ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
    ctx.child()
        .map_or(0.0, |c| ctx.child_max_intrinsic_width(c, height))
}

/// The first child's min intrinsic height at `width`, or 0 without one.
pub(crate) fn proxy_min_intrinsic_height(ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
    ctx.child()
        .map_or(0.0, |c| ctx.child_min_intrinsic_height(c, width))
}

/// The first child's max intrinsic height at `width`, or 0 without one.
pub(crate) fn proxy_max_intrinsic_height(ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
    ctx.child()
        .map_or(0.0, |c| ctx.child_max_intrinsic_height(c, width))
}

/// The dry layout matching [`proxy_layout`]: the first child's dry size with
/// the same constraints, or the smallest allowed size without one.
pub(crate) fn proxy_dry_layout(ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
    match ctx.child() {
        Some(child) => ctx.child_dry_layout(child, constraints),
        None => constraints.smallest(),
    }
}

/// The first child's baseline, for a child at offset zero. `None` without a
/// child.
pub(crate) fn proxy_baseline(ctx: &BaselineCtx<'_>, baseline: TextBaseline) -> Option<f64> {
    ctx.child_baseline(ctx.child()?, baseline)
}

/// The first child's baseline plus its vertical offset, like Flutter's
/// `RenderShiftedBox`. `None` without a child.
pub(crate) fn shifted_baseline(ctx: &BaselineCtx<'_>, baseline: TextBaseline) -> Option<f64> {
    let child = ctx.child()?;
    Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
}

/// Expands, inside an `impl RenderObject` block, to the intrinsic sizes,
/// dry layout and baseline of Flutter's `RenderProxyBoxMixin`: all of them
/// the first child's, through the helpers above. For objects whose layout is
/// [`proxy_layout`].
macro_rules! proxy_protocol {
    () => {
        fn compute_min_intrinsic_width(&self, ctx: &mut $crate::IntrinsicCtx<'_>, height: f64) -> f64 {
            $crate::objects::proxy::proxy_min_intrinsic_width(ctx, height)
        }

        fn compute_max_intrinsic_width(&self, ctx: &mut $crate::IntrinsicCtx<'_>, height: f64) -> f64 {
            $crate::objects::proxy::proxy_max_intrinsic_width(ctx, height)
        }

        fn compute_min_intrinsic_height(&self, ctx: &mut $crate::IntrinsicCtx<'_>, width: f64) -> f64 {
            $crate::objects::proxy::proxy_min_intrinsic_height(ctx, width)
        }

        fn compute_max_intrinsic_height(&self, ctx: &mut $crate::IntrinsicCtx<'_>, width: f64) -> f64 {
            $crate::objects::proxy::proxy_max_intrinsic_height(ctx, width)
        }

        fn compute_dry_layout(
            &self,
            ctx: &mut $crate::IntrinsicCtx<'_>,
            constraints: molt_core::BoxConstraints,
        ) -> molt_core::Size {
            $crate::objects::proxy::proxy_dry_layout(ctx, constraints)
        }

        fn compute_distance_to_actual_baseline(
            &self,
            ctx: &$crate::BaselineCtx<'_>,
            baseline: $crate::TextBaseline,
        ) -> Option<f64> {
            $crate::objects::proxy::proxy_baseline(ctx, baseline)
        }
    };
}

pub(crate) use proxy_protocol;
