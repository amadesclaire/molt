//! [`RenderSliverList`]: a lazy list of box children with any extents,
//! ported from Flutter's `rendering/sliver_list.dart`.

use molt_core::{BoxConstraints, Offset, Size};

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::sliver_adapter::sliver_box_misuse;
use crate::objects::sliver_multi_box::{
    Held, MAX_CHILDREN_PER_REQUEST, extrapolate_max_scroll_offset, f64_to_index, held_children,
    hit_test_placed, index_to_f64, paint_placed, place_box_child, read_layout_offset, record_request,
    write_layout_offset,
};
use crate::paint::PaintCtx;
use crate::sliver::{PRECISION_ERROR_TOLERANCE, SliverConstraints, SliverGeometry};
use crate::tree::RenderId;

/// The estimated child extent used when the configured one is not a
/// positive finite number.
pub const DEFAULT_ESTIMATED_CHILD_EXTENT: f64 = 50.0;

/// A lazy sliver of box children laid out one after another along the main
/// axis, each with its own extent, like Flutter's `RenderSliverList`.
///
/// # Children
///
/// Each child carries [`SliverMultiBoxParentData`](crate::SliverMultiBoxParentData)
/// with its index, and children are in increasing index order. Children
/// are laid out tight to the cross axis extent and unbounded along the main
/// axis. The sliver remembers each child's scroll offset in its parent
/// data and works out the others from their neighbors, as Flutter does.
///
/// Layout cannot build children, so the sliver lays out the ones it has and
/// records the index range it needs (the visible area plus the cache area)
/// in the [`SliverChildRequests`](crate::SliverChildRequests) service, along
/// with the children it no longer needs. Once it holds exactly the children
/// it needs it records nothing. Without the service it lays out what it
/// has.
///
/// # Estimates
///
/// Until it has children for an area the sliver estimates with the average
/// extent of the children it has, or `estimated_child_extent` before it has
/// any. Its scroll extent is extrapolated from that average and
/// `child_count` (infinite when the count is unknown), and becomes exact
/// once the last child is laid out. When the scroll offset jumps further
/// than about two cache areas from the children it has, it drops them and
/// asks for children around the new offset at an estimated position rather
/// than for every child in between; if that estimate turns out wrong when
/// the user scrolls back to the start, a scroll offset correction fixes it,
/// as Flutter does for reordered children.
///
/// With `child_count: None` the widget layer must set `child_count` once it
/// finds the end of the list, or the sliver keeps asking for more children.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSliverList {
    /// The total number of children, if known.
    pub child_count: Option<usize>,
    /// The extent assumed for children that are not built yet, before the
    /// sliver has any to average.
    pub estimated_child_extent: f64,
    /// Children laid out and positioned in the last layout, which are the
    /// ones painted and hit tested.
    placed: Vec<RenderId>,
    /// An index and the scroll offset guessed for it on a jump, used to
    /// place the children built for the jump.
    pending_anchor: Option<(usize, f64)>,
    /// The index range recorded as needed by the layout in progress.
    last_needed: Option<(usize, usize)>,
}

impl RenderSliverList {
    /// A list of `child_count` children (unknown if `None`), estimated at
    /// `estimated_child_extent` each until they are built.
    pub fn new(child_count: Option<usize>, estimated_child_extent: f64) -> Self {
        Self {
            child_count,
            estimated_child_extent,
            placed: Vec::new(),
            pending_anchor: None,
            last_needed: None,
        }
    }

    /// Records the request (see [`record_request`]) and remembers the
    /// needed range for the keep-alive pass.
    fn request(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        held: &[Held],
        strays: &[RenderId],
        needed: Option<(usize, usize)>,
        underflow: bool,
    ) {
        self.last_needed = needed;
        record_request(ctx, held, strays, needed, underflow);
    }

    /// The children placed in the last layout, in index order.
    pub fn placed_children(&self) -> &[RenderId] {
        &self.placed
    }

    fn estimate(&self) -> f64 {
        let e = self.estimated_child_extent;
        if e.is_finite() && e > 0.0 {
            e
        } else {
            DEFAULT_ESTIMATED_CHILD_EXTENT
        }
    }

    /// Whether `index` is the last child, per `child_count`.
    fn is_last(&self, index: usize) -> bool {
        self.child_count.is_some_and(|n| index.saturating_add(1) >= n)
    }

    /// `index` clamped to the last valid index.
    fn clamp_index(&self, index: usize) -> usize {
        match self.child_count {
            Some(n) => index.min(n.saturating_sub(1)),
            None => index,
        }
    }

    /// How many children of extent `average` cover `extent`, at least one,
    /// capped by [`MAX_CHILDREN_PER_REQUEST`].
    fn children_for(extent: f64, average: f64) -> usize {
        f64_to_index((extent / average).ceil()).clamp(1, MAX_CHILDREN_PER_REQUEST)
    }

    /// No usable children: ask for the ones around the cache area at an
    /// estimated position.
    fn layout_without_children(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        held: &[Held],
        strays: &[RenderId],
        start: f64,
        end_target: f64,
    ) -> SliverGeometry {
        let estimate = self.estimate();
        let first = self.clamp_index(if start <= 0.0 {
            0
        } else {
            f64_to_index((start / estimate).floor())
        });
        let anchor = index_to_f64(first) * estimate;
        let last =
            self.clamp_index(first.saturating_add(Self::children_for(end_target - anchor, estimate) - 1));
        self.pending_anchor = Some((first, anchor));
        self.request(ctx, held, strays, Some((first, last)), false);
        let total = self
            .child_count
            .map_or(f64::INFINITY, |n| index_to_f64(n) * estimate);
        SliverGeometry::from_extents(total, 0.0, total)
    }
}

/// The children of the run being laid out, with what is known about each.
struct Run {
    held: Vec<Held>,
    /// Scroll offset of each child's leading edge, once known.
    offsets: Vec<Option<f64>>,
    /// Main axis extent of each child, once laid out.
    extents: Vec<Option<f64>>,
    constraints: BoxConstraints,
    axis: molt_core::Axis,
}

impl Run {
    /// Lays out the child at `j` (once) and returns its extent.
    fn lay(&mut self, ctx: &mut LayoutCtx<'_>, j: usize) -> f64 {
        if let Some(e) = self.extents[j] {
            return e;
        }
        let size: Size = ctx.layout_child(self.held[j].id, self.constraints);
        let e = size.along(self.axis);
        self.extents[j] = Some(e);
        e
    }

    fn offset(&self, j: usize) -> f64 {
        self.offsets[j].unwrap_or(0.0)
    }

    /// The average extent of the laid out children, or `fallback`.
    fn average(&self, fallback: f64) -> f64 {
        let (sum, n) = self
            .extents
            .iter()
            .flatten()
            .fold((0.0, 0_usize), |(s, n), e| (s + e, n + 1));
        let average = sum / index_to_f64(n.max(1));
        if n > 0 && average.is_finite() && average >= 1.0 {
            average
        } else {
            fallback
        }
    }

    /// Writes the offsets of every laid out child to its parent data.
    fn write_offsets(&self, ctx: &mut LayoutCtx<'_>) {
        for (j, h) in self.held.iter().enumerate() {
            if self.extents[j].is_some()
                && let Some(o) = self.offsets[j]
            {
                write_layout_offset(ctx, h.id, o);
            }
        }
    }
}

impl RenderObject for RenderSliverList {
    fn semantic_child_count(&self, _ctx: &crate::semantics::SemanticsCtx<'_>) -> Option<usize> {
        self.child_count
    }

    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    /// Keep-alive, Flutter's keep-alive bucket: a kept-alive child that was
    /// not placed in the last layout and has been placed before is dormant.
    /// The layout runs without the dormant children; dormant children whose
    /// index turns out to be needed are revived (their stale offset
    /// dropped) and the layout runs again with them.
    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let (all_held, strays) = held_children(ctx, self.child_count);
        let previously_placed = std::mem::take(&mut self.placed);
        let mut dormant: Vec<Held> = all_held
            .iter()
            .filter(|h| h.keep_alive && !previously_placed.contains(&h.id) && read_layout_offset(ctx, h.id).is_some())
            .copied()
            .collect();
        loop {
            let active: Vec<Held> = all_held
                .iter()
                .filter(|h| !dormant.contains(h))
                .copied()
                .collect();
            self.last_needed = None;
            let geometry = self.layout_held(ctx, constraints, active, &strays);
            let needed = self.last_needed;
            let in_range = |h: &Held| needed.is_some_and(|(first, last)| h.index >= first && h.index <= last);
            let revived: Vec<Held> = dormant.iter().filter(|h| in_range(h)).copied().collect();
            if revived.is_empty() || geometry.scroll_offset_correction.is_some() {
                return geometry;
            }
            for h in &revived {
                if let Some(data) = ctx.child_parent_data_mut::<crate::sliver::SliverMultiBoxParentData>(h.id) {
                    data.layout_offset = None;
                }
            }
            dormant.retain(|h| !in_range(h));
        }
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

impl RenderSliverList {
    /// One layout with the `held` children (dormant kept-alive children
    /// left out).
    #[allow(clippy::too_many_lines)]
    fn layout_held(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
        held: Vec<Held>,
        strays: &[RenderId],
    ) -> SliverGeometry {
        let c = constraints;
        self.placed.clear();
        let estimate = self.estimate();
        let start = (c.scroll_offset + c.cache_origin).max(0.0);
        let end_target = start + c.remaining_cache_extent;
        if self.child_count == Some(0) {
            self.request(ctx, &held, strays, None, true);
            return SliverGeometry::ZERO;
        }
        if held.is_empty() {
            return self.layout_without_children(ctx, &held, strays, start, end_target);
        }

        // Split the held children into runs of consecutive indices and pick
        // the first run with a known offset, or the first run.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut run_start = 0;
        for i in 1..=held.len() {
            if i == held.len() || held[i].index != held[i - 1].index + 1 {
                runs.push((run_start, i));
                run_start = i;
            }
        }
        let chosen = runs
            .iter()
            .copied()
            .find(|&(a, b)| held[a..b].iter().any(|h| read_layout_offset(ctx, h.id).is_some()))
            .unwrap_or(runs[0]);
        let run_held = held[chosen.0..chosen.1].to_vec();
        let n = run_held.len();
        let mut run = Run {
            offsets: run_held.iter().map(|h| read_layout_offset(ctx, h.id)).collect(),
            extents: vec![None; n],
            held: run_held,
            constraints: c.as_box_constraints(0.0, f64::INFINITY, None),
            axis: c.axis(),
        };

        // The anchor: the first child with a known offset, or a guess.
        let anchor = if let Some(k) = run.offsets.iter().position(Option::is_some) {
            k
        } else {
            let pending = self.pending_anchor.and_then(|(index, offset)| {
                run.held
                    .iter()
                    .position(|h| h.index == index)
                    .map(|j| (j, offset))
            });
            let (j, offset) = pending.unwrap_or_else(|| {
                let first = run.held[0].index;
                (
                    0,
                    if first == 0 {
                        0.0
                    } else {
                        index_to_f64(first) * estimate
                    },
                )
            });
            run.offsets[j] = Some(offset);
            j
        };
        self.pending_anchor = None;

        // Leading phase: lay out children before the anchor until one starts
        // at or before the cache start. Flutter's loop over
        // `insertAndLayoutLeadingChild`.
        let mut lead = anchor;
        run.lay(ctx, lead);
        let mut missing_leading = false;
        while run.offset(lead) > start {
            if lead > 0 {
                let j = lead - 1;
                let offset = run.offset(lead) - run.lay(ctx, j);
                if offset < -PRECISION_ERROR_TOLERANCE {
                    // Assume nothing comes before this child; fix the scroll
                    // offset to match.
                    write_layout_offset(ctx, run.held[j].id, 0.0);
                    return SliverGeometry::correction(-offset);
                }
                run.offsets[j] = Some(offset);
                lead = j;
            } else if run.held[0].index == 0 {
                run.offsets[0] = Some(0.0);
                write_layout_offset(ctx, run.held[0].id, 0.0);
                if start == 0.0 {
                    break;
                }
                // We ran out of children before reaching the scroll offset.
                return SliverGeometry::correction(-start);
            } else {
                missing_leading = true;
                break;
            }
        }

        // At the very top, the first child must be index 0 at offset 0.
        if start < PRECISION_ERROR_TOLERANCE && !missing_leading {
            while run.held[lead].index > 0 {
                if lead == 0 {
                    missing_leading = true;
                    break;
                }
                let j = lead - 1;
                let offset = run.offset(lead) - run.lay(ctx, j);
                run.offsets[j] = Some(0.0);
                write_layout_offset(ctx, run.held[j].id, 0.0);
                lead = j;
                if offset < -PRECISION_ERROR_TOLERANCE {
                    return SliverGeometry::correction(-offset);
                }
            }
        }

        // Forward phase: recompute offsets from the lead child on.
        let mut cur = lead;
        let mut end = run.offset(cur) + run.lay(ctx, cur);
        let mut ran_out_before_start = false;
        while end < start {
            if cur + 1 < n {
                cur += 1;
                run.offsets[cur] = Some(end);
                end += run.lay(ctx, cur);
            } else {
                ran_out_before_start = true;
                break;
            }
        }
        let first_useful = cur;
        let mut reached_end = false;
        let mut missing_trailing = false;
        if ran_out_before_start {
            if self.is_last(run.held[cur].index) {
                // Keep the last child so the end offset is known, Flutter's
                // early return.
                run.write_offsets(ctx);
                let index = run.held[cur].index;
                self.request(ctx, &held, strays, Some((index, index)), true);
                return SliverGeometry::from_extents(end, 0.0, end);
            }
            missing_trailing = true;
        } else {
            while end < end_target {
                if cur + 1 < n {
                    cur += 1;
                    run.offsets[cur] = Some(end);
                    end += run.lay(ctx, cur);
                } else {
                    if self.is_last(run.held[cur].index) {
                        reached_end = true;
                    } else {
                        missing_trailing = true;
                    }
                    break;
                }
            }
        }
        let last_useful = cur;
        run.write_offsets(ctx);

        // Work out the needed range, jumping instead of walking when the
        // gap is much bigger than the cache area.
        let average = run.average(estimate);
        let window = Self::children_for(c.remaining_cache_extent, average).saturating_add(1);
        let leading_offset = run.offset(first_useful);
        let mut first_needed = run.held[first_useful].index;
        let mut last_needed = run.held[last_useful].index;
        if missing_trailing {
            let gap_to_start = start - end;
            let skip = if gap_to_start > 0.0 {
                f64_to_index((gap_to_start / average).floor())
            } else {
                0
            };
            if skip > window.saturating_mul(2) {
                let first = self.clamp_index(last_needed.saturating_add(1).saturating_add(skip));
                let anchor_offset = end + index_to_f64(first - last_needed - 1) * average;
                let last = self.clamp_index(
                    first.saturating_add(Self::children_for(end_target - anchor_offset, average) - 1),
                );
                self.pending_anchor = Some((first, anchor_offset));
                self.request(ctx, &held, strays, Some((first, last)), false);
                let total = extrapolate_max_scroll_offset(
                    run.held[lead].index,
                    last_needed,
                    run.offset(lead),
                    end,
                    self.child_count,
                );
                return SliverGeometry::from_extents(total, 0.0, total);
            }
            if ran_out_before_start {
                // Keep the last child as the anchor for the ones after it.
                first_needed = last_needed;
            }
            last_needed =
                self.clamp_index(last_needed.saturating_add(Self::children_for(end_target - end, average)));
        }
        if missing_leading {
            let needed = Self::children_for(leading_offset - start, average);
            if needed > window.saturating_mul(2) && leading_offset >= end_target {
                let first = run.held[first_useful].index.saturating_sub(needed);
                let anchor_offset = if first == 0 {
                    0.0
                } else {
                    leading_offset - index_to_f64(run.held[first_useful].index - first) * average
                };
                let last = self.clamp_index(
                    first.saturating_add(Self::children_for(end_target - anchor_offset, average) - 1),
                );
                self.pending_anchor = Some((first, anchor_offset));
                self.request(ctx, &held, strays, Some((first, last)), false);
                let total = extrapolate_max_scroll_offset(
                    run.held[first_useful].index,
                    run.held[last_useful].index,
                    leading_offset,
                    end,
                    self.child_count,
                );
                return SliverGeometry::from_extents(total.max(end), 0.0, total.max(end));
            }
            first_needed = first_needed.saturating_sub(needed);
        }

        let total = if reached_end {
            end
        } else {
            extrapolate_max_scroll_offset(
                run.held[first_useful].index,
                run.held[last_useful].index,
                leading_offset,
                end,
                self.child_count,
            )
        };
        let paint_extent = c.calculate_paint_offset(leading_offset, end);
        let target_end_for_paint = c.scroll_offset + c.remaining_paint_extent;
        let geometry = SliverGeometry {
            cache_extent: c.calculate_cache_offset(leading_offset, end),
            has_visual_overflow: end > target_end_for_paint || c.scroll_offset > 0.0,
            ..SliverGeometry::from_extents(total.max(end), paint_extent, total.max(end))
        };
        if !ran_out_before_start {
            for j in first_useful..=last_useful {
                let id = run.held[j].id;
                place_box_child(ctx, &c, paint_extent, id, run.offset(j), 0.0);
                self.placed.push(id);
            }
        }
        self.request(
            ctx,
            &held,
            strays,
            Some((first_needed, last_needed)),
            reached_end,
        );
        geometry
    }
}
