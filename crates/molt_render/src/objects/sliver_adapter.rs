//! Single-child slivers: [`RenderSliverToBoxAdapter`],
//! [`RenderSliverFillRemaining`] and [`RenderSliverPadding`], ported from
//! Flutter's `rendering/sliver.dart`, `sliver_fill.dart` and
//! `sliver_padding.dart`.

use molt_core::{AxisDirection, BoxConstraints, EdgeInsets, Offset, Size};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::paint::PaintCtx;
use crate::sliver::{LayoutProtocol, SliverConstraints, SliverGeometry};

/// The `perform_layout` body of a sliver: reports the misuse and takes the
/// smallest size.
pub(crate) fn sliver_box_misuse(ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
    ctx.report_wrong_protocol(LayoutProtocol::Sliver);
    let s = constraints.smallest();
    let fix = |v: f64| if v.is_finite() { v } else { 0.0 };
    Size::new(fix(s.width), fix(s.height))
}

/// The extent of `size` along the main axis of `constraints`.
fn main_extent(constraints: &SliverConstraints, size: Size) -> f64 {
    size.along(constraints.axis())
}

/// Positions a box child of a single-box sliver, Flutter's
/// `RenderSliverSingleBoxAdapter.setChildParentData`.
fn position_single_box(
    ctx: &mut LayoutCtx<'_>,
    child: crate::RenderId,
    constraints: &SliverConstraints,
    geometry: &SliverGeometry,
) {
    let offset = match constraints.effective_axis_direction() {
        AxisDirection::Up => Offset::new(
            0.0,
            -(geometry.scroll_extent - (geometry.paint_extent + constraints.scroll_offset)),
        ),
        AxisDirection::Right => Offset::new(-constraints.scroll_offset, 0.0),
        AxisDirection::Down => Offset::new(0.0, -constraints.scroll_offset),
        AxisDirection::Left => Offset::new(
            -(geometry.scroll_extent - (geometry.paint_extent + constraints.scroll_offset)),
            0.0,
        ),
    };
    ctx.position_child(child, offset);
}

/// Paints the first child at its offset if this sliver is visible.
fn paint_single(ctx: &mut PaintCtx<'_>, offset: Offset) {
    let visible = ctx.sliver_geometry().is_some_and(|g| g.visible);
    if let Some(child) = ctx.child()
        && visible
    {
        let child_offset = ctx.child_offset(child);
        ctx.paint_child(child, offset + child_offset);
    }
}

/// A sliver holding one box, like Flutter's `RenderSliverToBoxAdapter`.
///
/// The box is laid out tight to the cross axis extent and unbounded along
/// the main axis, and the sliver scrolls by the box's main axis extent.
/// Without a child it takes no room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderSliverToBoxAdapter;

impl RenderSliverToBoxAdapter {
    /// Creates the adapter.
    pub const fn new() -> Self {
        Self
    }
}

impl RenderObject for RenderSliverToBoxAdapter {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let Some(child) = ctx.child() else {
            return SliverGeometry::ZERO;
        };
        let size = ctx.layout_child(child, constraints.as_box_constraints(0.0, f64::INFINITY, None));
        let child_extent = main_extent(&constraints, size);
        let painted = constraints.calculate_paint_offset(0.0, child_extent);
        let geometry = SliverGeometry {
            cache_extent: constraints.calculate_cache_offset(0.0, child_extent),
            has_visual_overflow: child_extent > constraints.remaining_paint_extent
                || constraints.scroll_offset > 0.0,
            ..SliverGeometry::from_extents(child_extent, painted, child_extent)
        };
        position_single_box(ctx, child, &constraints, &geometry);
        geometry
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_single(ctx, offset);
    }
}

/// A sliver whose box child fills the rest of the viewport, like Flutter's
/// `SliverFillRemaining`.
///
/// With `has_scroll_body` (the default, Flutter's
/// `RenderSliverFillRemainingWithScrollable`) the child is sized to the
/// remaining paint extent and the sliver scrolls by a whole viewport.
/// Without it (Flutter's `RenderSliverFillRemaining`) the child is sized to
/// the space left after the slivers before it, or to its max intrinsic
/// extent if that is larger, and the sliver scrolls by that extent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderSliverFillRemaining {
    /// Whether the child scrolls on its own. See the type docs.
    pub has_scroll_body: bool,
}

impl Default for RenderSliverFillRemaining {
    fn default() -> Self {
        Self::new(true)
    }
}

impl RenderSliverFillRemaining {
    /// Creates the sliver.
    pub const fn new(has_scroll_body: bool) -> Self {
        Self { has_scroll_body }
    }
}

impl RenderObject for RenderSliverFillRemaining {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let child = ctx.child();
        if self.has_scroll_body {
            let extent = constraints.remaining_paint_extent - constraints.overlap.min(0.0);
            let extent = if extent.is_finite() { extent.max(0.0) } else { 0.0 };
            if let Some(child) = child {
                ctx.layout_child(child, constraints.as_box_constraints(extent, extent, None));
            }
            let painted = constraints.calculate_paint_offset(0.0, extent);
            let scroll_extent = if constraints.viewport_main_axis_extent.is_finite() {
                constraints.viewport_main_axis_extent
            } else {
                extent
            };
            let geometry = SliverGeometry {
                cache_extent: constraints.calculate_cache_offset(0.0, scroll_extent),
                has_visual_overflow: extent > constraints.remaining_paint_extent
                    || constraints.scroll_offset > 0.0,
                ..SliverGeometry::from_extents(scroll_extent, painted, painted)
            };
            if let Some(child) = child {
                position_single_box(ctx, child, &constraints, &geometry);
            }
            return geometry;
        }
        let mut extent = constraints.viewport_main_axis_extent - constraints.preceding_scroll_extent;
        if !extent.is_finite() {
            extent = 0.0;
        }
        if let Some(child) = child {
            let cross = constraints.cross_axis_extent;
            let child_extent = match constraints.axis() {
                molt_core::Axis::Horizontal => ctx.child_max_intrinsic_width(child, cross),
                molt_core::Axis::Vertical => ctx.child_max_intrinsic_height(child, cross),
            };
            extent = extent.max(child_extent);
            ctx.layout_child(child, constraints.as_box_constraints(extent, extent, None));
        }
        let extent = extent.max(0.0);
        let painted = constraints.calculate_paint_offset(0.0, extent);
        let geometry = SliverGeometry {
            cache_extent: constraints.calculate_cache_offset(0.0, extent),
            has_visual_overflow: extent > constraints.remaining_paint_extent
                || constraints.scroll_offset > 0.0,
            ..SliverGeometry::from_extents(extent, painted, painted)
        };
        if let Some(child) = child {
            position_single_box(ctx, child, &constraints, &geometry);
        }
        geometry
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_single(ctx, offset);
    }
}

/// Insets its sliver child by `padding`, like Flutter's
/// `RenderSliverPadding`.
///
/// The padding before and after the child along the scroll direction
/// scrolls with it. The cross axis padding narrows the child's cross axis
/// extent. Without a child the padding alone is the sliver.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RenderSliverPadding {
    /// Space around the child, in physical directions.
    pub padding: EdgeInsets,
}

impl RenderSliverPadding {
    /// Creates a padding sliver.
    pub const fn new(padding: EdgeInsets) -> Self {
        Self { padding }
    }

    /// The padding at the start of the scroll direction.
    fn before(&self, constraints: &SliverConstraints) -> f64 {
        let p = self.sanitized();
        match constraints.effective_axis_direction() {
            AxisDirection::Up => p.bottom,
            AxisDirection::Right => p.left,
            AxisDirection::Down => p.top,
            AxisDirection::Left => p.right,
        }
    }

    /// The padding at the end of the scroll direction.
    fn after(&self, constraints: &SliverConstraints) -> f64 {
        let p = self.sanitized();
        match constraints.effective_axis_direction() {
            AxisDirection::Up => p.top,
            AxisDirection::Right => p.right,
            AxisDirection::Down => p.bottom,
            AxisDirection::Left => p.left,
        }
    }

    /// The padding with negative, NaN and infinite sides read as zero.
    fn sanitized(&self) -> EdgeInsets {
        let fix = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
        EdgeInsets::ltrb(
            fix(self.padding.left),
            fix(self.padding.top),
            fix(self.padding.right),
            fix(self.padding.bottom),
        )
    }
}

impl RenderObject for RenderSliverPadding {
    fn semantic_child_count(&self, ctx: &crate::semantics::SemanticsCtx<'_>) -> Option<usize> {
        ctx.child().and_then(|c| ctx.tree().semantic_child_count(c))
    }

    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let c = constraints;
        let padding = self.sanitized();
        let before = self.before(&c);
        let after = self.after(&c);
        let main_axis_padding = before + after;
        let cross_axis_padding = padding.along(c.axis().flip());
        let Some(child) = ctx.child() else {
            let paint_extent = c.calculate_paint_offset(0.0, main_axis_padding);
            return SliverGeometry {
                cache_extent: c.calculate_cache_offset(0.0, main_axis_padding),
                ..SliverGeometry::from_extents(
                    main_axis_padding,
                    paint_extent.min(c.remaining_paint_extent),
                    main_axis_padding,
                )
            };
        };
        let before_paint = c.calculate_paint_offset(0.0, before);
        let before_cache = c.calculate_cache_offset(0.0, before);
        let overlap = if c.overlap > 0.0 {
            (c.overlap - before_paint).max(0.0)
        } else {
            c.overlap
        };
        let child_geometry = ctx.layout_sliver_child(
            child,
            SliverConstraints {
                scroll_offset: (c.scroll_offset - before).max(0.0),
                cache_origin: (c.cache_origin + before).min(0.0),
                overlap,
                remaining_paint_extent: c.remaining_paint_extent - before_paint,
                remaining_cache_extent: c.remaining_cache_extent - before_cache,
                cross_axis_extent: (c.cross_axis_extent - cross_axis_padding).max(0.0),
                preceding_scroll_extent: before + c.preceding_scroll_extent,
                ..c
            },
        );
        if let Some(correction) = child_geometry.scroll_offset_correction {
            return SliverGeometry::correction(correction);
        }
        let scroll_extent = child_geometry.scroll_extent;
        let after_cache = c.calculate_cache_offset(before + scroll_extent, main_axis_padding + scroll_extent);
        let after_paint = c.calculate_paint_offset(before + scroll_extent, main_axis_padding + scroll_extent);
        let padding_cache = before_cache + after_cache;
        let padding_paint = before_paint + after_paint;
        let paint_extent = (before_paint
            + child_geometry
                .paint_extent
                .max(child_geometry.layout_extent + after_paint))
        .min(c.remaining_paint_extent);
        let geometry = SliverGeometry {
            paint_origin: child_geometry.paint_origin,
            scroll_extent: main_axis_padding + scroll_extent,
            paint_extent,
            layout_extent: (padding_paint + child_geometry.layout_extent).min(paint_extent),
            cache_extent: (padding_cache + child_geometry.cache_extent).min(c.remaining_cache_extent),
            max_paint_extent: main_axis_padding + child_geometry.max_paint_extent,
            hit_test_extent: (padding_paint + child_geometry.paint_extent)
                .max(before_paint + child_geometry.hit_test_extent),
            has_visual_overflow: child_geometry.has_visual_overflow,
            visible: paint_extent > 0.0,
            ..SliverGeometry::ZERO
        };
        let child_scroll = child_geometry.scroll_extent;
        let offset = match c.effective_axis_direction() {
            AxisDirection::Up => Offset::new(
                padding.left,
                c.calculate_paint_offset(
                    padding.bottom + child_scroll,
                    padding.bottom + child_scroll + padding.top,
                ),
            ),
            AxisDirection::Right => Offset::new(c.calculate_paint_offset(0.0, padding.left), padding.top),
            AxisDirection::Down => Offset::new(padding.left, c.calculate_paint_offset(0.0, padding.top)),
            AxisDirection::Left => Offset::new(
                c.calculate_paint_offset(
                    padding.right + child_scroll,
                    padding.right + child_scroll + padding.left,
                ),
                padding.top,
            ),
        };
        ctx.position_child(child, offset);
        geometry
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let parent_visible = ctx.sliver_geometry().is_some_and(|g| g.visible);
        if let Some(child) = ctx.child()
            && parent_visible
            && ctx.child_sliver_geometry(child).is_some_and(|g| g.visible)
        {
            let child_offset = ctx.child_offset(child);
            ctx.paint_child(child, offset + child_offset);
        }
    }
}
