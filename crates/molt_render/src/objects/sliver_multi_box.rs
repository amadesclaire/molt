//! Machinery shared by slivers with many box children
//! ([`RenderSliverList`](crate::RenderSliverList),
//! [`RenderSliverFixedExtentList`](crate::RenderSliverFixedExtentList),
//! [`RenderSliverGrid`](crate::RenderSliverGrid)), the molt counterpart of
//! Flutter's `RenderSliverMultiBoxAdaptor`.
//!
//! Children carry [`SliverMultiBoxParentData`] with their index. A sliver
//! lays out the children it has, places the useful ones, and records in
//! [`SliverChildRequests`] which indices it needs; that type's docs
//! describe the loop the widget layer runs.

use molt_core::{Axis, Offset};

use crate::child_requests::{ChildRequest, SliverChildRequests};
use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::paint::PaintCtx;
use crate::sliver::{SliverConstraints, SliverMultiBoxParentData};
use crate::tree::RenderId;

/// The most children one request asks for, so a degenerate estimate (tiny
/// extents, an unbounded cache area) cannot ask for an absurd number at
/// once. The widget layer gets the rest on later passes.
pub const MAX_CHILDREN_PER_REQUEST: usize = 10_000;

/// A child with valid parent data: its id, index and keep-alive flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub(crate) id: RenderId,
    pub(crate) index: usize,
    pub(crate) keep_alive: bool,
}

/// `i` as a float. Indices stay far below 2^52 in practice.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn index_to_f64(i: usize) -> f64 {
    i as f64
}

/// `v` as an index: NaN and negatives are 0, too large saturates.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn f64_to_index(v: f64) -> usize {
    // `as` saturates and maps NaN to 0.
    v.max(0.0) as usize
}

/// The children with [`SliverMultiBoxParentData`] in strictly increasing
/// index order (below `child_count` when it is known), and the others
/// ("strays": no data, an index out of range, or one that repeats or goes
/// backwards).
pub(crate) fn held_children(ctx: &LayoutCtx<'_>, child_count: Option<usize>) -> (Vec<Held>, Vec<RenderId>) {
    let mut held: Vec<Held> = Vec::new();
    let mut strays = Vec::new();
    for id in ctx.children() {
        let data = ctx
            .child_parent_data::<SliverMultiBoxParentData>(id)
            .map(|d| (d.index, d.keep_alive));
        match data {
            Some((index, keep_alive))
                if child_count.is_none_or(|n| index < n)
                    && held.last().is_none_or(|last| index > last.index) =>
            {
                held.push(Held {
                    id,
                    index,
                    keep_alive,
                });
            }
            _ => strays.push(id),
        }
    }
    (held, strays)
}

/// Writes `offset` as the layout offset of `child`.
pub(crate) fn write_layout_offset(ctx: &mut LayoutCtx<'_>, child: RenderId, offset: f64) {
    if let Some(data) = ctx.child_parent_data_mut::<SliverMultiBoxParentData>(child) {
        data.layout_offset = Some(offset);
    }
}

/// The layout offset recorded for `child`, if any.
pub(crate) fn read_layout_offset(ctx: &LayoutCtx<'_>, child: RenderId) -> Option<f64> {
    ctx.child_parent_data::<SliverMultiBoxParentData>(child)
        .and_then(|d| d.layout_offset)
        .filter(|o| o.is_finite())
}

/// Records what this sliver needs, or clears its request when it holds
/// exactly the children it needs. `needed` is an inclusive index range, or
/// `None` when no child is needed. Kept-alive children outside the range
/// are not asked to be removed. Does nothing without the service.
pub(crate) fn record_request(
    ctx: &mut LayoutCtx<'_>,
    held: &[Held],
    strays: &[RenderId],
    needed: Option<(usize, usize)>,
    underflow: bool,
) {
    let id = ctx.id();
    let Some(requests) = ctx.service_mut::<SliverChildRequests>() else {
        return;
    };
    let in_range = |i: usize| needed.is_some_and(|(first, last)| i >= first && i <= last);
    let mut remove: Vec<RenderId> = strays.to_vec();
    remove.extend(
        held.iter()
            .filter(|h| !in_range(h.index) && !h.keep_alive)
            .map(|h| h.id),
    );
    let held_in_range = held.iter().filter(|h| in_range(h.index)).count();
    let missing =
        needed.is_some_and(|(first, last)| last.saturating_sub(first).saturating_add(1) != held_in_range);
    if !missing && remove.is_empty() {
        requests.remove(id);
        return;
    }
    let (first_needed, last_needed) = needed.unwrap_or((1, 0));
    requests.insert(
        id,
        ChildRequest {
            first_needed,
            last_needed,
            remove,
            underflow,
        },
    );
}

/// Flutter's `SliverMultiBoxAdaptorElement._extrapolateMaxScrollOffset`:
/// the trailing offset when the last child is the last one, otherwise the
/// trailing offset plus the average extent of the laid out children times
/// the number left. Infinite when the child count is unknown.
pub(crate) fn extrapolate_max_scroll_offset(
    first_index: usize,
    last_index: usize,
    leading_scroll_offset: f64,
    trailing_scroll_offset: f64,
    child_count: Option<usize>,
) -> f64 {
    let Some(count) = child_count else {
        return f64::INFINITY;
    };
    if last_index.saturating_add(1) >= count {
        return trailing_scroll_offset;
    }
    let reified = index_to_f64(last_index.saturating_sub(first_index) + 1);
    let average = (trailing_scroll_offset - leading_scroll_offset) / reified;
    let remaining = index_to_f64(count - last_index - 1);
    trailing_scroll_offset + average * remaining
}

/// Positions the box `child` whose leading edge is at `layout_offset` in
/// the sliver's scroll coordinates and `cross_axis_offset` across, for a
/// sliver that paints `paint_extent`. Ports the child offsets of Flutter's
/// `RenderSliverMultiBoxAdaptor.paint`.
pub(crate) fn place_box_child(
    ctx: &mut LayoutCtx<'_>,
    constraints: &SliverConstraints,
    paint_extent: f64,
    child: RenderId,
    layout_offset: f64,
    cross_axis_offset: f64,
) {
    let size = ctx.child_size(child);
    let delta = layout_offset - constraints.scroll_offset;
    let offset = constraints.box_child_offset(paint_extent, delta, cross_axis_offset, size);
    ctx.position_child(child, offset);
}

/// Whether the main axis span of a child at `offset` with `extent` overlaps
/// `[0, paint_extent)`.
fn overlaps_paint(axis: Axis, paint_extent: f64, offset: Offset, extent: f64) -> bool {
    let start = match axis {
        Axis::Horizontal => offset.dx,
        Axis::Vertical => offset.dy,
    };
    start < paint_extent && start + extent > 0.0
}

/// Paints the `placed` children that overlap the painted region, if this
/// sliver is visible.
pub(crate) fn paint_placed(ctx: &mut PaintCtx<'_>, offset: Offset, placed: &[RenderId]) {
    let (Some(constraints), Some(geometry)) = (ctx.sliver_constraints(), ctx.sliver_geometry()) else {
        return;
    };
    if !geometry.visible {
        return;
    }
    let axis = constraints.axis();
    for &child in placed {
        let child_offset = ctx.child_offset(child);
        let extent = ctx.child_size(child).along(axis);
        if overlaps_paint(axis, geometry.paint_extent, child_offset, extent) {
            ctx.paint_child(child, offset + child_offset);
        }
    }
}

/// Hit tests the `placed` children, last first, at Flutter's main and cross
/// axis positions, with the range checks of `RenderSliver.hitTest`.
pub(crate) fn hit_test_placed(ctx: &mut HitTestCtx<'_>, main: f64, cross: f64, placed: &[RenderId]) -> bool {
    let (Some(constraints), Some(geometry)) = (ctx.sliver_constraints(), ctx.sliver_geometry()) else {
        return false;
    };
    if main < 0.0 || main >= geometry.hit_test_extent || cross < 0.0 || cross >= constraints.cross_axis_extent
    {
        return false;
    }
    let position = constraints.physical_position(geometry.paint_extent, main, cross);
    let hit = placed.iter().rev().any(|&child| {
        let child_offset = ctx.child_offset(child);
        ctx.hit_test_child(child, position - child_offset)
    });
    if hit {
        ctx.add_self(position);
    }
    hit
}

/// Lays out every held child whose index is in `first..=last`, with the box
/// constraints, layout offset and cross axis offset `child_layout` gives
/// for its index, and records the layout offsets. Returns the laid out
/// children with their offsets, in index order.
pub(crate) fn layout_indexed(
    ctx: &mut LayoutCtx<'_>,
    held: &[Held],
    first: usize,
    last: usize,
    mut child_layout: impl FnMut(usize) -> (molt_core::BoxConstraints, f64, f64),
) -> Vec<(RenderId, f64, f64)> {
    let mut laid = Vec::new();
    for h in held.iter().filter(|h| h.index >= first && h.index <= last) {
        let (constraints, layout_offset, cross_axis_offset) = child_layout(h.index);
        ctx.layout_child(h.id, constraints);
        write_layout_offset(ctx, h.id, layout_offset);
        laid.push((h.id, layout_offset, cross_axis_offset));
    }
    laid
}
