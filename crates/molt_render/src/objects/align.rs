//! [`RenderPositionedBox`].

use molt_core::{Alignment, BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy;

/// Where a child of `child_size` goes inside a parent of `size`, as
/// Flutter's `RenderAligningShiftedBox.alignChild` computes it:
/// `alignment.alongOffset(size - childSize)`.
pub(crate) fn aligned_offset(alignment: Alignment, size: Size, child_size: Size) -> Offset {
    alignment.along_offset(Offset::new(
        size.width - child_size.width,
        size.height - child_size.height,
    ))
}

/// Positions its child by an [`Alignment`], like Flutter's
/// `RenderPositionedBox` (the render object behind `Align` and `Center`).
///
/// The child is laid out with the incoming constraints loosened. On each
/// axis the box shrink-wraps the child when that axis has a size factor or
/// is unbounded: its extent is the child's times the factor (1 when there is
/// no factor). Otherwise it expands to the largest allowed extent. Without a
/// child, a shrink-wrapping axis takes the smallest allowed extent.
///
/// Only the first child is laid out.
///
/// As in Flutter, the intrinsic sizes are the child's times the matching
/// factor (the factor ignores the other axis's argument), dry layout runs
/// the same sizing as layout, and the baseline is the child's plus its
/// offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderPositionedBox {
    /// Where the child goes inside the box.
    pub alignment: Alignment,
    /// When set, the width is the child's width times this factor. Must be
    /// non-negative.
    pub width_factor: Option<f64>,
    /// When set, the height is the child's height times this factor. Must
    /// be non-negative.
    pub height_factor: Option<f64>,
}

impl RenderPositionedBox {
    /// Creates a box that aligns its child by `alignment` and has no size
    /// factors.
    pub const fn new(alignment: Alignment) -> Self {
        Self {
            alignment,
            width_factor: None,
            height_factor: None,
        }
    }

    /// Creates a box that centers its child, like Flutter's `Center`.
    pub const fn center() -> Self {
        Self::new(Alignment::CENTER)
    }

    /// Sets both size factors.
    pub const fn with_factors(mut self, width_factor: Option<f64>, height_factor: Option<f64>) -> Self {
        self.width_factor = width_factor;
        self.height_factor = height_factor;
        self
    }
}

impl Default for RenderPositionedBox {
    /// Centered, with no size factors, like Flutter's `Align` defaults.
    fn default() -> Self {
        Self::center()
    }
}

impl RenderObject for RenderPositionedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return self.size_for(constraints, None);
        };
        let child_size = ctx.layout_child(child, constraints.loosen());
        let size = self.size_for(constraints, Some(child_size));
        ctx.position_child(child, aligned_offset(self.alignment, size, child_size));
        size
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_min_intrinsic_width(ctx, height) * self.width_factor.unwrap_or(1.0)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_max_intrinsic_width(ctx, height) * self.width_factor.unwrap_or(1.0)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_min_intrinsic_height(ctx, width) * self.height_factor.unwrap_or(1.0)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_max_intrinsic_height(ctx, width) * self.height_factor.unwrap_or(1.0)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let child_size = ctx
            .child()
            .map(|child| ctx.child_dry_layout(child, constraints.loosen()));
        self.size_for(constraints, child_size)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::shifted_baseline(ctx, baseline)
    }
}

impl RenderPositionedBox {
    /// The box's size for a child of `child_size`, or with no child. Shared
    /// by layout and dry layout.
    fn size_for(&self, constraints: BoxConstraints, child_size: Option<Size>) -> Size {
        let shrink_wrap_width = self.width_factor.is_some() || constraints.max_width == f64::INFINITY;
        let shrink_wrap_height = self.height_factor.is_some() || constraints.max_height == f64::INFINITY;
        // Without a child a shrink-wrapping axis wants zero, factor or not.
        let wanted = |shrink_wrap: bool, child: Option<f64>, factor: Option<f64>| match (shrink_wrap, child) {
            (false, _) => f64::INFINITY,
            (true, None) => 0.0,
            (true, Some(extent)) => extent * factor.unwrap_or(1.0),
        };
        constraints.constrain(Size::new(
            wanted(shrink_wrap_width, child_size.map(|s| s.width), self.width_factor),
            wanted(
                shrink_wrap_height,
                child_size.map(|s| s.height),
                self.height_factor,
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixed, Probe, counter, fill};
    use crate::{RenderId, RenderTree};
    use molt_core::{Color, Rect};

    fn aligned(
        t: &mut RenderTree,
        obj: RenderPositionedBox,
        child: Option<Size>,
    ) -> (RenderId, Option<RenderId>) {
        let b = t.insert(obj);
        let c = child.map(|preferred| {
            let c = t.insert(Fixed::new(preferred, counter()));
            t.append_child(b, c).unwrap();
            c
        });
        (b, c)
    }

    #[test]
    fn each_alignment_places_the_child() {
        // Box 100 x 50, child 20 x 10: free space 80 x 40.
        let cases = [
            (Alignment::TOP_LEFT, 0.0, 0.0),
            (Alignment::TOP_CENTER, 40.0, 0.0),
            (Alignment::TOP_RIGHT, 80.0, 0.0),
            (Alignment::CENTER_LEFT, 0.0, 20.0),
            (Alignment::CENTER, 40.0, 20.0),
            (Alignment::CENTER_RIGHT, 80.0, 20.0),
            (Alignment::BOTTOM_LEFT, 0.0, 40.0),
            (Alignment::BOTTOM_CENTER, 40.0, 40.0),
            (Alignment::BOTTOM_RIGHT, 80.0, 40.0),
        ];
        for (alignment, x, y) in cases {
            let mut t = RenderTree::new();
            let (b, c) = aligned(
                &mut t,
                RenderPositionedBox::new(alignment),
                Some(Size::new(20.0, 10.0)),
            );
            let c = c.unwrap();
            assert_eq!(
                t.layout(b, BoxConstraints::loose(Size::new(100.0, 50.0))),
                Ok(Size::new(100.0, 50.0))
            );
            assert_eq!(t.offset(c), Some(Offset::new(x, y)), "{alignment:?}");
            assert_eq!(t.size(c), Some(Size::new(20.0, 10.0)));
        }
    }

    #[test]
    fn non_unit_alignment() {
        let mut t = RenderTree::new();
        let (b, c) = aligned(
            &mut t,
            RenderPositionedBox::new(Alignment::new(0.5, -0.5)),
            Some(Size::new(20.0, 10.0)),
        );
        t.layout(b, BoxConstraints::tight(Size::new(100.0, 50.0)))
            .unwrap();
        // (40 + 0.5 * 40, 20 - 0.5 * 20)
        assert_eq!(t.offset(c.unwrap()), Some(Offset::new(60.0, 10.0)));
    }

    #[test]
    fn child_gets_loosened_constraints() {
        let mut t = RenderTree::new();
        let (b, c) = aligned(&mut t, RenderPositionedBox::center(), Some(Size::new(20.0, 10.0)));
        let c = c.unwrap();
        assert_eq!(
            t.layout(b, BoxConstraints::tight(Size::new(60.0, 40.0))),
            Ok(Size::new(60.0, 40.0))
        );
        assert_eq!(
            t.constraints(c),
            Some(BoxConstraints::loose(Size::new(60.0, 40.0)))
        );
        assert_eq!(t.size(c), Some(Size::new(20.0, 10.0)));
        assert_eq!(t.offset(c), Some(Offset::new(20.0, 15.0)));
    }

    #[test]
    fn factors_shrink_wrap() {
        let mut t = RenderTree::new();
        let (b, c) = aligned(
            &mut t,
            RenderPositionedBox::center().with_factors(Some(2.0), Some(1.5)),
            Some(Size::new(20.0, 10.0)),
        );
        let c = c.unwrap();
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(40.0, 15.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(10.0, 2.5)));

        // Only one factor: the other axis expands.
        t.update::<RenderPositionedBox>(b, |o| o.height_factor = None);
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(40.0, 100.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(10.0, 45.0)));

        // The result is still clamped by the constraints.
        t.update::<RenderPositionedBox>(b, |o| o.width_factor = Some(10.0));
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(100.0, 100.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(40.0, 45.0)));

        // A factor below 1 makes the box smaller than its child; the
        // child overflows evenly when centered.
        t.update::<RenderPositionedBox>(b, |o| o.width_factor = Some(0.5));
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 100.0))),
            Ok(Size::new(10.0, 100.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(-5.0, 45.0)));
    }

    #[test]
    fn factors_respect_min_constraints() {
        let mut t = RenderTree::new();
        let (b, _) = aligned(
            &mut t,
            RenderPositionedBox::center().with_factors(Some(1.0), Some(1.0)),
            Some(Size::new(20.0, 10.0)),
        );
        assert_eq!(
            t.layout(b, BoxConstraints::new(30.0, 100.0, 0.0, 100.0)),
            Ok(Size::new(30.0, 10.0))
        );
    }

    #[test]
    fn unbounded_axes_shrink_wrap() {
        let mut t = RenderTree::new();
        let (b, c) = aligned(
            &mut t,
            RenderPositionedBox::new(Alignment::BOTTOM_RIGHT),
            Some(Size::new(20.0, 10.0)),
        );
        let c = c.unwrap();
        assert_eq!(t.layout(b, BoxConstraints::UNBOUNDED), Ok(Size::new(20.0, 10.0)));
        assert_eq!(t.offset(c), Some(Offset::ZERO));

        // Unbounded width only.
        assert_eq!(
            t.layout(b, BoxConstraints::new(0.0, f64::INFINITY, 0.0, 50.0)),
            Ok(Size::new(20.0, 50.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(0.0, 40.0)));
        assert_eq!(
            t.constraints(c),
            Some(BoxConstraints::new(0.0, f64::INFINITY, 0.0, 50.0))
        );

        // Unbounded height with a width factor.
        t.update::<RenderPositionedBox>(b, |o| o.width_factor = Some(3.0));
        assert_eq!(
            t.layout(b, BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY)),
            Ok(Size::new(60.0, 10.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(40.0, 0.0)));
    }

    #[test]
    fn no_child() {
        let mut t = RenderTree::new();
        let (b, _) = aligned(&mut t, RenderPositionedBox::center(), None);
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 50.0))),
            Ok(Size::new(100.0, 50.0))
        );
        assert_eq!(t.layout(b, BoxConstraints::UNBOUNDED), Ok(Size::ZERO));
        assert_eq!(
            t.layout(b, BoxConstraints::new(5.0, f64::INFINITY, 0.0, 50.0)),
            Ok(Size::new(5.0, 50.0))
        );
        t.update::<RenderPositionedBox>(b, |o| o.height_factor = Some(2.0));
        assert_eq!(
            t.layout(b, BoxConstraints::new(0.0, 100.0, 7.0, 50.0)),
            Ok(Size::new(100.0, 7.0))
        );
    }

    #[test]
    fn paints_and_hit_tests_the_child_at_its_offset() {
        let mut t = RenderTree::new();
        let b = t.insert(RenderPositionedBox::center());
        let c = t.insert(Probe::new(Size::new(20.0, 10.0), Color::RED, counter()));
        t.append_child(b, c).unwrap();
        t.layout(b, BoxConstraints::tight(Size::new(100.0, 50.0)))
            .unwrap();
        assert_eq!(
            t.paint(b).unwrap().ops(),
            &[fill(Rect::from_ltwh(40.0, 20.0, 20.0, 10.0), Color::RED)]
        );
        let hit = t.hit_test(b, Offset::new(45.0, 25.0));
        assert_eq!(hit.path(), [c, b]);
        assert_eq!(hit.entries[0].local_position, Offset::new(5.0, 5.0));
        // Inside the box but outside the child: the box itself is transparent.
        assert!(t.hit_test(b, Offset::new(5.0, 5.0)).is_empty());
    }
}
