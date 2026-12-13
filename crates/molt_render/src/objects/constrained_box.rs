//! [`RenderConstrainedBox`].

use molt_core::{BoxConstraints, Offset, Size};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;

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
}
