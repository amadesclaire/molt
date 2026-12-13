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
//! [`RenderViewport`] supports Flutter's `center`: the children from the
//! center on grow forward from scroll offset zero, the children before it
//! grow in reverse (the one right before the center first), so content can
//! sit at negative scroll offsets and
//! [`min_scroll_extent`](RenderViewport::min_scroll_extent) can be
//! negative. `anchor` places scroll offset zero within the viewport.
//! [`RenderShrinkWrappingViewport`] only grows forward, as in Flutter.
//!
//! Pinned slivers (persistent headers) report
//! `max_scroll_obstruction_extent`, which
//! [`RenderViewport::max_scroll_obstruction_extent_before`] adds up, and
//! paint past their layout extent, which the viewport hands to the
//! following slivers as `overlap`.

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
    growth_direction: GrowthDirection,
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
    /// Sum of the scroll extents of the reverse slivers, negated.
    min_scroll_extent: f64,
    max_scroll_extent: f64,
    shrink_wrap_extent: f64,
    has_visual_overflow: bool,
    /// Each laid out child with its layout offset, Flutter's
    /// `SliverLogicalParentData.layoutOffset`, turned into a paint offset
    /// once the viewport's size is known, and its growth direction.
    layout_offsets: Vec<(RenderId, f64, GrowthDirection)>,
}

/// Lays out `children` in order, like Flutter's
/// `RenderViewportBase.layoutChildSequence`. `children` is already in the
/// order of `advance`: forward from the center, or backward from the child
/// before it. Returns the first scroll offset correction a child asked for,
/// or zero.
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
    let user_scroll_direction = s.user_scroll_direction.apply_growth_direction(s.growth_direction);
    for &child in children {
        let sliver_scroll_offset = scroll_offset.max(0.0);
        let corrected_cache_origin = cache_origin.max(0.0 - sliver_scroll_offset);
        let cache_extent_correction = cache_origin - corrected_cache_origin;
        let constraints = SliverConstraints {
            axis_direction: s.axis_direction,
            growth_direction: s.growth_direction,
            user_scroll_direction,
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
        out.layout_offsets
            .push((child, child_layout_offset, s.growth_direction));
        max_paint_offset = (effective_layout_offset + geometry.paint_extent).max(max_paint_offset);
        scroll_offset -= geometry.scroll_extent;
        preceding_scroll_extent += geometry.scroll_extent;
        layout_offset += geometry.layout_extent;
        if geometry.cache_extent != 0.0 {
            remaining_cache_extent -= geometry.cache_extent - cache_extent_correction;
            cache_origin = (corrected_cache_origin + geometry.cache_extent).min(0.0);
        }
        // Flutter's `updateOutOfBandData`.
        match s.growth_direction {
            GrowthDirection::Forward => out.max_scroll_extent += geometry.scroll_extent,
            GrowthDirection::Reverse => out.min_scroll_extent -= geometry.scroll_extent,
        }
        out.shrink_wrap_extent += geometry.max_paint_extent;
        out.has_visual_overflow |= geometry.has_visual_overflow;
    }
    0.0
}

/// The paint offset of a child laid out at `layout_offset`, Flutter's
/// `computeAbsolutePaintOffset`. `axis_direction` already has the child's
/// growth direction applied.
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
    for &(child, layout_offset, growth) in &out.layout_offsets {
        let paint_extent = ctx.child_sliver_geometry(child).map_or(0.0, |g| g.paint_extent);
        let direction = axis_direction.apply_growth_direction(growth);
        let offset = absolute_paint_offset(direction, size, layout_offset, paint_extent);
        ctx.position_child(child, offset);
    }
}

/// The index of `center` in `children`, or 0 when it is `None` or not one
/// of them (then the first child is the center).
fn center_index(children: &[RenderId], center: Option<RenderId>) -> usize {
    center
        .and_then(|c| children.iter().position(|&x| x == c))
        .unwrap_or(0)
}

/// Flutter's `RenderViewport.childrenInPaintOrder`: the reverse slivers
/// from the farthest to the nearest, then the forward ones from the last
/// to the center, so the center is painted last (on top).
fn children_in_paint_order(children: &[RenderId], center: usize) -> Vec<RenderId> {
    let center = center.min(children.len());
    let mut order: Vec<RenderId> = children[..center].to_vec();
    order.extend(children[center..].iter().rev());
    order
}

/// Flutter's `RenderViewport.childrenInHitTestOrder`: the center and the
/// forward slivers after it, then the reverse ones from the nearest.
fn children_in_hit_test_order(children: &[RenderId], center: usize) -> Vec<RenderId> {
    let center = center.min(children.len());
    let mut order: Vec<RenderId> = children[center..].to_vec();
    order.extend(children[..center].iter().rev());
    order
}

/// Paints the visible children in `order`, clipped to the viewport when a
/// child overflows. Flutter's `RenderViewportBase.paint`.
fn paint_viewport(ctx: &mut PaintCtx<'_>, offset: Offset, clip: bool, order: &[RenderId]) {
    if ctx.child().is_none() {
        return;
    }
    if clip {
        let rect = Rect::from_origin_size(offset, ctx.size());
        ctx.canvas().save();
        ctx.canvas().clip_rect(rect);
    }
    for &child in order {
        if ctx.child_sliver_geometry(child).is_some_and(|g| g.visible) {
            let child_offset = ctx.child_offset(child);
            ctx.paint_child(child, offset + child_offset);
        }
    }
    if clip {
        ctx.canvas().restore();
    }
}

/// Hit tests the visible children in `order`, then reports the viewport
/// itself as hit anywhere inside it, like Flutter's `RenderViewportBase`
/// (whose `hitTestSelf` is true, so scroll gestures work over empty
/// space). Positions outside the viewport hit nothing, so clipped-out
/// content is never hit.
fn hit_test_viewport(ctx: &mut HitTestCtx<'_>, position: Offset, order: &[RenderId]) -> bool {
    if !ctx.size().contains(position) {
        return false;
    }
    for &child in order {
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
/// paint `order` that are visible or in the cache area.
fn visit_viewport_children(ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId), order: &[RenderId]) {
    for &child in order {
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
/// [`LayoutError::UnboundedViewport`] and replaced by the smallest size.
/// Scroll offset zero sits `anchor` of the way down the viewport, at the
/// leading edge of the `center` child (the first child when unset). The
/// center and the children after it are laid out one after another along
/// `axis_direction`; the children before it are laid out in reverse, the
/// one right before the center first, growing against `axis_direction`
/// into negative scroll offsets. `cache_extent` pixels of extra content are
/// laid out before and after the visible area.
///
/// The center is painted last (on top) and hit tested first, then the
/// slivers after it, then the ones before it, as in Flutter.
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
    /// The child at scroll offset zero, Flutter's `center`. `None`, or an id
    /// that is not a child, means the first child. Children before it grow
    /// in reverse.
    pub center: Option<RenderId>,
    /// Whether the semantics node has
    /// [`HasImplicitScrolling`](molt_semantics::SemanticsFlag::HasImplicitScrolling),
    /// Flutter's `allowImplicitScrolling` (true for a `PageView`). Defaults
    /// to false.
    pub allow_implicit_scrolling: bool,
    min_scroll_extent: f64,
    max_scroll_extent: f64,
    viewport_dimension: f64,
    has_visual_overflow: bool,
    applied_correction: f64,
    semantic_child_count: Option<usize>,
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
            center: None,
            allow_implicit_scrolling: false,
            min_scroll_extent: 0.0,
            max_scroll_extent: 0.0,
            viewport_dimension: 0.0,
            has_visual_overflow: false,
            applied_correction: 0.0,
            semantic_child_count: None,
        }
    }

    /// This viewport at scroll offset `pixels`.
    pub fn with_offset(mut self, pixels: f64) -> Self {
        self.offset = pixels;
        self
    }

    /// This viewport with `center` as the child at scroll offset zero.
    pub fn with_center(mut self, center: RenderId) -> Self {
        self.center = Some(center);
        self
    }

    /// This viewport with `anchor`.
    pub fn with_anchor(mut self, anchor: f64) -> Self {
        self.anchor = anchor;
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

    /// The smallest scroll offset that still fills the viewport, after the
    /// last layout: minus the scroll extent of the slivers before the
    /// center, plus the part of the viewport before the anchor, at most
    /// zero. Negative only when there are reverse slivers.
    pub fn min_scroll_extent(&self) -> f64 {
        self.min_scroll_extent
    }

    /// The number of children the slivers report through
    /// [`RenderObject::semantic_child_count`] (their total, as of the last
    /// layout), which the semantics node reports as `scroll_child_count`.
    /// `None` when no sliver knows its count.
    pub fn semantic_child_count(&self) -> Option<usize> {
        self.semantic_child_count
    }

    /// The total `max_scroll_obstruction_extent` of the slivers that come
    /// before `child` in its growth direction, starting at the center,
    /// like Flutter's `RenderViewport.maxScrollObstructionExtentBefore`:
    /// how much of the viewport pinned slivers (such as a pinned persistent
    /// header) can cover in front of `child`. Read after layout. `None` if
    /// `viewport` is not a `RenderViewport` or `child` is not one of its
    /// children.
    pub fn max_scroll_obstruction_extent_before(
        tree: &RenderTree,
        viewport: RenderId,
        child: RenderId,
    ) -> Option<f64> {
        let (before, _) = Self::slivers_before(tree, viewport, child)?;
        Some(
            before
                .iter()
                .filter_map(|&c| tree.sliver_geometry(c))
                .map(|g| g.max_scroll_obstruction_extent)
                .sum(),
        )
    }

    /// The scroll offset of the point `scroll_offset_within_child` into
    /// `child`, like Flutter's `RenderViewport.scrollOffsetOf`: forward
    /// slivers count up from the center, reverse ones count down from it.
    /// Read after layout. `None` if `viewport` is not a `RenderViewport` or
    /// `child` is not one of its children.
    pub fn scroll_offset_of(
        tree: &RenderTree,
        viewport: RenderId,
        child: RenderId,
        scroll_offset_within_child: f64,
    ) -> Option<f64> {
        let (before, growth) = Self::slivers_before(tree, viewport, child)?;
        let extent: f64 = before
            .iter()
            .filter_map(|&c| tree.sliver_geometry(c))
            .map(|g| g.scroll_extent)
            .sum();
        Some(match growth {
            GrowthDirection::Forward => extent + scroll_offset_within_child,
            GrowthDirection::Reverse => -extent - scroll_offset_within_child,
        })
    }

    /// The scroll offset that shows `target` (any laid out descendant of
    /// `viewport`) at `alignment` of the space left by pinned slivers: 0
    /// puts its leading edge right after them, 1 puts its trailing edge at
    /// the viewport's trailing edge, like Flutter's `getOffsetToReveal`
    /// with the obstruction adjustment of `showInViewport`.
    ///
    /// Computed from the current layout (through paint transforms for a
    /// descendant, from scroll extents for a sliver child), so it holds for
    /// any growth direction and anchor: unlike Flutter, the result accounts
    /// for the anchor, so alignment 0 always means the viewport's leading
    /// edge. `None` if `viewport` is
    /// not a laid out `RenderViewport`, or `target` is not below it.
    pub fn offset_to_reveal(
        tree: &RenderTree,
        viewport: RenderId,
        target: RenderId,
        alignment: f64,
    ) -> Option<f64> {
        let v = tree.object::<Self>(viewport)?;
        if !tree.is_ancestor_of(viewport, target) {
            return None;
        }
        let size = tree.size(viewport)?;
        let main = size.along(v.axis_direction.axis());
        if tree.parent(target) == Some(viewport) {
            // A sliver child: its size is only its painted part, so use its
            // whole scroll extent instead.
            let pinned = Self::max_scroll_obstruction_extent_before(tree, viewport, target)?;
            let extent = tree.sliver_geometry(target)?.scroll_extent;
            let (_, growth) = Self::slivers_before(tree, viewport, target)?;
            let start = Self::scroll_offset_of(tree, viewport, target, 0.0)?;
            let leading = match growth {
                GrowthDirection::Forward => start,
                GrowthDirection::Reverse => start - extent,
            };
            return Some(leading + main * v.anchor - pinned - (main - pinned - extent) * alignment);
        }
        let rect = tree
            .transform_to_ancestor(target, Some(viewport))
            .transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, tree.size(target)?));
        let mut sliver = target;
        while tree.parent(sliver) != Some(viewport) {
            sliver = tree.parent(sliver)?;
        }
        let pinned = Self::max_scroll_obstruction_extent_before(tree, viewport, sliver)?;
        let (leading, extent) = match v.axis_direction {
            AxisDirection::Down => (rect.top, rect.height()),
            AxisDirection::Up => (size.height - rect.bottom, rect.height()),
            AxisDirection::Right => (rect.left, rect.width()),
            AxisDirection::Left => (size.width - rect.right, rect.width()),
        };
        Some(v.offset + leading - pinned - (main - pinned - extent) * alignment)
    }

    /// The slivers from the center up to (not including) `child` in
    /// `child`'s growth direction, and that direction.
    fn slivers_before(
        tree: &RenderTree,
        viewport: RenderId,
        child: RenderId,
    ) -> Option<(Vec<RenderId>, GrowthDirection)> {
        let v = tree.object::<Self>(viewport)?;
        let children: Vec<RenderId> = tree.children(viewport).collect();
        let position = children.iter().position(|&c| c == child)?;
        let center = center_index(&children, v.center);
        Some(if position >= center {
            (children[center..position].to_vec(), GrowthDirection::Forward)
        } else {
            (
                children[position + 1..center].iter().rev().copied().collect(),
                GrowthDirection::Reverse,
            )
        })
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
    /// `RenderViewport._attemptLayout`. `forward` holds the center and the
    /// children after it, `reverse` the children before it, nearest first.
    #[allow(clippy::too_many_arguments)]
    fn attempt_layout(
        &self,
        ctx: &mut LayoutCtx<'_>,
        forward: &[RenderId],
        reverse: &[RenderId],
        (main_axis_extent, cross_axis_extent): (f64, f64),
        corrected_offset: f64,
        ignore_corrections: bool,
        out: &mut Outcome,
    ) -> f64 {
        *out = Outcome::default();
        let anchor = clamp_f64(self.anchor, 0.0, 1.0);
        let cache_extent = finite_or(self.cache_extent, 0.0).max(0.0);
        // The distance from the viewport's leading edge to scroll offset
        // zero, the line between the reverse and the forward slivers.
        let center_offset = main_axis_extent * anchor - corrected_offset;
        let reverse_remaining_paint_extent = clamp_f64(center_offset, 0.0, main_axis_extent);
        let forward_remaining_paint_extent =
            clamp_f64(main_axis_extent - center_offset, 0.0, main_axis_extent);
        let full_cache_extent = main_axis_extent + 2.0 * cache_extent;
        let center_cache_offset = center_offset + cache_extent;
        let reverse_remaining_cache_extent = clamp_f64(center_cache_offset, 0.0, full_cache_extent);
        let forward_remaining_cache_extent =
            clamp_f64(full_cache_extent - center_cache_offset, 0.0, full_cache_extent);
        let base = Sequence {
            axis_direction: self.axis_direction,
            growth_direction: GrowthDirection::Forward,
            cross_axis_direction: effective_cross_axis_direction(
                self.axis_direction,
                self.cross_axis_direction,
            ),
            user_scroll_direction: self.user_scroll_direction,
            scroll_offset: 0.0,
            overlap: 0.0,
            layout_offset: 0.0,
            remaining_paint_extent: 0.0,
            main_axis_extent,
            cross_axis_extent,
            remaining_cache_extent: 0.0,
            cache_origin: 0.0,
            ignore_corrections,
        };
        if !reverse.is_empty() {
            let correction = layout_child_sequence(
                ctx,
                reverse,
                Sequence {
                    growth_direction: GrowthDirection::Reverse,
                    scroll_offset: main_axis_extent.max(center_offset) - main_axis_extent,
                    overlap: 0.0,
                    layout_offset: forward_remaining_paint_extent,
                    remaining_paint_extent: reverse_remaining_paint_extent,
                    remaining_cache_extent: reverse_remaining_cache_extent,
                    cache_origin: clamp_f64(main_axis_extent - center_offset, -cache_extent, 0.0),
                    ..base
                },
                out,
            );
            if correction != 0.0 {
                return -correction;
            }
        }
        layout_child_sequence(
            ctx,
            forward,
            Sequence {
                scroll_offset: (-center_offset).max(0.0),
                overlap: if reverse.is_empty() {
                    (-center_offset).min(0.0)
                } else {
                    0.0
                },
                layout_offset: if center_offset >= main_axis_extent {
                    center_offset
                } else {
                    reverse_remaining_paint_extent
                },
                remaining_paint_extent: forward_remaining_paint_extent,
                remaining_cache_extent: forward_remaining_cache_extent,
                cache_origin: clamp_f64(center_offset, -cache_extent, 0.0),
                ..base
            },
            out,
        )
    }
}

/// The sum of the children's [`RenderObject::semantic_child_count`], or
/// `None` when none of them knows.
fn total_semantic_child_count(ctx: &LayoutCtx<'_>, children: &[RenderId]) -> Option<usize> {
    children
        .iter()
        .filter_map(|&c| ctx.tree().semantic_child_count(c))
        .reduce(usize::saturating_add)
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
            self.semantic_child_count = None;
            return size;
        }
        let center = center_index(&children, self.center);
        let forward = &children[center..];
        let reverse: Vec<RenderId> = children[..center].iter().rev().copied().collect();
        let mut out = Outcome::default();
        let mut settled = false;
        for _ in 0..MAX_LAYOUT_CYCLES {
            let correction = self.attempt_layout(
                ctx,
                forward,
                &reverse,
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
                forward,
                &reverse,
                (main_axis_extent, cross_axis_extent),
                self.offset,
                true,
                &mut out,
            );
        }
        let anchor = clamp_f64(self.anchor, 0.0, 1.0);
        self.min_scroll_extent = (out.min_scroll_extent + main_axis_extent * anchor).min(0.0);
        self.max_scroll_extent = (out.max_scroll_extent - main_axis_extent * (1.0 - anchor)).max(0.0);
        self.has_visual_overflow = out.has_visual_overflow;
        self.semantic_child_count = total_semantic_child_count(ctx, &children);
        position_children(ctx, self.axis_direction, size, &out);
        size
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        Self::size_for(constraints).0
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let children: Vec<RenderId> = ctx.children().collect();
        let order = children_in_paint_order(&children, center_index(&children, self.center));
        paint_viewport(
            ctx,
            offset,
            self.has_visual_overflow && self.clip_behavior.clips(),
            &order,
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
        config.scroll_child_count = self.semantic_child_count;
        config.set_has_implicit_scrolling(self.allow_implicit_scrolling);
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
        let children: Vec<RenderId> = ctx.children().collect();
        let order = children_in_paint_order(&children, center_index(&children, self.center));
        visit_viewport_children(ctx, visit, &order);
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let children: Vec<RenderId> = ctx.children().collect();
        let order = children_in_hit_test_order(&children, center_index(&children, self.center));
        hit_test_viewport(ctx, position, &order)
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
    /// See [`RenderViewport::allow_implicit_scrolling`].
    pub allow_implicit_scrolling: bool,
    max_scroll_extent: f64,
    viewport_dimension: f64,
    has_visual_overflow: bool,
    applied_correction: f64,
    semantic_child_count: Option<usize>,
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
            allow_implicit_scrolling: false,
            max_scroll_extent: 0.0,
            viewport_dimension: 0.0,
            has_visual_overflow: false,
            applied_correction: 0.0,
            semantic_child_count: None,
        }
    }

    /// See [`RenderViewport::semantic_child_count`].
    pub fn semantic_child_count(&self) -> Option<usize> {
        self.semantic_child_count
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
            growth_direction: GrowthDirection::Forward,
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
            self.semantic_child_count = None;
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
        self.semantic_child_count = total_semantic_child_count(ctx, &children);
        let size = Size::from_axes(axis, effective_extent, cross_axis_extent);
        position_children(ctx, self.axis_direction, size, &out);
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let order: Vec<RenderId> = ctx.children().rev().collect();
        paint_viewport(
            ctx,
            offset,
            self.has_visual_overflow && self.clip_behavior.clips(),
            &order,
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
        config.scroll_child_count = self.semantic_child_count;
        config.set_has_implicit_scrolling(self.allow_implicit_scrolling);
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
        let order: Vec<RenderId> = ctx.children().rev().collect();
        visit_viewport_children(ctx, visit, &order);
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let order: Vec<RenderId> = ctx.children().collect();
        hit_test_viewport(ctx, position, &order)
    }
}
