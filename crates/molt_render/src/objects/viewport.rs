//! [`RenderViewport`] and [`RenderShrinkWrappingViewport`]: boxes that show
//! a scrolled window onto a list of slivers, ported from Flutter's
//! `rendering/viewport.dart`.
//!
//! Both lay out their sliver children one after another with
//! `layout_child_sequence`, a port of `RenderViewportBase.layoutChildSequence`.
//! The scroll position is a plain number, `offset`, on the viewport. Scroll
//! physics live above this crate: after layout the viewport exposes its
//! scroll extents, and any correction it applied to `offset`, for the
//! widget layer to read.
//!
//! Only forward-growing slivers are supported: every child grows from the
//! first one, which plays the role of Flutter's `center`. `anchor` is
//! supported for that arrangement.

use molt_core::{
    Axis, AxisDirection, BoxConstraints, Clip, GrowthDirection, Offset, Rect, ScrollDirection, Size,
};
use molt_semantics::{SemanticsAction, SemanticsConfiguration};

use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::{LayoutCtx, LayoutError};
use crate::object::RenderObject;
use crate::paint::PaintCtx;
use crate::semantics::SemanticsCtx;
use crate::sliver::{SliverConstraints, clamp_f64};
use crate::tree::{Dirty, RenderId, RenderTree};

/// How many times a viewport lays its slivers out again after a scroll
/// offset correction before it gives up, Flutter's `_maxLayoutCycles`.
pub const MAX_LAYOUT_CYCLES: usize = 10;

/// Flutter's default cache extent, `RenderAbstractViewport.defaultCacheExtent`.
pub const DEFAULT_CACHE_EXTENT: f64 = 250.0;

/// `v` if it is finite, otherwise `fallback`.
fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

/// The cross axis direction to use: `requested` if it is on the other axis
/// from `axis_direction`, otherwise right (vertical) or down (horizontal).
fn effective_cross_axis_direction(axis_direction: AxisDirection, requested: AxisDirection) -> AxisDirection {
    if requested.axis() != axis_direction.axis() {
        return requested;
    }
    match axis_direction.axis() {
        Axis::Vertical => AxisDirection::Right,
        Axis::Horizontal => AxisDirection::Down,
    }
}

/// Inputs of one [`layout_child_sequence`] run.
#[derive(Clone, Copy, Debug)]
struct Sequence {
    axis_direction: AxisDirection,
    cross_axis_direction: AxisDirection,
    user_scroll_direction: ScrollDirection,
    scroll_offset: f64,
    overlap: f64,
    layout_offset: f64,
    remaining_paint_extent: f64,
    main_axis_extent: f64,
    cross_axis_extent: f64,
    remaining_cache_extent: f64,
    cache_origin: f64,
    /// Lay out every child even if one asks for a correction, treating the
    /// correcting child as empty. Used for the last attempt, so no child is
    /// left without a layout.
    ignore_corrections: bool,
}

/// What one layout attempt found out, Flutter's out-of-band data.
#[derive(Clone, Debug, Default)]
struct Outcome {
    max_scroll_extent: f64,
    shrink_wrap_extent: f64,
    has_visual_overflow: bool,
    /// Each laid out child with its layout offset, Flutter's
    /// `SliverLogicalParentData.layoutOffset`, turned into a paint offset
    /// once the viewport's size is known.
    layout_offsets: Vec<(RenderId, f64)>,
}

/// Lays out `children` in order, like Flutter's
/// `RenderViewportBase.layoutChildSequence` for forward growth. Returns the
/// first scroll offset correction a child asked for, or zero.
fn layout_child_sequence(
    ctx: &mut LayoutCtx<'_>,
    children: &[RenderId],
    s: Sequence,
    out: &mut Outcome,
) -> f64 {
    let initial_layout_offset = s.layout_offset;
    let mut scroll_offset = s.scroll_offset;
    let mut layout_offset = s.layout_offset;
    let mut remaining_cache_extent = s.remaining_cache_extent;
    let mut cache_origin = s.cache_origin;
    let mut max_paint_offset = layout_offset + s.overlap;
    let mut preceding_scroll_extent = 0.0;
    for &child in children {
        let sliver_scroll_offset = scroll_offset.max(0.0);
        let corrected_cache_origin = cache_origin.max(0.0 - sliver_scroll_offset);
        let cache_extent_correction = cache_origin - corrected_cache_origin;
        let constraints = SliverConstraints {
            axis_direction: s.axis_direction,
            growth_direction: GrowthDirection::Forward,
            user_scroll_direction: s.user_scroll_direction,
            scroll_offset: sliver_scroll_offset,
            preceding_scroll_extent,
            overlap: max_paint_offset - layout_offset,
            remaining_paint_extent: (s.remaining_paint_extent - layout_offset + initial_layout_offset)
                .max(0.0),
            cross_axis_extent: s.cross_axis_extent,
            cross_axis_direction: s.cross_axis_direction,
            viewport_main_axis_extent: s.main_axis_extent,
            remaining_cache_extent: (remaining_cache_extent + cache_extent_correction).max(0.0),
            cache_origin: corrected_cache_origin,
        };
        let mut geometry = ctx.layout_sliver_child(child, constraints);
        if let Some(correction) = geometry.scroll_offset_correction {
            if !s.ignore_corrections {
                return correction;
            }
            geometry = crate::sliver::SliverGeometry::ZERO;
        }
        let effective_layout_offset = layout_offset + geometry.paint_origin;
        let child_layout_offset = if geometry.visible || scroll_offset > 0.0 {
            effective_layout_offset
        } else {
            -scroll_offset + initial_layout_offset
        };
        out.layout_offsets.push((child, child_layout_offset));
        max_paint_offset = (effective_layout_offset + geometry.paint_extent).max(max_paint_offset);
        scroll_offset -= geometry.scroll_extent;
        preceding_scroll_extent += geometry.scroll_extent;
        layout_offset += geometry.layout_extent;
        if geometry.cache_extent != 0.0 {
            remaining_cache_extent -= geometry.cache_extent - cache_extent_correction;
            cache_origin = (corrected_cache_origin + geometry.cache_extent).min(0.0);
        }
        // Flutter's `updateOutOfBandData`.
        out.max_scroll_extent += geometry.scroll_extent;
        out.shrink_wrap_extent += geometry.max_paint_extent;
        out.has_visual_overflow |= geometry.has_visual_overflow;
    }
    0.0
}

/// The paint offset of a child laid out at `layout_offset`, Flutter's
/// `_computeAbsolutePaintOffset` for forward growth.
fn absolute_paint_offset(
    axis_direction: AxisDirection,
    size: Size,
    layout_offset: f64,
    paint_extent: f64,
) -> Offset {
    match axis_direction {
        AxisDirection::Up => Offset::new(0.0, size.height - (layout_offset + paint_extent)),
        AxisDirection::Right => Offset::new(layout_offset, 0.0),
        AxisDirection::Down => Offset::new(0.0, layout_offset),
        AxisDirection::Left => Offset::new(size.width - (layout_offset + paint_extent), 0.0),
    }
}

/// Positions every child of `out` now that the viewport's size is known.
fn position_children(ctx: &mut LayoutCtx<'_>, axis_direction: AxisDirection, size: Size, out: &Outcome) {
    for &(child, layout_offset) in &out.layout_offsets {
        let paint_extent = ctx.child_sliver_geometry(child).map_or(0.0, |g| g.paint_extent);
        let offset = absolute_paint_offset(axis_direction, size, layout_offset, paint_extent);
        ctx.position_child(child, offset);
    }
}

/// Paints the visible children, last first, so the first child ends up on
/// top, clipped to the viewport when a child overflows. Flutter's
/// `RenderViewportBase.paint` with `RenderViewport.childrenInPaintOrder`.
fn paint_viewport(ctx: &mut PaintCtx<'_>, offset: Offset, clip: bool) {
    if ctx.child().is_none() {
        return;
    }
    if clip {
        let rect = Rect::from_origin_size(offset, ctx.size());
        ctx.canvas().save();
        ctx.canvas().clip_rect(rect);
    }
    for child in ctx.children().rev() {
        if ctx.child_sliver_geometry(child).is_some_and(|g| g.visible) {
            let child_offset = ctx.child_offset(child);
            ctx.paint_child(child, offset + child_offset);
        }
    }
    if clip {
        ctx.canvas().restore();
    }
}

/// Hit tests the visible children, first child first, then reports the
/// viewport itself as hit anywhere inside it, like Flutter's
/// `RenderViewportBase` (whose `hitTestSelf` is true, so scroll gestures
/// work over empty space). Positions outside the viewport hit nothing, so
/// clipped-out content is never hit.
fn hit_test_viewport(ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
    if !ctx.size().contains(position) {
        return false;
    }
    for child in ctx.children() {
        if ctx.child_sliver_geometry(child).is_some_and(|g| g.visible) {
            let child_offset = ctx.child_offset(child);
            if ctx.hit_test_child(child, position - child_offset) {
                break;
            }
        }
    }
    ctx.add_self(position);
    true
}

/// Describes a scrollable at `pixels` within `[min, max]`, like Flutter's
/// `_RenderScrollSemantics` with the actions of
/// `ScrollPosition._updateSemanticActions`.
///
/// The viewport becomes its own node and keeps its children as separate
/// nodes. It reports its position and extents, and offers the scroll
/// action toward earlier content when `pixels > min` and toward later
/// content when `pixels < max`. For a downward list, later content is
/// revealed by `ScrollUp` (the content moves up), as in Flutter.
pub(crate) fn describe_scroll_semantics(
    config: &mut SemanticsConfiguration,
    axis_direction: AxisDirection,
    pixels: f64,
    min: f64,
    max: f64,
) {
    config.is_semantic_boundary = true;
    config.explicit_child_nodes = true;
    config.scroll_position = Some(pixels);
    config.scroll_extent_min = Some(min);
    config.scroll_extent_max = Some(max);
    let (forward, backward) = match axis_direction {
        AxisDirection::Up => (SemanticsAction::ScrollDown, SemanticsAction::ScrollUp),
        AxisDirection::Down => (SemanticsAction::ScrollUp, SemanticsAction::ScrollDown),
        AxisDirection::Left => (SemanticsAction::ScrollRight, SemanticsAction::ScrollLeft),
        AxisDirection::Right => (SemanticsAction::ScrollLeft, SemanticsAction::ScrollRight),
    };
    if pixels > min {
        config.actions.insert(backward);
    }
    if pixels < max {
        config.actions.insert(forward);
    }
}

/// `rect` grown by `before` on the leading and `after` on the trailing
/// side of `axis`.
pub(crate) fn grow_along(rect: Rect, axis: Axis, before: f64, after: f64) -> Rect {
    match axis {
        Axis::Horizontal => Rect::from_ltrb(rect.left - before, rect.top, rect.right + after, rect.bottom),
        Axis::Vertical => Rect::from_ltrb(rect.left, rect.top - before, rect.right, rect.bottom + after),
    }
}

/// Flutter's `RenderViewportBase.visitChildrenForSemantics`: the slivers in
/// paint order (last first) that are visible or in the cache area.
fn visit_viewport_children(ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
    for child in ctx.children().rev() {
        if ctx
            .child_sliver_geometry(child)
            .is_some_and(|g| g.visible || g.cache_extent > 0.0)
        {
            visit(child);
        }
    }
}

/// Flutter's `RenderViewportBase.describeSemanticsClip`: the viewport
/// grown by the cache extent along the main axis, so children in the cache
/// area are kept (marked hidden by the paint clip).
fn viewport_semantics_clip(size: Size, axis: Axis, cache_extent: f64) -> Rect {
    let cache = finite_or(cache_extent, 0.0).max(0.0);
    grow_along(Rect::from_origin_size(Offset::ZERO, size), axis, cache, cache)
}

/// A box that shows a window onto its sliver children, scrolled by
/// `offset`, like Flutter's `RenderViewport`.
///
/// It takes the biggest size its constraints allow, so they must be
/// bounded; unbounded constraints are reported as
/// [`LayoutError::UnboundedViewport`] and replaced by the smallest size. The
/// slivers are laid out one after another along `axis_direction`, starting
/// `anchor` of the way down the viewport, with `cache_extent` pixels of
/// extra content laid out before and after the visible area.
///
/// When a sliver asks for a scroll offset correction, the viewport adds it
/// to `offset` and lays the slivers out again, up to
/// [`MAX_LAYOUT_CYCLES`] times. The total is exposed by
/// [`applied_correction`](Self::applied_correction) so the widget layer can
/// update its scroll position.
///
/// Children must be slivers. It clips to its bounds when a child reports
/// visual overflow and `clip_behavior` clips, paints only visible children,
/// and is hit anywhere inside its bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderViewport {
    /// The direction in which the scroll offset increases. Defaults to down.
    pub axis_direction: AxisDirection,
    /// The direction in which positions increase across the main axis.
    /// Must be on the other axis; otherwise right or down is used.
    pub cross_axis_direction: AxisDirection,
    /// The scroll position in pixels. Changing it with
    /// [`set_offset`](Self::set_offset) or
    /// [`RenderTree::update`] lays the slivers out again. Layout adds any
    /// scroll offset correction to it.
    pub offset: f64,
    /// Where the zero scroll offset sits, as a fraction of the viewport's
    /// main axis extent from its leading edge. Clamped to `[0, 1]`.
    pub anchor: f64,
    /// Pixels of content laid out before and after the visible area, so it
    /// is ready when it scrolls in. Defaults to [`DEFAULT_CACHE_EXTENT`].
    pub cache_extent: f64,
    /// How to clip when a child overflows. Defaults to [`Clip::HardEdge`].
    pub clip_behavior: Clip,
    /// The direction the user is scrolling, passed to the slivers.
    pub user_scroll_direction: ScrollDirection,
    min_scroll_extent: f64,
    max_scroll_extent: f64,
    viewport_dimension: f64,
    has_visual_overflow: bool,
    applied_correction: f64,
}

impl Default for RenderViewport {
    fn default() -> Self {
        Self::new(AxisDirection::Down)
    }
}

impl RenderViewport {
    /// A viewport scrolling toward `axis_direction`, at offset zero, with a
    /// right or down cross axis.
    pub fn new(axis_direction: AxisDirection) -> Self {
        Self {
            axis_direction,
            cross_axis_direction: effective_cross_axis_direction(axis_direction, axis_direction),
            offset: 0.0,
            anchor: 0.0,
            cache_extent: DEFAULT_CACHE_EXTENT,
            clip_behavior: Clip::HardEdge,
            user_scroll_direction: ScrollDirection::Idle,
            min_scroll_extent: 0.0,
            max_scroll_extent: 0.0,
            viewport_dimension: 0.0,
            has_visual_overflow: false,
            applied_correction: 0.0,
        }
    }

    /// This viewport at scroll offset `pixels`.
    pub fn with_offset(mut self, pixels: f64) -> Self {
        self.offset = pixels;
        self
    }

    /// This viewport with `cache_extent`.
    pub fn with_cache_extent(mut self, cache_extent: f64) -> Self {
        self.cache_extent = cache_extent;
        self
    }

    /// Sets the scroll offset of the viewport at `id` to `pixels`, marking
    /// it as needing layout only if the value changed. Returns false for a
    /// stale id or a node that is not a `RenderViewport`.
    pub fn set_offset(tree: &mut RenderTree, id: RenderId, pixels: f64) -> bool {
        tree.update_with::<Self>(id, |v| {
            if v.offset == pixels {
                Dirty::None
            } else {
                v.offset = pixels;
                Dirty::Layout
            }
        })
    }

    /// The smallest scroll offset that shows content, after the last
    /// layout. Zero unless `anchor` is set and content is laid out before
    /// the anchor, which forward-only slivers never do.
    pub fn min_scroll_extent(&self) -> f64 {
        self.min_scroll_extent
    }

    /// The largest scroll offset that still fills the viewport, after the
    /// last layout: the slivers' total scroll extent minus the part of the
    /// viewport after the anchor, at least zero. Infinite for an endless
    /// list. An estimate while lazy slivers have not reached their end.
    pub fn max_scroll_extent(&self) -> f64 {
        self.max_scroll_extent
    }

    /// The viewport's extent along its main axis, after the last layout.
    pub fn viewport_dimension(&self) -> f64 {
        self.viewport_dimension
    }

    /// Whether a child painted outside its paint extent in the last layout,
    /// which makes the viewport clip.
    pub fn has_visual_overflow(&self) -> bool {
        self.has_visual_overflow
    }

    /// The total scroll offset correction added to `offset` during the last
    /// layout. Zero when no sliver asked for one.
    pub fn applied_correction(&self) -> f64 {
        self.applied_correction
    }

    /// The size for `constraints`: the biggest allowed, with an unbounded
    /// axis replaced by its minimum. Also returns whether an axis was
    /// unbounded.
    fn size_for(constraints: BoxConstraints) -> (Size, bool) {
        let biggest = constraints.biggest();
        let smallest = constraints.smallest();
        let unbounded = !biggest.is_finite();
        let size = Size::new(
            finite_or(biggest.width, finite_or(smallest.width, 0.0)),
            finite_or(biggest.height, finite_or(smallest.height, 0.0)),
        );
        (size, unbounded)
    }

    /// One layout attempt at `corrected_offset`, Flutter's
    /// `RenderViewport._attemptLayout` without reverse slivers.
    fn attempt_layout(
        &self,
        ctx: &mut LayoutCtx<'_>,
        children: &[RenderId],
        (main_axis_extent, cross_axis_extent): (f64, f64),
        corrected_offset: f64,
        ignore_corrections: bool,
        out: &mut Outcome,
    ) -> f64 {
        *out = Outcome::default();
        let anchor = clamp_f64(self.anchor, 0.0, 1.0);
        let cache_extent = finite_or(self.cache_extent, 0.0).max(0.0);
        let center_offset = main_axis_extent * anchor - corrected_offset;
        let reverse_remaining_paint_extent = clamp_f64(center_offset, 0.0, main_axis_extent);
        let forward_remaining_paint_extent =
            clamp_f64(main_axis_extent - center_offset, 0.0, main_axis_extent);
        let full_cache_extent = main_axis_extent + 2.0 * cache_extent;
        let center_cache_offset = center_offset + cache_extent;
        let forward_remaining_cache_extent =
            clamp_f64(full_cache_extent - center_cache_offset, 0.0, full_cache_extent);
        let sequence = Sequence {
            axis_direction: self.axis_direction,
            cross_axis_direction: effective_cross_axis_direction(
                self.axis_direction,
                self.cross_axis_direction,
            ),
            user_scroll_direction: self.user_scroll_direction,
            scroll_offset: (-center_offset).max(0.0),
            overlap: (-center_offset).min(0.0),
            layout_offset: if center_offset >= main_axis_extent {
                center_offset
            } else {
                reverse_remaining_paint_extent
            },
            remaining_paint_extent: forward_remaining_paint_extent,
            main_axis_extent,
            cross_axis_extent,
            remaining_cache_extent: forward_remaining_cache_extent,
            cache_origin: clamp_f64(center_offset, -cache_extent, 0.0),
            ignore_corrections,
        };
        layout_child_sequence(ctx, children, sequence, out)
    }
}

impl RenderObject for RenderViewport {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let (size, unbounded) = Self::size_for(constraints);
        if unbounded {
            ctx.report(LayoutError::UnboundedViewport(ctx.id()));
        }
        let axis = self.axis_direction.axis();
        let main_axis_extent = size.along(axis);
        let cross_axis_extent = size.along(axis.flip());
        self.viewport_dimension = main_axis_extent;
        self.applied_correction = 0.0;
        if !self.offset.is_finite() {
            self.offset = 0.0;
        }
        let children = ctx.children();
        if children.is_empty() {
            self.min_scroll_extent = 0.0;
            self.max_scroll_extent = 0.0;
            self.has_visual_overflow = false;
            return size;
        }
        let mut out = Outcome::default();
        let mut settled = false;
        for _ in 0..MAX_LAYOUT_CYCLES {
            let correction = self.attempt_layout(
                ctx,
                &children,
                (main_axis_extent, cross_axis_extent),
                self.offset,
                false,
                &mut out,
            );
            if correction == 0.0 {
                settled = true;
                break;
            }
            self.offset += correction;
            self.applied_correction += correction;
        }
        if !settled {
            // Give every child a layout even though the slivers did not
            // agree on an offset, so nothing is left dirty.
            self.attempt_layout(
                ctx,
                &children,
                (main_axis_extent, cross_axis_extent),
                self.offset,
                true,
                &mut out,
            );
        }
        let anchor = clamp_f64(self.anchor, 0.0, 1.0);
        self.min_scroll_extent = (main_axis_extent * anchor).min(0.0);
        self.max_scroll_extent = (out.max_scroll_extent - main_axis_extent * (1.0 - anchor)).max(0.0);
        self.has_visual_overflow = out.has_visual_overflow;
        position_children(ctx, self.axis_direction, size, &out);
        size
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        Self::size_for(constraints).0
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_viewport(
            ctx,
            offset,
            self.has_visual_overflow && self.clip_behavior.clips(),
        );
    }

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        describe_scroll_semantics(
            config,
            self.axis_direction,
            self.offset,
            self.min_scroll_extent(),
            self.max_scroll_extent,
        );
    }

    /// Flutter's `RenderViewportBase.describeApproximatePaintClip`: the
    /// viewport, unless `clip_behavior` does not clip.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        self.clip_behavior
            .clips()
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }

    fn semantics_clip(&self, size: Size) -> Option<Rect> {
        Some(viewport_semantics_clip(
            size,
            self.axis_direction.axis(),
            self.cache_extent,
        ))
    }

    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        visit_viewport_children(ctx, visit);
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        hit_test_viewport(ctx, position)
    }
}

/// A viewport that sizes itself to its slivers along the main axis, like
/// Flutter's `RenderShrinkWrappingViewport`.
///
/// Its main axis extent is the sum of the slivers' max paint extents,
/// constrained by the incoming constraints, which may be unbounded on the
/// main axis. The cross axis must be bounded. It has no anchor. Lazy lists
/// inside an unbounded shrink-wrapping viewport lay out (and request) every
/// child, as in Flutter.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderShrinkWrappingViewport {
    /// The direction in which the scroll offset increases. Defaults to down.
    pub axis_direction: AxisDirection,
    /// The direction in which positions increase across the main axis.
    pub cross_axis_direction: AxisDirection,
    /// The scroll position in pixels. Layout adds any correction to it.
    pub offset: f64,
    /// Pixels of content laid out before and after the visible area.
    pub cache_extent: f64,
    /// How to clip when a child overflows. Defaults to [`Clip::HardEdge`].
    pub clip_behavior: Clip,
    /// The direction the user is scrolling, passed to the slivers.
    pub user_scroll_direction: ScrollDirection,
    max_scroll_extent: f64,
    viewport_dimension: f64,
    has_visual_overflow: bool,
    applied_correction: f64,
}

impl Default for RenderShrinkWrappingViewport {
    fn default() -> Self {
        Self::new(AxisDirection::Down)
    }
}

impl RenderShrinkWrappingViewport {
    /// A shrink-wrapping viewport scrolling toward `axis_direction`.
    pub fn new(axis_direction: AxisDirection) -> Self {
        Self {
            axis_direction,
            cross_axis_direction: effective_cross_axis_direction(axis_direction, axis_direction),
            offset: 0.0,
            cache_extent: DEFAULT_CACHE_EXTENT,
            clip_behavior: Clip::HardEdge,
            user_scroll_direction: ScrollDirection::Idle,
            max_scroll_extent: 0.0,
            viewport_dimension: 0.0,
            has_visual_overflow: false,
            applied_correction: 0.0,
        }
    }

    /// This viewport at scroll offset `pixels`.
    pub fn with_offset(mut self, pixels: f64) -> Self {
        self.offset = pixels;
        self
    }

    /// Sets the scroll offset of the viewport at `id`, marking layout only
    /// if it changed. False for a stale id or another type.
    pub fn set_offset(tree: &mut RenderTree, id: RenderId, pixels: f64) -> bool {
        tree.update_with::<Self>(id, |v| {
            if v.offset == pixels {
                Dirty::None
            } else {
                v.offset = pixels;
                Dirty::Layout
            }
        })
    }

    /// Always zero: there is no anchor.
    pub fn min_scroll_extent(&self) -> f64 {
        0.0
    }

    /// The content extent minus the viewport's extent, at least zero.
    pub fn max_scroll_extent(&self) -> f64 {
        self.max_scroll_extent
    }

    /// The viewport's extent along its main axis, after the last layout.
    pub fn viewport_dimension(&self) -> f64 {
        self.viewport_dimension
    }

    /// Whether the last layout overflowed (a child overflowed, or the
    /// offset was negative), which makes the viewport clip.
    pub fn has_visual_overflow(&self) -> bool {
        self.has_visual_overflow
    }

    /// The total correction added to `offset` during the last layout.
    pub fn applied_correction(&self) -> f64 {
        self.applied_correction
    }

    /// One attempt, Flutter's `RenderShrinkWrappingViewport._attemptLayout`.
    fn attempt_layout(
        &self,
        ctx: &mut LayoutCtx<'_>,
        children: &[RenderId],
        (main_axis_extent, cross_axis_extent): (f64, f64),
        corrected_offset: f64,
        ignore_corrections: bool,
        out: &mut Outcome,
    ) -> f64 {
        *out = Outcome::default();
        let cache_extent = finite_or(self.cache_extent, 0.0).max(0.0);
        let sequence = Sequence {
            axis_direction: self.axis_direction,
            cross_axis_direction: effective_cross_axis_direction(
                self.axis_direction,
                self.cross_axis_direction,
            ),
            user_scroll_direction: self.user_scroll_direction,
            scroll_offset: corrected_offset.max(0.0),
            overlap: corrected_offset.min(0.0),
            layout_offset: (-corrected_offset).max(0.0),
            remaining_paint_extent: main_axis_extent + corrected_offset.min(0.0),
            main_axis_extent,
            cross_axis_extent,
            remaining_cache_extent: main_axis_extent + 2.0 * cache_extent,
            cache_origin: -cache_extent,
            ignore_corrections,
        };
        let correction = layout_child_sequence(ctx, children, sequence, out);
        out.has_visual_overflow |= corrected_offset < 0.0;
        correction
    }
}

impl RenderObject for RenderShrinkWrappingViewport {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let axis = self.axis_direction.axis();
        let cross_axis = axis.flip();
        let mut cross_axis_extent = constraints.max_along(cross_axis);
        if !cross_axis_extent.is_finite() {
            ctx.report(LayoutError::UnboundedViewport(ctx.id()));
            cross_axis_extent = finite_or(constraints.min_along(cross_axis), 0.0);
        }
        self.applied_correction = 0.0;
        if !self.offset.is_finite() {
            self.offset = 0.0;
        }
        let children = ctx.children();
        if children.is_empty() {
            let main = finite_or(constraints.min_along(axis), 0.0);
            self.viewport_dimension = main;
            self.max_scroll_extent = 0.0;
            self.has_visual_overflow = false;
            return Size::from_axes(axis, main, cross_axis_extent);
        }
        let main_axis_extent = constraints.max_along(axis);
        let mut out = Outcome::default();
        let mut settled = false;
        for _ in 0..MAX_LAYOUT_CYCLES {
            let correction = self.attempt_layout(
                ctx,
                &children,
                (main_axis_extent, cross_axis_extent),
                self.offset,
                false,
                &mut out,
            );
            if correction == 0.0 {
                settled = true;
                break;
            }
            self.offset += correction;
            self.applied_correction += correction;
        }
        if !settled {
            self.attempt_layout(
                ctx,
                &children,
                (main_axis_extent, cross_axis_extent),
                self.offset,
                true,
                &mut out,
            );
        }
        let min = finite_or(constraints.min_along(axis), 0.0);
        let effective_extent = finite_or(
            clamp_f64(out.shrink_wrap_extent, min, constraints.max_along(axis)),
            min,
        );
        self.viewport_dimension = effective_extent;
        self.max_scroll_extent = (out.max_scroll_extent - effective_extent).max(0.0);
        self.has_visual_overflow = out.has_visual_overflow;
        let size = Size::from_axes(axis, effective_extent, cross_axis_extent);
        position_children(ctx, self.axis_direction, size, &out);
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_viewport(
            ctx,
            offset,
            self.has_visual_overflow && self.clip_behavior.clips(),
        );
    }

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        describe_scroll_semantics(
            config,
            self.axis_direction,
            self.offset,
            self.min_scroll_extent(),
            self.max_scroll_extent,
        );
    }

    /// Flutter's `RenderViewportBase.describeApproximatePaintClip`: the
    /// viewport, unless `clip_behavior` does not clip.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        self.clip_behavior
            .clips()
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }

    fn semantics_clip(&self, size: Size) -> Option<Rect> {
        Some(viewport_semantics_clip(
            size,
            self.axis_direction.axis(),
            self.cache_extent,
        ))
    }

    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        visit_viewport_children(ctx, visit);
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        hit_test_viewport(ctx, position)
    }
}
