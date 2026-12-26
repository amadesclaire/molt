//! [`RenderSliverPersistentHeader`]: a sliver whose box child shrinks
//! between a maximum and a minimum extent as it scrolls, and may stay
//! pinned or float back in, ported from Flutter's
//! `rendering/sliver_persistent_header.dart`.
//!
//! Flutter has one class per behavior. molt has one object with a
//! [`PersistentHeaderMode`].
//!
//! Flutter rebuilds the header's child in the middle of layout through
//! `updateChild(shrinkOffset, overlapsContent)`. molt layout cannot call the
//! widget layer, so the child is laid out with the tight current extent
//! (`max(min_extent, max_extent - shrink_offset)` along the main axis).
//! After layout the widget layer can read [`shrink_offset`] and
//! [`overlaps_content`], rebuild the child if it wants (for example to fade
//! a title), and flush layout again.
//!
//! [`shrink_offset`]: RenderSliverPersistentHeader::shrink_offset
//! [`overlaps_content`]: RenderSliverPersistentHeader::overlaps_content

use molt_core::{BoxConstraints, ScrollDirection, Size};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::sliver_adapter::sliver_box_misuse;
use crate::sliver::{SliverConstraints, SliverGeometry, clamp_f64};

/// How a [`RenderSliverPersistentHeader`] behaves as it scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PersistentHeaderMode {
    /// Shrinks to its minimum extent, then scrolls away with the content,
    /// Flutter's `RenderSliverScrollingPersistentHeader`.
    #[default]
    Scrolling,
    /// Shrinks to its minimum extent and stays there at the leading edge,
    /// Flutter's `RenderSliverPinnedPersistentHeader`. Its minimum extent
    /// is reported as `max_scroll_obstruction_extent`, and the part it
    /// paints over the following slivers as their `overlap`.
    Pinned,
    /// Scrolls away like `Scrolling`, but comes back as soon as the user
    /// scrolls toward the start, wherever the content is, Flutter's
    /// `RenderSliverFloatingPersistentHeader` (without snapping).
    Floating,
    /// Floats back in like `Floating`, and never shrinks below its minimum
    /// extent, Flutter's `RenderSliverFloatingPinnedPersistentHeader`.
    FloatingPinned,
}

/// A sliver header with one box child, laid out at an extent between
/// `min_extent` and `max_extent` that shrinks as the header scrolls, like
/// Flutter's `RenderSliverPersistentHeader` subclasses. See
/// [`shrink_offset`](Self::shrink_offset) for how the child is laid out.
///
/// The header scrolls by `max_extent`. What it paints depends on `mode`:
/// see [`PersistentHeaderMode`]. Negative or NaN extents are read as zero,
/// and `max_extent` below `min_extent` as `min_extent`.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSliverPersistentHeader {
    /// How the header behaves as it scrolls.
    pub mode: PersistentHeaderMode,
    /// The smallest main axis extent the child is laid out at.
    pub min_extent: f64,
    /// The largest main axis extent the child is laid out at, and the
    /// header's scroll extent.
    pub max_extent: f64,
    shrink_offset: f64,
    overlaps_content: bool,
    child_main_axis_position: f64,
    /// Flutter's `_lastActualScrollOffset` (floating modes).
    last_actual_scroll_offset: Option<f64>,
    /// Flutter's `_effectiveScrollOffset` (floating modes).
    effective_scroll_offset: f64,
    /// Flutter's `_lastStartedScrollDirection` (floating modes).
    last_started_scroll_direction: Option<ScrollDirection>,
}

impl RenderSliverPersistentHeader {
    /// A header of `mode` whose child extent goes from `max_extent` down to
    /// `min_extent`.
    pub fn new(mode: PersistentHeaderMode, min_extent: f64, max_extent: f64) -> Self {
        Self {
            mode,
            min_extent,
            max_extent,
            shrink_offset: 0.0,
            overlaps_content: false,
            child_main_axis_position: 0.0,
            last_actual_scroll_offset: None,
            effective_scroll_offset: 0.0,
            last_started_scroll_direction: None,
        }
    }

    /// How far the header has shrunk from `max_extent`, as of the last
    /// layout: Flutter's `shrinkOffset`, `min(scroll offset, max_extent)`
    /// (the effective scroll offset for the floating modes). The child was
    /// laid out at `max(min_extent, max_extent - shrink_offset)`.
    pub fn shrink_offset(&self) -> f64 {
        self.shrink_offset
    }

    /// Whether content scrolls under the header, as of the last layout:
    /// Flutter's `overlapsContent` (pinned over a positive overlap, or
    /// floating over content).
    pub fn overlaps_content(&self) -> bool {
        self.overlaps_content
    }

    /// The main axis position of the child's leading edge relative to the
    /// header's leading visible edge, as of the last layout: Flutter's
    /// `childMainAxisPosition`. Negative while a scrolling or floating
    /// header slides out.
    pub fn child_main_axis_position(&self) -> f64 {
        self.child_main_axis_position
    }

    /// The child's main axis extent for the last layout.
    pub fn child_extent(&self) -> f64 {
        let (min, max) = self.extents();
        min.max(max - self.shrink_offset)
    }

    /// Records the direction of the scroll the user just started, like
    /// Flutter's `updateScrollStartDirection`: a floating header only
    /// expands while the user scrolls forward (toward the start) or the
    /// current scroll started that way. Takes effect at the next layout.
    pub fn set_scroll_start_direction(&mut self, direction: ScrollDirection) {
        self.last_started_scroll_direction = Some(direction);
    }

    /// `(min_extent, max_extent)` sanitized.
    fn extents(&self) -> (f64, f64) {
        let fix = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let min = fix(self.min_extent);
        (min, fix(self.max_extent).max(min))
    }

    /// Flutter's `layoutChild`: lays the child out tight at the extent for
    /// `scroll_offset` and returns that extent.
    fn layout_child(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        c: &SliverConstraints,
        scroll_offset: f64,
        overlaps_content: bool,
    ) -> f64 {
        let (min, max) = self.extents();
        self.shrink_offset = scroll_offset.min(max).max(0.0);
        self.overlaps_content = overlaps_content;
        let extent = min.max(max - self.shrink_offset);
        if let Some(child) = ctx.child() {
            let size = ctx.layout_child(child, c.as_box_constraints(extent, extent, None));
            size.along(c.axis())
        } else {
            extent
        }
    }

    fn layout_scrolling(&mut self, ctx: &mut LayoutCtx<'_>, c: &SliverConstraints) -> SliverGeometry {
        let (_, max) = self.extents();
        let child_extent = self.layout_child(ctx, c, c.scroll_offset, false);
        let paint_extent = max - c.scroll_offset;
        self.child_main_axis_position = (paint_extent - child_extent).min(0.0);
        let clamped = clamp_f64(paint_extent, 0.0, c.remaining_paint_extent);
        SliverGeometry {
            paint_origin: c.overlap.min(0.0),
            has_visual_overflow: true,
            ..SliverGeometry::from_extents(max, clamped, max)
        }
    }

    fn layout_pinned(&mut self, ctx: &mut LayoutCtx<'_>, c: &SliverConstraints) -> SliverGeometry {
        let (min, max) = self.extents();
        let child_extent = self.layout_child(ctx, c, c.scroll_offset, c.overlap > 0.0);
        let effective_remaining = (c.remaining_paint_extent - c.overlap).max(0.0);
        let layout_extent = clamp_f64(max - c.scroll_offset, 0.0, effective_remaining);
        self.child_main_axis_position = 0.0;
        let paint_extent = child_extent.min(effective_remaining);
        SliverGeometry {
            scroll_extent: max,
            paint_origin: c.overlap,
            paint_extent,
            layout_extent,
            max_paint_extent: max,
            max_scroll_obstruction_extent: min,
            hit_test_extent: paint_extent,
            visible: paint_extent > 0.0,
            cache_extent: if layout_extent > 0.0 {
                -c.cache_origin + layout_extent
            } else {
                layout_extent
            },
            has_visual_overflow: true,
            scroll_offset_correction: None,
        }
    }

    /// Flutter's `RenderSliverFloatingPersistentHeader.performLayout`
    /// (without the snap animation), with the `updateGeometry` of the
    /// floating or the floating and pinned header.
    fn layout_floating(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        c: &SliverConstraints,
        pinned: bool,
    ) -> SliverGeometry {
        let (min, max) = self.extents();
        match self.last_actual_scroll_offset {
            Some(last) if c.scroll_offset < last || self.effective_scroll_offset < max => {
                let mut delta = last - c.scroll_offset;
                let allow_expansion = c.user_scroll_direction == ScrollDirection::Forward
                    || self.last_started_scroll_direction == Some(ScrollDirection::Forward);
                if allow_expansion {
                    if self.effective_scroll_offset > max {
                        // Scrolled off screen but should reveal: start at
                        // the limit.
                        self.effective_scroll_offset = max;
                    }
                } else if delta > 0.0 {
                    // Expanding is not allowed; shrinking is.
                    delta = 0.0;
                }
                self.effective_scroll_offset =
                    clamp_f64(self.effective_scroll_offset - delta, 0.0, c.scroll_offset);
            }
            _ => self.effective_scroll_offset = c.scroll_offset,
        }
        let overlaps = self.effective_scroll_offset < c.scroll_offset;
        let child_extent = self.layout_child(ctx, c, self.effective_scroll_offset, overlaps);
        self.last_actual_scroll_offset = Some(c.scroll_offset);
        let paint_extent = max - self.effective_scroll_offset;
        let layout_extent = max - c.scroll_offset;
        if pinned {
            let min_allowed = min.min(c.remaining_paint_extent);
            let clamped = clamp_f64(paint_extent, min_allowed, c.remaining_paint_extent);
            let layout = clamp_f64(layout_extent, 0.0, clamped);
            self.child_main_axis_position = 0.0;
            SliverGeometry {
                paint_origin: c.overlap.min(0.0),
                layout_extent: layout,
                max_scroll_obstruction_extent: min,
                cache_extent: layout,
                has_visual_overflow: true,
                ..SliverGeometry::from_extents(max, clamped, max)
            }
        } else {
            let clamped = clamp_f64(paint_extent, 0.0, c.remaining_paint_extent);
            let layout = clamp_f64(layout_extent, 0.0, c.remaining_paint_extent).min(clamped);
            self.child_main_axis_position = (paint_extent - child_extent).min(0.0);
            SliverGeometry {
                paint_origin: c.overlap.min(0.0),
                layout_extent: layout,
                cache_extent: layout,
                has_visual_overflow: true,
                ..SliverGeometry::from_extents(max, clamped, max)
            }
        }
    }
}

impl RenderObject for RenderSliverPersistentHeader {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let c = constraints;
        let geometry = match self.mode {
            PersistentHeaderMode::Scrolling => self.layout_scrolling(ctx, &c),
            PersistentHeaderMode::Pinned => self.layout_pinned(ctx, &c),
            PersistentHeaderMode::Floating => self.layout_floating(ctx, &c, false),
            PersistentHeaderMode::FloatingPinned => self.layout_floating(ctx, &c, true),
        };
        if let Some(child) = ctx.child() {
            let size = ctx.child_size(child);
            let offset = c.box_child_offset(geometry.paint_extent, self.child_main_axis_position, 0.0, size);
            ctx.position_child(child, offset);
        }
        geometry
    }

    // Paint and hit testing use the defaults: the child is positioned
    // physically, and the viewport only paints and hit tests visible
    // slivers (clipping, since the header reports visual overflow).
}
