//! [`RenderSliverGrid`] with its delegates and tile layout, ported from
//! Flutter's `rendering/sliver_grid.dart`.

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

/// Where one grid tile goes, Flutter's `SliverGridGeometry`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverGridGeometry {
    /// The scroll offset of the tile's leading edge.
    pub scroll_offset: f64,
    /// The offset of the tile's cross axis start.
    pub cross_axis_offset: f64,
    /// The tile's main axis extent.
    pub main_axis_extent: f64,
    /// The tile's cross axis extent.
    pub cross_axis_extent: f64,
}

impl SliverGridGeometry {
    /// The scroll offset of the tile's trailing edge.
    pub fn trailing_scroll_offset(&self) -> f64 {
        self.scroll_offset + self.main_axis_extent
    }

    /// Tight box constraints for the tile.
    pub fn box_constraints(&self, constraints: &SliverConstraints) -> BoxConstraints {
        constraints.as_box_constraints(
            self.main_axis_extent,
            self.main_axis_extent,
            Some(self.cross_axis_extent),
        )
    }
}

/// A grid of equal tiles in rows of `cross_axis_count`, Flutter's
/// `SliverGridRegularTileLayout`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverGridLayout {
    /// Tiles per row.
    pub cross_axis_count: usize,
    /// Distance between the leading edges of consecutive rows.
    pub main_axis_stride: f64,
    /// Distance between the cross axis starts of consecutive columns.
    pub cross_axis_stride: f64,
    /// Main axis extent of each tile.
    pub child_main_axis_extent: f64,
    /// Cross axis extent of each tile.
    pub child_cross_axis_extent: f64,
    /// Whether columns are placed from the cross axis end.
    pub reverse_cross_axis: bool,
}

impl SliverGridLayout {
    /// The first tile in the row at `scroll_offset`.
    pub fn min_child_index_for_scroll_offset(&self, scroll_offset: f64) -> usize {
        if self.main_axis_stride > PRECISION_ERROR_TOLERANCE {
            self.cross_axis_count
                .saturating_mul(f64_to_index((scroll_offset / self.main_axis_stride).floor()))
        } else {
            0
        }
    }

    /// The last tile in the last row that starts before `scroll_offset`.
    pub fn max_child_index_for_scroll_offset(&self, scroll_offset: f64) -> usize {
        if self.main_axis_stride > 0.0 {
            let rows = f64_to_index((scroll_offset / self.main_axis_stride).ceil());
            self.cross_axis_count.saturating_mul(rows).saturating_sub(1)
        } else {
            0
        }
    }

    /// Where tile `index` goes.
    pub fn geometry_for_child_index(&self, index: usize) -> SliverGridGeometry {
        let count = self.cross_axis_count.max(1);
        let cross_axis_start = index_to_f64(index % count) * self.cross_axis_stride;
        let cross_axis_offset = if self.reverse_cross_axis {
            index_to_f64(count) * self.cross_axis_stride
                - cross_axis_start
                - self.child_cross_axis_extent
                - (self.cross_axis_stride - self.child_cross_axis_extent)
        } else {
            cross_axis_start
        };
        SliverGridGeometry {
            scroll_offset: index_to_f64(index / count) * self.main_axis_stride,
            cross_axis_offset,
            main_axis_extent: self.child_main_axis_extent,
            cross_axis_extent: self.child_cross_axis_extent,
        }
    }

    /// The scroll extent of `child_count` tiles: the last row's trailing
    /// edge, without spacing after it.
    pub fn compute_max_scroll_offset(&self, child_count: usize) -> f64 {
        if child_count == 0 {
            return 0.0;
        }
        let rows = (child_count - 1) / self.cross_axis_count.max(1) + 1;
        let spacing = self.main_axis_stride - self.child_main_axis_extent;
        self.main_axis_stride * index_to_f64(rows) - spacing
    }
}

/// `v` if finite and non-negative, otherwise 0.
fn non_negative(v: f64) -> f64 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Builds the regular layout shared by both delegates.
fn regular_layout(
    constraints: &SliverConstraints,
    cross_axis_count: usize,
    main_axis_spacing: f64,
    cross_axis_spacing: f64,
    child_aspect_ratio: f64,
    main_axis_extent: Option<f64>,
) -> SliverGridLayout {
    let count = cross_axis_count.max(1);
    let main_axis_spacing = non_negative(main_axis_spacing);
    let cross_axis_spacing = non_negative(cross_axis_spacing);
    let usable = (constraints.cross_axis_extent - cross_axis_spacing * index_to_f64(count - 1)).max(0.0);
    let child_cross = usable / index_to_f64(count);
    let child_main = match main_axis_extent {
        Some(extent) => non_negative(extent),
        None if child_aspect_ratio.is_finite() && child_aspect_ratio > 0.0 => {
            child_cross / child_aspect_ratio
        }
        None => child_cross,
    };
    SliverGridLayout {
        cross_axis_count: count,
        main_axis_stride: child_main + main_axis_spacing,
        cross_axis_stride: child_cross + cross_axis_spacing,
        child_main_axis_extent: child_main,
        child_cross_axis_extent: child_cross,
        reverse_cross_axis: constraints.cross_axis_direction.is_reversed(),
    }
}

/// How a [`RenderSliverGrid`] sizes its tiles, Flutter's
/// `SliverGridDelegateWithFixedCrossAxisCount` and
/// `SliverGridDelegateWithMaxCrossAxisExtent`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliverGridDelegate {
    /// A fixed number of tiles per row.
    FixedCrossAxisCount {
        /// Tiles per row, at least 1.
        cross_axis_count: usize,
        /// Space between rows.
        main_axis_spacing: f64,
        /// Space between columns.
        cross_axis_spacing: f64,
        /// Cross axis extent over main axis extent of each tile, used when
        /// `main_axis_extent` is `None`.
        child_aspect_ratio: f64,
        /// A fixed main axis extent for every tile.
        main_axis_extent: Option<f64>,
    },
    /// As many tiles per row as fit with each at most
    /// `max_cross_axis_extent` wide (across), at least one.
    MaxCrossAxisExtent {
        /// The largest cross axis extent of a tile.
        max_cross_axis_extent: f64,
        /// Space between rows.
        main_axis_spacing: f64,
        /// Space between columns.
        cross_axis_spacing: f64,
        /// Cross axis extent over main axis extent of each tile.
        child_aspect_ratio: f64,
        /// A fixed main axis extent for every tile.
        main_axis_extent: Option<f64>,
    },
}

impl SliverGridDelegate {
    /// `cross_axis_count` square tiles per row with no spacing.
    pub const fn fixed_cross_axis_count(cross_axis_count: usize) -> Self {
        Self::FixedCrossAxisCount {
            cross_axis_count,
            main_axis_spacing: 0.0,
            cross_axis_spacing: 0.0,
            child_aspect_ratio: 1.0,
            main_axis_extent: None,
        }
    }

    /// Square tiles at most `max_cross_axis_extent` across, no spacing.
    pub const fn max_cross_axis_extent(max_cross_axis_extent: f64) -> Self {
        Self::MaxCrossAxisExtent {
            max_cross_axis_extent,
            main_axis_spacing: 0.0,
            cross_axis_spacing: 0.0,
            child_aspect_ratio: 1.0,
            main_axis_extent: None,
        }
    }

    /// This delegate with `main_axis_spacing` and `cross_axis_spacing`.
    pub const fn with_spacing(self, main: f64, cross: f64) -> Self {
        match self {
            Self::FixedCrossAxisCount {
                cross_axis_count,
                child_aspect_ratio,
                main_axis_extent,
                ..
            } => Self::FixedCrossAxisCount {
                cross_axis_count,
                main_axis_spacing: main,
                cross_axis_spacing: cross,
                child_aspect_ratio,
                main_axis_extent,
            },
            Self::MaxCrossAxisExtent {
                max_cross_axis_extent,
                child_aspect_ratio,
                main_axis_extent,
                ..
            } => Self::MaxCrossAxisExtent {
                max_cross_axis_extent,
                main_axis_spacing: main,
                cross_axis_spacing: cross,
                child_aspect_ratio,
                main_axis_extent,
            },
        }
    }

    /// This delegate with `child_aspect_ratio`.
    pub const fn with_child_aspect_ratio(self, ratio: f64) -> Self {
        match self {
            Self::FixedCrossAxisCount {
                cross_axis_count,
                main_axis_spacing,
                cross_axis_spacing,
                main_axis_extent,
                ..
            } => Self::FixedCrossAxisCount {
                cross_axis_count,
                main_axis_spacing,
                cross_axis_spacing,
                child_aspect_ratio: ratio,
                main_axis_extent,
            },
            Self::MaxCrossAxisExtent {
                max_cross_axis_extent,
                main_axis_spacing,
                cross_axis_spacing,
                main_axis_extent,
                ..
            } => Self::MaxCrossAxisExtent {
                max_cross_axis_extent,
                main_axis_spacing,
                cross_axis_spacing,
                child_aspect_ratio: ratio,
                main_axis_extent,
            },
        }
    }

    /// The tile layout for `constraints`, Flutter's `getLayout`.
    pub fn layout(&self, constraints: &SliverConstraints) -> SliverGridLayout {
        match *self {
            Self::FixedCrossAxisCount {
                cross_axis_count,
                main_axis_spacing,
                cross_axis_spacing,
                child_aspect_ratio,
                main_axis_extent,
            } => regular_layout(
                constraints,
                cross_axis_count,
                main_axis_spacing,
                cross_axis_spacing,
                child_aspect_ratio,
                main_axis_extent,
            ),
            Self::MaxCrossAxisExtent {
                max_cross_axis_extent,
                main_axis_spacing,
                cross_axis_spacing,
                child_aspect_ratio,
                main_axis_extent,
            } => {
                let per = non_negative(max_cross_axis_extent) + non_negative(cross_axis_spacing);
                let count = if per > 0.0 {
                    f64_to_index((constraints.cross_axis_extent / per).ceil())
                } else {
                    1
                };
                regular_layout(
                    constraints,
                    count.max(1),
                    main_axis_spacing,
                    cross_axis_spacing,
                    child_aspect_ratio,
                    main_axis_extent,
                )
            }
        }
    }
}

/// A lazy two-dimensional arrangement of box children, like Flutter's
/// `RenderSliverGrid`.
///
/// Children carry [`SliverMultiBoxParentData`](crate::SliverMultiBoxParentData)
/// with their index and are laid out tight to their tile from
/// `delegate`. Missing children are requested through
/// [`SliverChildRequests`](crate::SliverChildRequests); see
/// [`RenderSliverList`](crate::RenderSliverList) for the protocol. Since
/// every tile's position follows from its index, the needed range is exact
/// and so is the scroll extent when `child_count` is known.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSliverGrid {
    /// How tiles are sized and placed.
    pub delegate: SliverGridDelegate,
    /// The total number of children, if known.
    pub child_count: Option<usize>,
    placed: Vec<RenderId>,
}

impl RenderSliverGrid {
    /// A grid of `child_count` children laid out by `delegate`.
    pub fn new(delegate: SliverGridDelegate, child_count: Option<usize>) -> Self {
        Self {
            delegate,
            child_count,
            placed: Vec::new(),
        }
    }

    /// The children placed in the last layout, in index order.
    pub fn placed_children(&self) -> &[RenderId] {
        &self.placed
    }
}

impl RenderObject for RenderSliverGrid {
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
        let c = constraints;
        self.placed.clear();
        let start = c.scroll_offset + c.cache_origin;
        let end_target = start + c.remaining_cache_extent;
        let layout = self.delegate.layout(&c);
        let first = layout.min_child_index_for_scroll_offset(start);
        let (held, strays) = held_children(ctx, self.child_count);
        if self.child_count.is_some_and(|n| first >= n) {
            let max = layout.compute_max_scroll_offset(self.child_count.unwrap_or(0));
            record_request(ctx, &held, &strays, None, true);
            return SliverGeometry::from_extents(max, 0.0, max);
        }
        let target_last = if end_target.is_finite() {
            layout.max_child_index_for_scroll_offset(end_target)
        } else {
            first.saturating_add(MAX_CHILDREN_PER_REQUEST - 1)
        };
        let last = match self.child_count {
            Some(n) => target_last.min(n - 1),
            None => target_last,
        }
        .max(first);

        let laid = layout_indexed(ctx, &held, first, last, |index| {
            let g = layout.geometry_for_child_index(index);
            (g.box_constraints(&c), g.scroll_offset, g.cross_axis_offset)
        });
        let leading = layout.geometry_for_child_index(first).scroll_offset;
        let trailing = layout.geometry_for_child_index(last).trailing_scroll_offset();
        let reached_end = self.child_count.is_some_and(|n| last + 1 >= n);
        let total = if reached_end {
            trailing
        } else {
            self.child_count
                .map_or(f64::INFINITY, |n| layout.compute_max_scroll_offset(n))
        };
        let paint_extent = c.calculate_paint_offset(c.scroll_offset.min(leading), trailing);
        let geometry = SliverGeometry {
            cache_extent: c.calculate_cache_offset(leading, trailing),
            has_visual_overflow: total > paint_extent || c.scroll_offset > 0.0 || c.overlap != 0.0,
            ..SliverGeometry::from_extents(total, paint_extent, total)
        };
        for (id, layout_offset, cross) in laid {
            place_box_child(ctx, &c, paint_extent, id, layout_offset, cross);
            self.placed.push(id);
        }
        record_request(ctx, &held, &strays, Some((first, last)), reached_end);
        geometry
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
