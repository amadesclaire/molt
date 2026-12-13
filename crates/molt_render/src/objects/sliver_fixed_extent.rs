//! [`RenderSliverFixedExtentList`] and [`RenderSliverFillViewport`]: lazy
//! lists whose children all have the same main axis extent, ported from
//! Flutter's `rendering/sliver_fixed_extent_list.dart` and
//! `sliver_fill.dart`.
//!
//! With a fixed extent the needed indices follow from the scroll offset
//! alone, so these slivers ask for exactly the children they need in one
//! pass, and their geometry does not depend on which children exist yet.

use molt_core::{BoxConstraints, Offset, Size};

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::sliver_adapter::sliver_box_misuse;
use crate::objects::sliver_multi_box::{
    MAX_CHILDREN_PER_REQUEST, f64_to_index, held_children, hit_test_placed, index_to_f64, layout_indexed,
    paint_placed, place_box_child, record_request,
};
use crate::paint::PaintCtx;
use crate::sliver::{PRECISION_ERROR_TOLERANCE, SliverConstraints, SliverGeometry};
use crate::tree::RenderId;

/// The index of the child at `scroll_offset` for children `item_extent`
/// long, Flutter's `getMinChildIndexForScrollOffset`. An offset within
/// rounding error of a boundary counts as that boundary.
pub fn min_child_index_for_scroll_offset(scroll_offset: f64, item_extent: f64) -> usize {
    if item_extent > 0.0 {
        let actual = scroll_offset / item_extent;
        let round = actual.round();
        if (actual * item_extent - round * item_extent).abs() < PRECISION_ERROR_TOLERANCE {
            return f64_to_index(round);
        }
        return f64_to_index(actual.floor());
    }
    0
}

/// The index of the last child that starts before `scroll_offset`,
/// Flutter's `getMaxChildIndexForScrollOffset`.
pub fn max_child_index_for_scroll_offset(scroll_offset: f64, item_extent: f64) -> usize {
    if item_extent > 0.0 {
        let actual = scroll_offset / item_extent - 1.0;
        let round = actual.round();
        if (actual * item_extent - round * item_extent).abs() < PRECISION_ERROR_TOLERANCE {
            return f64_to_index(round);
        }
        return f64_to_index(actual.ceil());
    }
    0
}

/// The shared layout of fixed-extent slivers, Flutter's
/// `RenderSliverFixedExtentBoxAdaptor.performLayout`.
fn layout_fixed_extent(
    ctx: &mut LayoutCtx<'_>,
    c: SliverConstraints,
    item_extent: f64,
    child_count: Option<usize>,
    placed: &mut Vec<RenderId>,
) -> SliverGeometry {
    placed.clear();
    let item_extent = if item_extent.is_finite() {
        item_extent.max(0.0)
    } else {
        0.0
    };
    let start = c.scroll_offset + c.cache_origin;
    let end_target = start + c.remaining_cache_extent;
    let first = min_child_index_for_scroll_offset(start, item_extent);
    let (held, strays) = held_children(ctx, child_count);

    if child_count.is_some_and(|n| first >= n) {
        // No children, or scrolled past all of them.
        let max = match child_count {
            Some(n) if first > 0 => index_to_f64(n) * item_extent,
            _ => 0.0,
        };
        record_request(ctx, &held, &strays, None, true);
        return SliverGeometry::from_extents(max, 0.0, max);
    }
    let target_last = if end_target.is_finite() {
        max_child_index_for_scroll_offset(end_target, item_extent)
    } else {
        first.saturating_add(MAX_CHILDREN_PER_REQUEST - 1)
    };
    let last = match child_count {
        Some(n) => target_last.min(n - 1),
        None => target_last,
    }
    .max(first);

    let child_constraints = c.as_box_constraints(item_extent, item_extent, None);
    let laid = layout_indexed(ctx, &held, first, last, |index| {
        (child_constraints, index_to_f64(index) * item_extent, 0.0)
    });

    let leading = index_to_f64(first) * item_extent;
    let trailing = index_to_f64(last.saturating_add(1)) * item_extent;
    let total = child_count.map_or(f64::INFINITY, |n| index_to_f64(n) * item_extent);
    let paint_extent = c.calculate_paint_offset(leading, trailing);
    let target_end_for_paint = c.scroll_offset + c.remaining_paint_extent;
    let last_for_paint = target_end_for_paint
        .is_finite()
        .then(|| max_child_index_for_scroll_offset(target_end_for_paint, item_extent));
    let geometry = SliverGeometry {
        cache_extent: c.calculate_cache_offset(leading, trailing),
        has_visual_overflow: last_for_paint.is_some_and(|t| last >= t) || c.scroll_offset > 0.0,
        ..SliverGeometry::from_extents(total, paint_extent, total)
    };
    for (id, layout_offset, cross) in laid {
        place_box_child(ctx, &c, paint_extent, id, layout_offset, cross);
        placed.push(id);
    }
    record_request(ctx, &held, &strays, Some((first, last)), total == trailing);
    geometry
}

/// A lazy list whose children are all `item_extent` long on the main axis,
/// like Flutter's `RenderSliverFixedExtentList`.
///
/// Children carry [`SliverMultiBoxParentData`](crate::SliverMultiBoxParentData)
/// with their index and are laid out tight: `item_extent` along the main
/// axis, the cross axis extent across. Child `i` starts at scroll offset
/// `i * item_extent`. Missing children are requested through
/// [`SliverChildRequests`](crate::SliverChildRequests); see
/// [`RenderSliverList`](crate::RenderSliverList) for the protocol. The
/// scroll extent is `child_count * item_extent`, or infinite when the count
/// is unknown.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSliverFixedExtentList {
    /// The main axis extent of every child.
    pub item_extent: f64,
    /// The total number of children, if known.
    pub child_count: Option<usize>,
    placed: Vec<RenderId>,
}

impl RenderSliverFixedExtentList {
    /// A list of `child_count` children, each `item_extent` long.
    pub fn new(item_extent: f64, child_count: Option<usize>) -> Self {
        Self {
            item_extent,
            child_count,
            placed: Vec::new(),
        }
    }

    /// The children placed in the last layout, in index order.
    pub fn placed_children(&self) -> &[RenderId] {
        &self.placed
    }
}

impl RenderObject for RenderSliverFixedExtentList {
    fn semantic_child_count(&self, _ctx: &crate::semantics::SemanticsCtx<'_>) -> Option<usize> {
        self.child_count
    }

    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        layout_fixed_extent(
            ctx,
            constraints,
            self.item_extent,
            self.child_count,
            &mut self.placed,
        )
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_placed(ctx, offset, &self.placed);
    }

    /// The children placed in the last layout: those in the cache area,
    /// as Flutter's `RenderSliverMultiBoxAdaptor` keeps.
    fn visit_children_for_semantics(
        &self,
        _ctx: &crate::semantics::SemanticsCtx<'_>,
        visit: &mut dyn FnMut(RenderId),
    ) {
        for &child in &self.placed {
            visit(child);
        }
    }

    fn hit_test_sliver(
        &self,
        ctx: &mut HitTestCtx<'_>,
        main_axis_position: f64,
        cross_axis_position: f64,
    ) -> bool {
        hit_test_placed(ctx, main_axis_position, cross_axis_position, &self.placed)
    }
}

/// A lazy list whose children each fill `viewport_fraction` of the
/// viewport's main axis extent, like Flutter's `RenderSliverFillViewport`
/// (the render object behind `PageView`).
///
/// Flutter's `SliverFillViewport` widget also pads the list when the
/// fraction is below one; that padding is not part of this render object.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSliverFillViewport {
    /// The fraction of the viewport each child fills. Defaults to 1.
    pub viewport_fraction: f64,
    /// The total number of children, if known.
    pub child_count: Option<usize>,
    placed: Vec<RenderId>,
}

impl RenderSliverFillViewport {
    /// A list of `child_count` pages, each `viewport_fraction` of the
    /// viewport.
    pub fn new(viewport_fraction: f64, child_count: Option<usize>) -> Self {
        Self {
            viewport_fraction,
            child_count,
            placed: Vec::new(),
        }
    }

    /// The children placed in the last layout, in index order.
    pub fn placed_children(&self) -> &[RenderId] {
        &self.placed
    }
}

impl RenderObject for RenderSliverFillViewport {
    fn semantic_child_count(&self, _ctx: &crate::semantics::SemanticsCtx<'_>) -> Option<usize> {
        self.child_count
    }

    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let extent = constraints.viewport_main_axis_extent * self.viewport_fraction;
        layout_fixed_extent(ctx, constraints, extent, self.child_count, &mut self.placed)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_placed(ctx, offset, &self.placed);
    }

    /// The children placed in the last layout: those in the cache area,
    /// as Flutter's `RenderSliverMultiBoxAdaptor` keeps.
    fn visit_children_for_semantics(
        &self,
        _ctx: &crate::semantics::SemanticsCtx<'_>,
        visit: &mut dyn FnMut(RenderId),
    ) {
        for &child in &self.placed {
            visit(child);
        }
    }

    fn hit_test_sliver(
        &self,
        ctx: &mut HitTestCtx<'_>,
        main_axis_position: f64,
        cross_axis_position: f64,
    ) -> bool {
        hit_test_placed(ctx, main_axis_position, cross_axis_position, &self.placed)
    }
}
