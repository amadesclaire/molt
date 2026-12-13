//! [`RenderConstrainedBox`].

use molt_core::{BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy;

/// Imposes extra constraints on its child, like Flutter's
/// `RenderConstrainedBox` (the render object behind `ConstrainedBox` and
/// `SizedBox`).
///
/// The extra constraints are first clamped into the incoming ones with
/// [`BoxConstraints::enforce`], so the parent's constraints always win.
/// Only the first child is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderConstrainedBox {
    /// The constraints added on top of the incoming ones.
    pub additional_constraints: BoxConstraints,
}

impl RenderConstrainedBox {
    /// Creates a constrained box with the given extra constraints.
    pub const fn new(additional_constraints: BoxConstraints) -> Self {
        Self {
            additional_constraints,
        }
    }
}

impl RenderObject for RenderConstrainedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let inner = self.additional_constraints.enforce(constraints);
        match ctx.child() {
            Some(child) => {
                // Non-normalized extra constraints are reported by `layout_child`.
                let size = ctx.layout_child(child, inner);
                ctx.position_child(child, Offset::ZERO);
                size
            }
            // `normalize` is a no-op for valid extra constraints. For invalid
            // ones it avoids a panic in `clamp`, and the result still lies
            // inside `constraints`, because `enforce` put every bound there.
            None => inner.normalize().constrain(Size::ZERO),
        }
    }

    // The intrinsics follow Flutter: a bounded tight extra extent answers on
    // its own, otherwise the child's answer is clamped into the extra
    // constraints unless their minimum is infinite.

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let extra = self.additional_constraints;
        if extra.has_bounded_width() && extra.has_tight_width() {
            return extra.min_width;
        }
        let width = proxy::proxy_min_intrinsic_width(ctx, height);
        constrain_unless_infinite(width, extra.min_width, extra.max_width)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let extra = self.additional_constraints;
        if extra.has_bounded_width() && extra.has_tight_width() {
            return extra.min_width;
        }
        let width = proxy::proxy_max_intrinsic_width(ctx, height);
        constrain_unless_infinite(width, extra.min_width, extra.max_width)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let extra = self.additional_constraints;
        if extra.has_bounded_height() && extra.has_tight_height() {
            return extra.min_height;
        }
        let height = proxy::proxy_min_intrinsic_height(ctx, width);
        constrain_unless_infinite(height, extra.min_height, extra.max_height)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let extra = self.additional_constraints;
        if extra.has_bounded_height() && extra.has_tight_height() {
            return extra.min_height;
        }
        let height = proxy::proxy_max_intrinsic_height(ctx, width);
        constrain_unless_infinite(height, extra.min_height, extra.max_height)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        // Normalized as in `perform_layout`, where `layout_child` normalizes.
        let inner = self.additional_constraints.enforce(constraints).normalize();
        match ctx.child() {
            Some(child) => ctx.child_dry_layout(child, inner),
            None => inner.constrain(Size::ZERO),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }
}

/// `value` clamped into `min..=max`, unless `min` is infinite (Flutter's
/// `hasInfiniteWidth`), in which case it is returned as is.
fn constrain_unless_infinite(value: f64, min: f64, max: f64) -> f64 {
    if min >= f64::INFINITY {
        value
    } else {
        value.min(max).max(min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixed, counter};
    use crate::{LayoutError, RenderId, RenderTree};

    fn boxed(t: &mut RenderTree, extra: BoxConstraints, child_preferred: Option<Size>) -> RenderId {
        let b = t.insert(RenderConstrainedBox::new(extra));
        if let Some(preferred) = child_preferred {
            let c = t.insert(Fixed::new(preferred, counter()));
            t.append_child(b, c).unwrap();
        }
        b
    }

    #[test]
    fn no_child_takes_smallest_allowed_size() {
        let mut t = RenderTree::new();
        let b = boxed(&mut t, BoxConstraints::new(10.0, 20.0, 30.0, 40.0), None);
        assert_eq!(t.layout(b, BoxConstraints::UNBOUNDED), Ok(Size::new(10.0, 30.0)));
        // Incoming tight constraints win over the extra ones.
        assert_eq!(
            t.layout(b, BoxConstraints::tight(Size::new(5.0, 5.0))),
            Ok(Size::new(5.0, 5.0))
        );
        assert_eq!(
            t.layout(b, BoxConstraints::new(15.0, 100.0, 0.0, 100.0)),
            Ok(Size::new(15.0, 30.0))
        );
    }

    #[test]
    fn tight_extra_constraints_size_the_child() {
        let mut t = RenderTree::new();
        let b = boxed(
            &mut t,
            BoxConstraints::tight(Size::new(50.0, 60.0)),
            Some(Size::new(1.0, 1.0)),
        );
        let c = t.first_child(b).unwrap();
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(50.0, 60.0))
        );
        assert_eq!(t.size(c), Some(Size::new(50.0, 60.0)));
        assert_eq!(
            t.constraints(c),
            Some(BoxConstraints::tight(Size::new(50.0, 60.0)))
        );
        assert_eq!(t.offset(c), Some(Offset::ZERO));
        // The child got tight constraints, so it is a relayout boundary.
        assert!(t.is_relayout_boundary(c));
    }

    #[test]
    fn loose_extra_constraints_cap_the_child() {
        let mut t = RenderTree::new();
        let b = boxed(
            &mut t,
            BoxConstraints::new(0.0, 40.0, 0.0, 30.0),
            Some(Size::new(100.0, 10.0)),
        );
        assert_eq!(t.layout(b, BoxConstraints::UNBOUNDED), Ok(Size::new(40.0, 10.0)));
        // Bigger incoming minimums push the child up.
        assert_eq!(
            t.layout(b, BoxConstraints::new(60.0, 200.0, 20.0, 200.0)),
            Ok(Size::new(60.0, 20.0))
        );
    }

    #[test]
    fn invalid_extra_constraints_are_reported_and_recovered() {
        let mut t = RenderTree::new();
        // min > max: `enforce` keeps them non-normalized.
        let extra = BoxConstraints::new(30.0, 10.0, 0.0, 10.0);
        let b = boxed(&mut t, extra, Some(Size::new(20.0, 5.0)));
        let c = t.first_child(b).unwrap();
        let result = t.layout(b, BoxConstraints::UNBOUNDED);
        assert_eq!(
            result,
            Err(LayoutError::ConstraintsNotNormalized {
                id: c,
                constraints: extra,
            })
        );
        // The child was laid out with the normalized constraints (30..30, 0..10).
        assert_eq!(t.size(c), Some(Size::new(30.0, 5.0)));
        assert_eq!(t.size(b), Some(Size::new(30.0, 5.0)));

        // Without a child the box must not panic, and returns a valid size.
        let lone = boxed(&mut t, extra, None);
        assert_eq!(
            t.layout(lone, BoxConstraints::UNBOUNDED),
            Ok(Size::new(30.0, 0.0))
        );
        let nan = boxed(&mut t, BoxConstraints::new(f64::NAN, 10.0, 0.0, f64::NAN), None);
        // Any size is acceptable for NaN bounds as long as it fits the incoming constraints.
        let outer = BoxConstraints::loose(Size::new(50.0, 50.0));
        let size = t.layout(nan, outer).unwrap();
        assert!(size.is_finite() && outer.is_satisfied_by(size));
    }

    fn intrinsics(t: &mut RenderTree, extra: BoxConstraints, with_child: bool, arg: f64) -> [f64; 4] {
        let b = t.insert(RenderConstrainedBox::new(extra));
        if with_child {
            // Ten words 10 wide, lines 5 tall.
            let c = t.insert(crate::test_support::TextLike::new(10.0, 10.0, 5.0));
            t.append_child(b, c).unwrap();
        }
        [
            t.min_intrinsic_width(b, arg),
            t.max_intrinsic_width(b, arg),
            t.min_intrinsic_height(b, arg),
            t.max_intrinsic_height(b, arg),
        ]
    }

    #[test]
    fn intrinsics_follow_flutter() {
        let mut t = RenderTree::new();
        // A bounded tight width answers alone; heights come from the child at
        // the same width (25: 2 words a line, 5 lines).
        assert_eq!(
            intrinsics(&mut t, BoxConstraints::tight_for(Some(50.0), None), true, 25.0),
            [50.0, 50.0, 25.0, 25.0]
        );
        // Loose extra constraints clamp the child's answers.
        assert_eq!(
            intrinsics(&mut t, BoxConstraints::new(20.0, 40.0, 0.0, 12.0), true, 25.0),
            [20.0, 40.0, 12.0, 12.0]
        );
        assert_eq!(
            intrinsics(&mut t, BoxConstraints::new(20.0, 40.0, 0.0, 12.0), true, 100.0),
            [20.0, 40.0, 5.0, 5.0]
        );
        // An infinite minimum width leaves the child's widths unclamped.
        assert_eq!(
            intrinsics(&mut t, BoxConstraints::expand(None, Some(30.0)), true, 25.0),
            [10.0, 100.0, 30.0, 30.0]
        );
        assert_eq!(
            intrinsics(&mut t, BoxConstraints::expand(None, None), false, 25.0),
            [0.0, 0.0, 0.0, 0.0]
        );
        // Without a child, zero clamped into the extra constraints.
        assert_eq!(
            intrinsics(&mut t, BoxConstraints::new(5.0, 15.0, 7.0, 9.0), false, 25.0),
            [5.0, 5.0, 7.0, 7.0]
        );
    }
}
