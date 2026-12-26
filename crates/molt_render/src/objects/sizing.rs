//! Single-child objects that size or resize their child:
//! [`RenderLimitedBox`], [`RenderAspectRatio`],
//! [`RenderFractionallySizedBox`], [`RenderConstrainedOverflowBox`],
//! [`RenderSizedOverflowBox`] and [`RenderOffstage`].

use molt_core::{Alignment, BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::align::aligned_offset;
use crate::objects::proxy::{self, proxy_layout};
use crate::paint::PaintCtx;

/// The size the tree will actually keep for a returned `size`: `size` when
/// it is finite, otherwise the smallest size `constraints` allow, which is
/// what [`LayoutError::NonFiniteSize`](crate::LayoutError::NonFiniteSize)
/// recovery substitutes. Used to lay out and place children sensibly while
/// the bad size is still returned and reported.
fn recovered_size(size: Size, constraints: BoxConstraints) -> Size {
    if size.is_finite() {
        size
    } else {
        let smallest = constraints.smallest();
        Size::new(
            if smallest.width.is_finite() {
                smallest.width
            } else {
                0.0
            },
            if smallest.height.is_finite() {
                smallest.height
            } else {
                0.0
            },
        )
    }
}

// ---------------------------------------------------------------------------
// RenderLimitedBox
// ---------------------------------------------------------------------------

/// Caps its child's size, but only on axes where the incoming constraints
/// are unbounded, like Flutter's `RenderLimitedBox` (behind `LimitedBox`).
///
/// On a bounded axis the constraints pass through unchanged. On an
/// unbounded one the maximum becomes the limit, clamped into the incoming
/// range. Without a child the box takes the smallest size those limited
/// constraints allow. Only the first child is laid out.
///
/// Intrinsic sizes and the baseline are the child's, as in Flutter. Dry
/// layout runs the same sizing as layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLimitedBox {
    /// The maximum width used when the incoming width is unbounded.
    pub max_width: f64,
    /// The maximum height used when the incoming height is unbounded.
    pub max_height: f64,
}

impl RenderLimitedBox {
    /// Creates a limited box. Pass `f64::INFINITY` to leave an axis alone.
    pub const fn new(max_width: f64, max_height: f64) -> Self {
        Self {
            max_width,
            max_height,
        }
    }

    /// Flutter's `_limitConstraints`.
    fn limit_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        BoxConstraints::new(
            constraints.min_width,
            if constraints.has_bounded_width() {
                constraints.max_width
            } else {
                constraints.constrain_width(self.max_width)
            },
            constraints.min_height,
            if constraints.has_bounded_height() {
                constraints.max_height
            } else {
                constraints.constrain_height(self.max_height)
            },
        )
    }
}

impl Default for RenderLimitedBox {
    /// No limits, like Flutter's `LimitedBox` defaults.
    fn default() -> Self {
        Self::new(f64::INFINITY, f64::INFINITY)
    }
}

impl RenderObject for RenderLimitedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let limited = self.limit_constraints(constraints);
        match ctx.child() {
            Some(child) => {
                let child_size = ctx.layout_child(child, limited);
                ctx.position_child(child, Offset::ZERO);
                constraints.constrain(child_size)
            }
            None => limited.constrain(Size::ZERO),
        }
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
        let limited = self.limit_constraints(constraints);
        match ctx.child() {
            Some(child) => constraints.constrain(ctx.child_dry_layout(child, limited)),
            None => limited.constrain(Size::ZERO),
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

// ---------------------------------------------------------------------------
// RenderAspectRatio
// ---------------------------------------------------------------------------

/// Sizes itself, and its child tightly, to a width-to-height ratio, like
/// Flutter's `RenderAspectRatio` (behind `AspectRatio`).
///
/// Starting from the largest allowed width (or, when the width is
/// unbounded, the largest allowed height), the size is adjusted against each
/// bound in turn: maximum width, maximum height, minimum width, minimum
/// height. If no size satisfies both the ratio and the constraints, the last
/// candidate is clamped into the constraints and the ratio is not met. Tight
/// constraints are taken as they are.
///
/// `aspect_ratio` must be positive and finite, and at least one axis of the
/// incoming constraints must be bounded. Flutter asserts both. Here a
/// violation that yields an infinite or NaN size is reported by the tree as
/// a [`LayoutError`](crate::LayoutError), and the child is laid out at the
/// smallest allowed size.
///
/// The intrinsic sizes follow Flutter: given a finite height the width is
/// that height times the ratio, given a finite width the height is that
/// width divided by it, and otherwise the child answers. Dry layout is the
/// same size computation as layout. The baseline is the child's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderAspectRatio {
    /// Width divided by height.
    pub aspect_ratio: f64,
}

impl RenderAspectRatio {
    /// Creates an aspect ratio box.
    pub const fn new(aspect_ratio: f64) -> Self {
        Self { aspect_ratio }
    }

    /// Flutter's `_applyAspectRatio`.
    fn apply_aspect_ratio(self, constraints: BoxConstraints) -> Size {
        if constraints.is_tight() {
            return constraints.smallest();
        }
        let ratio = self.aspect_ratio;
        let mut width = constraints.max_width;
        let mut height;
        if width.is_finite() {
            height = width / ratio;
        } else {
            height = constraints.max_height;
            width = height * ratio;
        }
        if width > constraints.max_width {
            width = constraints.max_width;
            height = width / ratio;
        }
        if height > constraints.max_height {
            height = constraints.max_height;
            width = height * ratio;
        }
        if width < constraints.min_width {
            width = constraints.min_width;
            height = width / ratio;
        }
        if height < constraints.min_height {
            height = constraints.min_height;
            width = height * ratio;
        }
        constraints.constrain(Size::new(width, height))
    }
}

impl RenderObject for RenderAspectRatio {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let size = self.apply_aspect_ratio(constraints);
        if let Some(child) = ctx.child() {
            let child_size = recovered_size(size, constraints);
            ctx.layout_child(child, BoxConstraints::tight(child_size));
            ctx.position_child(child, Offset::ZERO);
        }
        size
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        if height.is_finite() {
            return height * self.aspect_ratio;
        }
        proxy::proxy_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        if height.is_finite() {
            return height * self.aspect_ratio;
        }
        proxy::proxy_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        if width.is_finite() {
            return width / self.aspect_ratio;
        }
        proxy::proxy_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        if width.is_finite() {
            return width / self.aspect_ratio;
        }
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        // Recovered as the tree recovers a non-finite layout size, so dry and
        // real layout still agree when the constraints are fully unbounded.
        recovered_size(self.apply_aspect_ratio(constraints), constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }
}

// ---------------------------------------------------------------------------
// RenderFractionallySizedBox
// ---------------------------------------------------------------------------

/// Sizes its child to a fraction of the incoming maximum size and aligns
/// it, like Flutter's `RenderFractionallySizedOverflowBox` (behind
/// `FractionallySizedBox`).
///
/// On an axis with a factor the child gets a tight extent of the incoming
/// maximum times the factor. On an axis without one it gets the incoming
/// range. The box itself takes the child's size clamped into the incoming
/// constraints, so a factor above 1 makes the child overflow. The overflow
/// is painted, not clipped. Without a child the box takes the smallest size
/// the child would have been allowed, clamped into the incoming constraints.
///
/// A factor on an unbounded axis asks for an infinite child, which the tree
/// reports as a [`LayoutError`](crate::LayoutError), as Flutter asserts.
/// Only the first child is laid out.
///
/// The intrinsic sizes follow Flutter: the child is asked at the argument
/// times the other axis's factor, and its answer is divided by this axis's
/// factor (a missing factor is 1). Dry layout runs the same sizing as
/// layout. The baseline is the child's plus its offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderFractionallySizedBox {
    /// The child's width as a fraction of the incoming maximum width. Must
    /// be non-negative.
    pub width_factor: Option<f64>,
    /// The child's height as a fraction of the incoming maximum height.
    /// Must be non-negative.
    pub height_factor: Option<f64>,
    /// Where the child goes inside the box.
    pub alignment: Alignment,
}

impl RenderFractionallySizedBox {
    /// Creates a fractionally sized box that centers its child.
    pub const fn new(width_factor: Option<f64>, height_factor: Option<f64>) -> Self {
        Self {
            width_factor,
            height_factor,
            alignment: Alignment::CENTER,
        }
    }

    /// Sets the alignment.
    pub const fn with_alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Flutter's `_getInnerConstraints`.
    fn inner_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        let (min_width, max_width) = match self.width_factor {
            Some(factor) => {
                let width = constraints.max_width * factor;
                (width, width)
            }
            None => (constraints.min_width, constraints.max_width),
        };
        let (min_height, max_height) = match self.height_factor {
            Some(factor) => {
                let height = constraints.max_height * factor;
                (height, height)
            }
            None => (constraints.min_height, constraints.max_height),
        };
        BoxConstraints::new(min_width, max_width, min_height, max_height)
    }
}

impl RenderObject for RenderFractionallySizedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let inner = self.inner_constraints(constraints);
        let Some(child) = ctx.child() else {
            return constraints.constrain(inner.normalize().constrain(Size::ZERO));
        };
        let child_size = ctx.layout_child(child, inner);
        let size = constraints.constrain(child_size);
        ctx.position_child(child, aligned_offset(self.alignment, size, child_size));
        size
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let child = proxy::proxy_min_intrinsic_width(ctx, height * self.height_factor.unwrap_or(1.0));
        unscale(child, self.width_factor)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let child = proxy::proxy_max_intrinsic_width(ctx, height * self.height_factor.unwrap_or(1.0));
        unscale(child, self.width_factor)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let child = proxy::proxy_min_intrinsic_height(ctx, width * self.width_factor.unwrap_or(1.0));
        unscale(child, self.height_factor)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let child = proxy::proxy_max_intrinsic_height(ctx, width * self.width_factor.unwrap_or(1.0));
        unscale(child, self.height_factor)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let inner = self.inner_constraints(constraints);
        match ctx.child() {
            // Normalized as in `perform_layout`, where `layout_child` normalizes.
            Some(child) => constraints.constrain(ctx.child_dry_layout(child, inner.normalize())),
            None => constraints.constrain(inner.normalize().constrain(Size::ZERO)),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::shifted_baseline(ctx, baseline)
    }
}

/// A child's intrinsic extent divided by `factor` (1 when `None`), as
/// Flutter's `RenderFractionallySizedOverflowBox` computes its own. A zero
/// factor over a zero extent, which Flutter would assert on, gives zero
/// rather than NaN.
fn unscale(extent: f64, factor: Option<f64>) -> f64 {
    let result = extent / factor.unwrap_or(1.0);
    if result.is_nan() { 0.0 } else { result }
}

// ---------------------------------------------------------------------------
// RenderConstrainedOverflowBox
// ---------------------------------------------------------------------------

/// Gives its child different constraints from the ones it gets, possibly
/// letting the child overflow, like Flutter's `RenderConstrainedOverflowBox`
/// (behind `OverflowBox`) with the default `OverflowBoxFit.max`.
///
/// Each bound that is set replaces the matching incoming bound for the
/// child. The box itself always takes the largest allowed size, so the
/// incoming constraints must be bounded (an infinite size is reported by
/// the tree as a [`LayoutError`](crate::LayoutError), as Flutter asserts).
/// The child is aligned inside it and any overflow is painted, not clipped.
/// Only the first child is laid out.
///
/// As in Flutter, the intrinsic sizes are the child's, dry layout is the
/// largest allowed size, and the baseline is the child's plus its offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderConstrainedOverflowBox {
    /// The child's minimum width, or the incoming one when `None`.
    pub min_width: Option<f64>,
    /// The child's maximum width, or the incoming one when `None`.
    pub max_width: Option<f64>,
    /// The child's minimum height, or the incoming one when `None`.
    pub min_height: Option<f64>,
    /// The child's maximum height, or the incoming one when `None`.
    pub max_height: Option<f64>,
    /// Where the child goes inside the box.
    pub alignment: Alignment,
}

impl RenderConstrainedOverflowBox {
    /// Creates an overflow box that overrides no bounds and centers its
    /// child.
    pub const fn new() -> Self {
        Self {
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            alignment: Alignment::CENTER,
        }
    }

    /// Sets the width bounds.
    pub const fn with_width(mut self, min_width: Option<f64>, max_width: Option<f64>) -> Self {
        self.min_width = min_width;
        self.max_width = max_width;
        self
    }

    /// Sets the height bounds.
    pub const fn with_height(mut self, min_height: Option<f64>, max_height: Option<f64>) -> Self {
        self.min_height = min_height;
        self.max_height = max_height;
        self
    }

    /// Sets the alignment.
    pub const fn with_alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Flutter's `_getInnerConstraints` for `OverflowBoxFit.max`.
    fn inner_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        BoxConstraints::new(
            self.min_width.unwrap_or(constraints.min_width),
            self.max_width.unwrap_or(constraints.max_width),
            self.min_height.unwrap_or(constraints.min_height),
            self.max_height.unwrap_or(constraints.max_height),
        )
    }
}

impl Default for RenderConstrainedOverflowBox {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderObject for RenderConstrainedOverflowBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let size = constraints.biggest();
        if let Some(child) = ctx.child() {
            // Non-normalized inner constraints are reported by `layout_child`.
            let child_size = ctx.layout_child(child, self.inner_constraints(constraints));
            let placed_in = recovered_size(size, constraints);
            ctx.position_child(child, aligned_offset(self.alignment, placed_in, child_size));
        }
        size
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

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        // Recovered as the tree recovers a non-finite layout size.
        recovered_size(constraints.biggest(), constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::shifted_baseline(ctx, baseline)
    }
}

// ---------------------------------------------------------------------------
// RenderSizedOverflowBox
// ---------------------------------------------------------------------------

/// Takes a requested size, as far as the constraints allow, while its child
/// is laid out with the incoming constraints and aligned inside it, like
/// Flutter's `RenderSizedOverflowBox` (behind `SizedOverflowBox`).
///
/// The child may be larger than the box and overflow it. The overflow is
/// painted, not clipped. Only the first child is laid out.
///
/// As in Flutter, the intrinsic sizes are the requested size, whatever the
/// child, and dry layout is the requested size within the constraints. The
/// baseline is the child's plus its offset. Flutter returns the child's
/// baseline without the offset, which misplaces it when the child is not
/// aligned to the top; molt adds the offset, as for every shifted box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderSizedOverflowBox {
    /// The size this box would like to be.
    pub requested_size: Size,
    /// Where the child goes inside the box.
    pub alignment: Alignment,
}

impl RenderSizedOverflowBox {
    /// Creates a sized overflow box that centers its child.
    pub const fn new(requested_size: Size) -> Self {
        Self {
            requested_size,
            alignment: Alignment::CENTER,
        }
    }

    /// Sets the alignment.
    pub const fn with_alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }
}

impl RenderObject for RenderSizedOverflowBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let size = constraints.constrain(self.requested_size);
        if let Some(child) = ctx.child() {
            let child_size = ctx.layout_child(child, constraints);
            ctx.position_child(child, aligned_offset(self.alignment, size, child_size));
        }
        size
    }

    fn compute_min_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        self.requested_size.width
    }

    fn compute_max_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        self.requested_size.width
    }

    fn compute_min_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        self.requested_size.height
    }

    fn compute_max_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        self.requested_size.height
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.constrain(self.requested_size)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::shifted_baseline(ctx, baseline)
    }
}

// ---------------------------------------------------------------------------
// RenderOffstage
// ---------------------------------------------------------------------------

/// Lays its child out but can hide it, like Flutter's `RenderOffstage`
/// (behind `Offstage`).
///
/// When `offstage` is true the box takes the smallest allowed size, still
/// lays its child out with the incoming constraints (without depending on
/// the child's size), and paints and hit tests nothing. When false it
/// behaves like a plain pass-through box. Only the first child is laid out.
///
/// As in Flutter, while offstage every intrinsic size is zero, dry layout
/// is the smallest allowed size and there is no baseline. Onstage all of
/// them are the child's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOffstage {
    /// Whether the child is hidden.
    pub offstage: bool,
}

impl RenderOffstage {
    /// Creates an offstage box.
    pub const fn new(offstage: bool) -> Self {
        Self { offstage }
    }
}

impl Default for RenderOffstage {
    /// Hidden, like Flutter's `Offstage` default.
    fn default() -> Self {
        Self::new(true)
    }
}

impl RenderObject for RenderOffstage {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        if !self.offstage {
            return proxy_layout(ctx, constraints);
        }
        if let Some(child) = ctx.child() {
            ctx.layout_child_ignoring_size(child, constraints);
            ctx.position_child(child, Offset::ZERO);
        }
        constraints.smallest()
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if !self.offstage {
            ctx.paint_children(offset);
        }
    }

    /// Flutter's `RenderOffstage.visitChildrenForSemantics`: an offstage
    /// child is left out.
    fn visit_children_for_semantics(
        &self,
        ctx: &crate::semantics::SemanticsCtx<'_>,
        visit: &mut dyn FnMut(crate::tree::RenderId),
    ) {
        if self.offstage {
            return;
        }
        for child in ctx.children() {
            visit(child);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if self.offstage || !ctx.size().contains(position) {
            return false;
        }
        let hit = ctx.hit_test_children(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        if self.offstage {
            return 0.0;
        }
        proxy::proxy_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        if self.offstage {
            return 0.0;
        }
        proxy::proxy_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        if self.offstage {
            return 0.0;
        }
        proxy::proxy_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        if self.offstage {
            return 0.0;
        }
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        if self.offstage {
            return constraints.smallest();
        }
        proxy::proxy_dry_layout(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        if self.offstage {
            return None;
        }
        proxy::proxy_baseline(ctx, baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixed, Probe, counter, fill};
    use crate::{LayoutError, RenderId, RenderTree};
    use molt_core::{Color, Rect};
    use molt_paint::DisplayList;

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));

    /// Inserts `obj` with an optional `Fixed` child preferring `child`.
    fn with_child(t: &mut RenderTree, obj: impl RenderObject, child: Option<Size>) -> (RenderId, RenderId) {
        let b = t.insert(obj);
        let c = t.insert(Fixed::new(child.unwrap_or(Size::ZERO), counter()));
        if child.is_some() {
            t.append_child(b, c).unwrap();
        }
        (b, c)
    }

    // ----- RenderLimitedBox -----

    #[test]
    fn limited_box_passes_bounded_constraints_through() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderLimitedBox::new(50.0, 30.0),
            Some(Size::new(200.0, 200.0)),
        );
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::new(100.0, 100.0)));
        assert_eq!(t.constraints(c), Some(LOOSE_100));
        assert_eq!(t.offset(c), Some(Offset::ZERO));
    }

    #[test]
    fn limited_box_caps_unbounded_axes() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderLimitedBox::new(50.0, 30.0),
            Some(Size::new(200.0, 200.0)),
        );
        assert_eq!(t.layout(b, BoxConstraints::UNBOUNDED), Ok(Size::new(50.0, 30.0)));
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 50.0, 0.0, 30.0)));

        // Only the unbounded axis is capped.
        assert_eq!(
            t.layout(b, BoxConstraints::new(0.0, 80.0, 0.0, f64::INFINITY)),
            Ok(Size::new(80.0, 30.0))
        );
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 80.0, 0.0, 30.0)));

        // A minimum above the limit wins over it.
        assert_eq!(
            t.layout(b, BoxConstraints::new(70.0, f64::INFINITY, 0.0, f64::INFINITY)),
            Ok(Size::new(70.0, 30.0))
        );
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(70.0, 70.0, 0.0, 30.0)));
    }

    #[test]
    fn limited_box_without_child() {
        let mut t = RenderTree::new();
        let (b, _) = with_child(&mut t, RenderLimitedBox::new(50.0, 30.0), None);
        assert_eq!(t.layout(b, BoxConstraints::UNBOUNDED), Ok(Size::ZERO));
        assert_eq!(
            t.layout(b, BoxConstraints::new(10.0, f64::INFINITY, 20.0, 40.0)),
            Ok(Size::new(10.0, 20.0))
        );
        let (d, c) = with_child(&mut t, RenderLimitedBox::default(), Some(Size::new(500.0, 400.0)));
        assert_eq!(
            t.layout(d, BoxConstraints::UNBOUNDED),
            Ok(Size::new(500.0, 400.0))
        );
        assert_eq!(t.constraints(c), Some(BoxConstraints::UNBOUNDED));
    }

    // ----- RenderAspectRatio -----

    fn aspect(
        ratio: f64,
        constraints: BoxConstraints,
    ) -> (Result<Size, LayoutError>, Option<BoxConstraints>) {
        let mut t = RenderTree::new();
        let (b, c) = with_child(&mut t, RenderAspectRatio::new(ratio), Some(Size::new(1.0, 1.0)));
        let result = t.layout(b, constraints);
        (result, t.constraints(c))
    }

    #[test]
    fn aspect_ratio_tight_constraints_win() {
        let tight = BoxConstraints::tight(Size::new(100.0, 100.0));
        assert_eq!(aspect(2.0, tight), (Ok(Size::new(100.0, 100.0)), Some(tight)));
    }

    #[test]
    fn aspect_ratio_loose_constraints() {
        // Flutter's doc example: ratio 2 in 0..100 x 0..100 is 100 x 50.
        assert_eq!(
            aspect(2.0, LOOSE_100),
            (
                Ok(Size::new(100.0, 50.0)),
                Some(BoxConstraints::tight(Size::new(100.0, 50.0)))
            )
        );
        // Ratio 0.5: 100 x 200 is too tall, so 50 x 100.
        assert_eq!(
            aspect(0.5, LOOSE_100),
            (
                Ok(Size::new(50.0, 100.0)),
                Some(BoxConstraints::tight(Size::new(50.0, 100.0)))
            )
        );
    }

    #[test]
    fn aspect_ratio_unbounded_width() {
        // Width is infinite, so start from the max height: 100 x 2 = 200.
        assert_eq!(
            aspect(2.0, BoxConstraints::new(0.0, f64::INFINITY, 0.0, 100.0)).0,
            Ok(Size::new(200.0, 100.0))
        );
    }

    #[test]
    fn aspect_ratio_unbounded_height() {
        assert_eq!(
            aspect(2.0, BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY)).0,
            Ok(Size::new(100.0, 50.0))
        );
        assert_eq!(
            aspect(16.0 / 9.0, BoxConstraints::new(0.0, 160.0, 0.0, f64::INFINITY)).0,
            Ok(Size::new(160.0, 90.0))
        );
    }

    #[test]
    fn aspect_ratio_min_constraints() {
        // A minimum height that can be met: 100 x 50 is too short, so
        // 80 high and 160 wide, which is too wide: clamped to 100 x 80.
        assert_eq!(
            aspect(2.0, BoxConstraints::new(0.0, 100.0, 80.0, 100.0)),
            (
                Ok(Size::new(100.0, 80.0)),
                Some(BoxConstraints::tight(Size::new(100.0, 80.0)))
            )
        );
        // Min width forces a violation: 100 x 200 -> 10 x 20 (max height)
        // -> 90 x 180 (min width), clamped to 90 x 20.
        assert_eq!(
            aspect(0.5, BoxConstraints::new(90.0, 100.0, 0.0, 20.0)).0,
            Ok(Size::new(90.0, 20.0))
        );
        // A minimum that can be met exactly.
        assert_eq!(
            aspect(2.0, BoxConstraints::new(0.0, 100.0, 40.0, 60.0)).0,
            Ok(Size::new(100.0, 50.0))
        );
        assert_eq!(
            aspect(2.0, BoxConstraints::new(0.0, 200.0, 60.0, 100.0)).0,
            Ok(Size::new(200.0, 100.0))
        );
    }

    #[test]
    fn aspect_ratio_without_child() {
        let mut t = RenderTree::new();
        let (b, _) = with_child(&mut t, RenderAspectRatio::new(4.0), None);
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::new(100.0, 25.0)));
    }

    #[test]
    fn aspect_ratio_fully_unbounded_is_reported() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(&mut t, RenderAspectRatio::new(2.0), Some(Size::new(1.0, 1.0)));
        assert_eq!(
            t.layout(b, BoxConstraints::UNBOUNDED),
            Err(LayoutError::NonFiniteSize {
                id: b,
                size: Size::INFINITE
            })
        );
        assert_eq!(t.size(b), Some(Size::ZERO));
        assert_eq!(t.constraints(c), Some(BoxConstraints::tight(Size::ZERO)));
    }

    // ----- RenderFractionallySizedBox -----

    #[test]
    fn fractionally_sized_box_scales_the_max() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderFractionallySizedBox::new(Some(0.5), None),
            Some(Size::new(30.0, 30.0)),
        );
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 80.0))),
            Ok(Size::new(50.0, 30.0))
        );
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(50.0, 50.0, 0.0, 80.0)));
        assert_eq!(t.offset(c), Some(Offset::ZERO));

        // Both factors under tight constraints: the child is smaller and centered.
        t.update::<RenderFractionallySizedBox>(b, |o| o.height_factor = Some(0.25));
        assert_eq!(
            t.layout(b, BoxConstraints::tight(Size::new(100.0, 80.0))),
            Ok(Size::new(100.0, 80.0))
        );
        assert_eq!(t.size(c), Some(Size::new(50.0, 20.0)));
        assert_eq!(t.offset(c), Some(Offset::new(25.0, 30.0)));

        t.update::<RenderFractionallySizedBox>(b, |o| o.alignment = Alignment::BOTTOM_RIGHT);
        t.layout(b, BoxConstraints::tight(Size::new(100.0, 80.0)))
            .unwrap();
        assert_eq!(t.offset(c), Some(Offset::new(50.0, 60.0)));
    }

    #[test]
    fn fractionally_sized_box_overflow() {
        let mut t = RenderTree::new();
        let b = t.insert(RenderFractionallySizedBox::new(Some(1.5), Some(2.0)));
        let c = t.insert(Probe::new(Size::ZERO, Color::RED, counter()));
        t.append_child(b, c).unwrap();
        assert_eq!(
            t.layout(b, BoxConstraints::tight(Size::new(100.0, 40.0))),
            Ok(Size::new(100.0, 40.0))
        );
        assert_eq!(t.size(c), Some(Size::new(150.0, 80.0)));
        assert_eq!(t.offset(c), Some(Offset::new(-25.0, -20.0)));
        // Overflow is painted, not clipped.
        assert_eq!(
            t.paint(b).unwrap().ops(),
            &[fill(Rect::from_ltwh(-25.0, -20.0, 150.0, 80.0), Color::RED)]
        );
        // Hit testing stays inside the box's own size.
        assert_eq!(t.hit_test(b, Offset::new(1.0, 1.0)).path(), [c, b]);
        assert!(t.hit_test(b, Offset::new(-10.0, 1.0)).is_empty());

        // Loose constraints: the box takes the child's size clamped.
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 40.0))),
            Ok(Size::new(100.0, 40.0))
        );
        assert_eq!(t.offset(c), Some(Offset::new(-25.0, -20.0)));
    }

    #[test]
    fn fractionally_sized_box_without_child() {
        let mut t = RenderTree::new();
        let (b, _) = with_child(
            &mut t,
            RenderFractionallySizedBox::new(Some(0.5), Some(0.25)),
            None,
        );
        assert_eq!(
            t.layout(b, BoxConstraints::loose(Size::new(100.0, 80.0))),
            Ok(Size::new(50.0, 20.0))
        );
        let (n, _) = with_child(&mut t, RenderFractionallySizedBox::new(None, None), None);
        assert_eq!(
            t.layout(n, BoxConstraints::new(10.0, 100.0, 5.0, 80.0)),
            Ok(Size::new(10.0, 5.0))
        );
    }

    // ----- RenderConstrainedOverflowBox -----

    #[test]
    fn constrained_overflow_box_overrides_bounds() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderConstrainedOverflowBox::new().with_width(Some(200.0), Some(200.0)),
            Some(Size::new(1.0, 1.0)),
        );
        assert_eq!(
            t.layout(b, BoxConstraints::tight(Size::new(100.0, 100.0))),
            Ok(Size::new(100.0, 100.0))
        );
        assert_eq!(
            t.constraints(c),
            Some(BoxConstraints::new(200.0, 200.0, 100.0, 100.0))
        );
        assert_eq!(t.size(c), Some(Size::new(200.0, 100.0)));
        assert_eq!(t.offset(c), Some(Offset::new(-50.0, 0.0)));
    }

    #[test]
    fn constrained_overflow_box_takes_the_biggest_size() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderConstrainedOverflowBox::new()
                .with_height(None, Some(10.0))
                .with_alignment(Alignment::TOP_LEFT),
            Some(Size::new(30.0, 30.0)),
        );
        // Loose incoming constraints: the box still takes the max size.
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::new(100.0, 100.0)));
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 100.0, 0.0, 10.0)));
        assert_eq!(t.size(c), Some(Size::new(30.0, 10.0)));
        assert_eq!(t.offset(c), Some(Offset::ZERO));

        t.update::<RenderConstrainedOverflowBox>(b, |o| o.alignment = Alignment::BOTTOM_RIGHT);
        t.layout(b, LOOSE_100).unwrap();
        assert_eq!(t.offset(c), Some(Offset::new(70.0, 90.0)));

        let (lone, _) = with_child(&mut t, RenderConstrainedOverflowBox::default(), None);
        assert_eq!(t.layout(lone, LOOSE_100), Ok(Size::new(100.0, 100.0)));
    }

    #[test]
    fn constrained_overflow_box_unbounded_is_reported() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderConstrainedOverflowBox::new().with_width(None, Some(40.0)),
            Some(Size::new(30.0, 20.0)),
        );
        assert_eq!(
            t.layout(b, BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY)),
            Err(LayoutError::NonFiniteSize {
                id: b,
                size: Size::new(100.0, f64::INFINITY)
            })
        );
        assert_eq!(t.size(c), Some(Size::new(30.0, 20.0)));
        // Placed as if the box had the size the tree recovers to (0 x 0).
        assert_eq!(t.offset(c), Some(Offset::new(-15.0, -10.0)));
    }

    // ----- RenderSizedOverflowBox -----

    #[test]
    fn sized_overflow_box() {
        let mut t = RenderTree::new();
        let (b, c) = with_child(
            &mut t,
            RenderSizedOverflowBox::new(Size::new(50.0, 40.0)),
            Some(Size::new(80.0, 80.0)),
        );
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::new(50.0, 40.0)));
        assert_eq!(t.constraints(c), Some(LOOSE_100));
        assert_eq!(t.size(c), Some(Size::new(80.0, 80.0)));
        assert_eq!(t.offset(c), Some(Offset::new(-15.0, -20.0)));

        t.update::<RenderSizedOverflowBox>(b, |o| o.alignment = Alignment::TOP_LEFT);
        t.layout(b, LOOSE_100).unwrap();
        assert_eq!(t.offset(c), Some(Offset::ZERO));

        // The requested size is clamped by the constraints.
        assert_eq!(
            t.layout(b, BoxConstraints::new(60.0, 100.0, 0.0, 30.0)),
            Ok(Size::new(60.0, 30.0))
        );
        let (lone, _) = with_child(
            &mut t,
            RenderSizedOverflowBox::new(Size::new(50.0, 40.0)).with_alignment(Alignment::BOTTOM_LEFT),
            None,
        );
        assert_eq!(
            t.layout(lone, BoxConstraints::UNBOUNDED),
            Ok(Size::new(50.0, 40.0))
        );
    }

    // ----- RenderOffstage -----

    fn offstage_tree(offstage: bool) -> (RenderTree, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let b = t.insert(RenderOffstage::new(offstage));
        let c = t.insert(Probe::new(Size::new(30.0, 20.0), Color::BLUE, counter()));
        t.append_child(b, c).unwrap();
        (t, b, c)
    }

    #[test]
    fn offstage_lays_out_the_child_but_takes_the_smallest_size() {
        let (mut t, b, c) = offstage_tree(true);
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::ZERO));
        assert_eq!(t.size(c), Some(Size::new(30.0, 20.0)));
        assert_eq!(t.constraints(c), Some(LOOSE_100));
        assert!(!t.needs_layout(c));
        // The parent does not depend on the child's size.
        assert!(t.is_relayout_boundary(c));
        assert_eq!(
            t.layout(b, BoxConstraints::new(5.0, 100.0, 7.0, 100.0)),
            Ok(Size::new(5.0, 7.0))
        );
    }

    #[test]
    fn offstage_paints_and_hit_tests_nothing() {
        let (mut t, b, _) = offstage_tree(true);
        t.layout(b, BoxConstraints::tight(Size::new(50.0, 50.0))).unwrap();
        assert_eq!(t.paint(b), Ok(DisplayList::new()));
        assert!(t.hit_test(b, Offset::new(5.0, 5.0)).is_empty());
    }

    #[test]
    fn onstage_passes_through() {
        let (mut t, b, c) = offstage_tree(false);
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::new(30.0, 20.0)));
        assert_eq!(
            t.paint(b).unwrap().ops(),
            &[fill(Rect::from_ltwh(0.0, 0.0, 30.0, 20.0), Color::BLUE)]
        );
        assert_eq!(t.hit_test(b, Offset::new(5.0, 5.0)).path(), [c, b]);
        assert!(t.hit_test(b, Offset::new(35.0, 5.0)).is_empty());

        // Toggling to offstage relayouts and hides it.
        t.update::<RenderOffstage>(b, |o| o.offstage = true);
        assert_eq!(t.layout(b, LOOSE_100), Ok(Size::ZERO));
        assert_eq!(t.paint(b), Ok(DisplayList::new()));
        // Without a child it is the smallest size either way.
        let lone = t.insert(RenderOffstage::new(false));
        assert_eq!(
            t.layout(lone, BoxConstraints::new(3.0, 10.0, 4.0, 10.0)),
            Ok(Size::new(3.0, 4.0))
        );
    }
}
