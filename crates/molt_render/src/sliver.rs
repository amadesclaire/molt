//! The sliver protocol's data: [`SliverConstraints`], [`SliverGeometry`] and
//! [`SliverMultiBoxParentData`], ported from Flutter's `rendering/sliver.dart`.
//!
//! A sliver is a render object laid out with
//! [`RenderObject::perform_sliver_layout`](crate::RenderObject::perform_sliver_layout)
//! instead of the box protocol. Its parent (a viewport, or another sliver
//! such as [`RenderSliverPadding`](crate::RenderSliverPadding)) hands it
//! constraints that describe the part of the scrollable area it can see,
//! and it answers with a geometry that says how much it scrolls and how much
//! it paints.
//!
//! # Coordinates
//!
//! Positions inside a sliver are physical, like everywhere else in molt. A
//! sliver's origin is the top-left corner of the region it paints, and its
//! node's size is that region: `paint_extent` along the main axis and
//! `cross_axis_extent` across it. A child of a sliver, box or sliver, is
//! positioned with [`LayoutCtx::position_child`](crate::LayoutCtx::position_child)
//! relative to that origin, so the generic paint and hit testing code works
//! unchanged. Flutter keeps the same value in `SliverPhysicalParentData.paintOffset`.
//!
//! Hit testing converts between this physical frame and Flutter's
//! main-axis/cross-axis positions with
//! [`SliverConstraints::sliver_position`] and
//! [`SliverConstraints::physical_position`].

use molt_core::{Axis, AxisDirection, BoxConstraints, GrowthDirection, Offset, ScrollDirection, Size};

/// Tolerance for floating point comparisons in sliver layout, Flutter's
/// `precisionErrorTolerance`.
pub const PRECISION_ERROR_TOLERANCE: f64 = 1e-10;

/// Which layout protocol a render object speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayoutProtocol {
    /// [`BoxConstraints`] in, a size out:
    /// [`perform_layout`](crate::RenderObject::perform_layout).
    Box,
    /// [`SliverConstraints`] in, a [`SliverGeometry`] out:
    /// [`perform_sliver_layout`](crate::RenderObject::perform_sliver_layout).
    Sliver,
}

/// What a sliver can see of the scrollable area, like Flutter's
/// `SliverConstraints`.
///
/// All extents are in logical pixels along the main axis (the axis of
/// `axis_direction`) unless their name says cross axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverConstraints {
    /// The direction in which `scroll_offset` and `remaining_paint_extent`
    /// increase: the viewport's axis direction.
    pub axis_direction: AxisDirection,
    /// Which way the sliver's content is ordered relative to
    /// `axis_direction`.
    pub growth_direction: GrowthDirection,
    /// Which way the user is scrolling, relative to `growth_direction`.
    pub user_scroll_direction: ScrollDirection,
    /// How far the start of this sliver has scrolled past the leading edge
    /// of the viewport, in the sliver's own coordinate space. Zero when the
    /// sliver starts at or after the leading edge.
    pub scroll_offset: f64,
    /// The total scroll extent of the slivers before this one.
    pub preceding_scroll_extent: f64,
    /// How far into this sliver earlier slivers have painted, so it can
    /// avoid drawing under them. Usually zero.
    pub overlap: f64,
    /// How much of the viewport is left to paint, from this sliver's
    /// leading visible edge.
    pub remaining_paint_extent: f64,
    /// The extent across the main axis: the viewport's width for a vertical
    /// viewport.
    pub cross_axis_extent: f64,
    /// The direction in which positions increase along the cross axis.
    pub cross_axis_direction: AxisDirection,
    /// The viewport's extent along the main axis. May be infinite for a
    /// shrink-wrapping viewport with unbounded constraints.
    pub viewport_main_axis_extent: f64,
    /// How much content past `cache_origin` the sliver should lay out (and
    /// keep ready) beyond what is visible. Starts at `cache_origin`.
    pub remaining_cache_extent: f64,
    /// Where the cache area starts relative to `scroll_offset`. Zero or
    /// negative.
    pub cache_origin: f64,
}

impl Default for SliverConstraints {
    /// A vertical, downward sliver at scroll offset zero with nothing to
    /// paint.
    fn default() -> Self {
        Self {
            axis_direction: AxisDirection::Down,
            growth_direction: GrowthDirection::Forward,
            user_scroll_direction: ScrollDirection::Idle,
            scroll_offset: 0.0,
            preceding_scroll_extent: 0.0,
            overlap: 0.0,
            remaining_paint_extent: 0.0,
            cross_axis_extent: 0.0,
            cross_axis_direction: AxisDirection::Right,
            viewport_main_axis_extent: 0.0,
            remaining_cache_extent: 0.0,
            cache_origin: 0.0,
        }
    }
}

/// `v` with NaN read as `fallback`.
fn not_nan(v: f64, fallback: f64) -> f64 {
    if v.is_nan() { fallback } else { v }
}

/// `v` clamped into `[lo, hi]`, without panicking when `lo > hi` (then
/// `lo` wins) and with NaN read as `lo`.
pub(crate) fn clamp_f64(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_nan() {
        return lo;
    }
    v.min(hi).max(lo)
}

impl SliverConstraints {
    /// The main axis.
    pub const fn axis(&self) -> Axis {
        self.axis_direction.axis()
    }

    /// The direction content is laid out in, physically: `axis_direction`
    /// flipped when `growth_direction` is reverse. Flutter's
    /// `applyGrowthDirectionToAxisDirection(axisDirection, growthDirection)`.
    pub const fn effective_axis_direction(&self) -> AxisDirection {
        self.axis_direction.apply_growth_direction(self.growth_direction)
    }

    /// The growth direction normalized for the reading direction of the
    /// axis, like Flutter's `normalizedGrowthDirection`: forward when content
    /// grows right or down.
    pub const fn normalized_growth_direction(&self) -> GrowthDirection {
        if self.axis_direction.is_reversed() {
            self.growth_direction.flip()
        } else {
            self.growth_direction
        }
    }

    /// Whether every field is in range: no NaN, non-negative extents and
    /// offsets, `cache_origin <= 0`, and a cross axis direction on the other
    /// axis. Infinite remaining extents are allowed.
    pub fn is_normalized(&self) -> bool {
        let fields = [
            self.scroll_offset,
            self.preceding_scroll_extent,
            self.overlap,
            self.remaining_paint_extent,
            self.cross_axis_extent,
            self.viewport_main_axis_extent,
            self.remaining_cache_extent,
            self.cache_origin,
        ];
        !fields.iter().any(|v| v.is_nan())
            && self.scroll_offset >= 0.0
            && self.scroll_offset.is_finite()
            && self.preceding_scroll_extent >= 0.0
            && self.overlap.is_finite()
            && self.remaining_paint_extent >= 0.0
            && self.cross_axis_extent >= 0.0
            && self.cross_axis_extent.is_finite()
            && self.viewport_main_axis_extent >= 0.0
            && self.remaining_cache_extent >= 0.0
            && self.cache_origin <= 0.0
            && self.cache_origin.is_finite()
            && self.axis_direction.axis() != self.cross_axis_direction.axis()
    }

    /// These constraints with every field forced into range: NaN and
    /// negative extents become zero, a positive cache origin becomes zero,
    /// infinite scroll offsets and cross extents become zero, and a cross
    /// axis direction on the main axis becomes right (vertical) or down
    /// (horizontal).
    pub fn normalize(self) -> Self {
        let non_negative = |v: f64| not_nan(v, 0.0).max(0.0);
        let finite_non_negative = |v: f64| {
            let v = non_negative(v);
            if v.is_finite() { v } else { 0.0 }
        };
        let cross_axis_direction = if self.cross_axis_direction.axis() == self.axis_direction.axis() {
            match self.axis_direction.axis() {
                Axis::Vertical => AxisDirection::Right,
                Axis::Horizontal => AxisDirection::Down,
            }
        } else {
            self.cross_axis_direction
        };
        let overlap = not_nan(self.overlap, 0.0);
        let cache_origin = not_nan(self.cache_origin, 0.0).min(0.0);
        Self {
            scroll_offset: finite_non_negative(self.scroll_offset),
            preceding_scroll_extent: non_negative(self.preceding_scroll_extent),
            overlap: if overlap.is_finite() { overlap } else { 0.0 },
            remaining_paint_extent: non_negative(self.remaining_paint_extent),
            cross_axis_extent: finite_non_negative(self.cross_axis_extent),
            cross_axis_direction,
            viewport_main_axis_extent: non_negative(self.viewport_main_axis_extent),
            remaining_cache_extent: non_negative(self.remaining_cache_extent),
            cache_origin: if cache_origin.is_finite() {
                cache_origin
            } else {
                0.0
            },
            ..self
        }
    }

    /// Box constraints for a box child of a sliver, like Flutter's
    /// `asBoxConstraints`: tight to `cross_axis_extent` (or this sliver's
    /// cross axis extent) across, between `min_extent` and `max_extent`
    /// along the main axis. The result is normalized.
    pub fn as_box_constraints(
        &self,
        min_extent: f64,
        max_extent: f64,
        cross_axis_extent: Option<f64>,
    ) -> BoxConstraints {
        let cross = cross_axis_extent.unwrap_or(self.cross_axis_extent);
        let cross = if cross.is_finite() { cross.max(0.0) } else { 0.0 };
        let min = not_nan(min_extent, 0.0).max(0.0);
        let min = if min.is_finite() { min } else { 0.0 };
        let max = not_nan(max_extent, f64::INFINITY).max(min);
        match self.axis() {
            Axis::Horizontal => BoxConstraints::new(min, max, cross, cross),
            Axis::Vertical => BoxConstraints::new(cross, cross, min, max),
        }
    }

    /// The part of `[from, to)` (in this sliver's scroll coordinates) that
    /// is visible, like Flutter's `RenderSliver.calculatePaintOffset`.
    pub fn calculate_paint_offset(&self, from: f64, to: f64) -> f64 {
        let a = self.scroll_offset;
        let b = self.scroll_offset + self.remaining_paint_extent;
        clamp_f64(
            clamp_f64(to, a, b) - clamp_f64(from, a, b),
            0.0,
            self.remaining_paint_extent,
        )
    }

    /// The part of `[from, to)` that falls in the cache area, like Flutter's
    /// `RenderSliver.calculateCacheOffset`.
    pub fn calculate_cache_offset(&self, from: f64, to: f64) -> f64 {
        let a = self.scroll_offset + self.cache_origin;
        let b = self.scroll_offset + self.remaining_cache_extent;
        clamp_f64(
            clamp_f64(to, a, b) - clamp_f64(from, a, b),
            0.0,
            self.remaining_cache_extent,
        )
    }

    /// Converts a physical position in a sliver's local coordinates (origin
    /// at the top-left of its painted region) to Flutter's
    /// `(main_axis_position, cross_axis_position)`, given the sliver's
    /// `paint_extent`. The main axis position is measured from the leading
    /// visible edge, in the direction content grows.
    pub fn sliver_position(&self, paint_extent: f64, position: Offset) -> (f64, f64) {
        match self.effective_axis_direction() {
            AxisDirection::Down => (position.dy, position.dx),
            AxisDirection::Up => (paint_extent - position.dy, position.dx),
            AxisDirection::Right => (position.dx, position.dy),
            AxisDirection::Left => (paint_extent - position.dx, position.dy),
        }
    }

    /// The inverse of [`sliver_position`](Self::sliver_position).
    pub fn physical_position(
        &self,
        paint_extent: f64,
        main_axis_position: f64,
        cross_axis_position: f64,
    ) -> Offset {
        match self.effective_axis_direction() {
            AxisDirection::Down => Offset::new(cross_axis_position, main_axis_position),
            AxisDirection::Up => Offset::new(cross_axis_position, paint_extent - main_axis_position),
            AxisDirection::Right => Offset::new(main_axis_position, cross_axis_position),
            AxisDirection::Left => Offset::new(paint_extent - main_axis_position, cross_axis_position),
        }
    }

    /// The physical position, relative to a sliver's origin, of a box child
    /// whose leading edge is `main_axis_delta` from the sliver's leading
    /// visible edge and `cross_axis_delta` from its cross axis start, for a
    /// sliver that paints `paint_extent`. Ports the offset computation of
    /// Flutter's `RenderSliverMultiBoxAdaptor.paint`, where reversed
    /// directions count from the far edge and add the child's extent.
    pub fn box_child_offset(
        &self,
        paint_extent: f64,
        main_axis_delta: f64,
        cross_axis_delta: f64,
        child_size: Size,
    ) -> Offset {
        match self.effective_axis_direction() {
            AxisDirection::Down => Offset::new(cross_axis_delta, main_axis_delta),
            AxisDirection::Right => Offset::new(main_axis_delta, cross_axis_delta),
            AxisDirection::Up => Offset::new(
                cross_axis_delta,
                paint_extent - main_axis_delta - child_size.height,
            ),
            AxisDirection::Left => Offset::new(
                paint_extent - main_axis_delta - child_size.width,
                cross_axis_delta,
            ),
        }
    }
}

/// What a sliver reports after layout, like Flutter's `SliverGeometry`.
///
/// Build one with [`from_extents`](Self::from_extents), which fills in
/// Flutter's constructor defaults, then override fields with struct update
/// syntax.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverGeometry {
    /// How far a user has to scroll to get from the start of this sliver to
    /// its end. May be infinite for an endless list.
    pub scroll_extent: f64,
    /// How much of the viewport this sliver paints, from its leading
    /// visible edge. At most the constraints' `remaining_paint_extent`.
    pub paint_extent: f64,
    /// Where painting starts relative to the layout position. Usually zero.
    pub paint_origin: f64,
    /// How far the next sliver starts from this one's leading visible edge.
    /// Defaults to `paint_extent`, never more than it.
    pub layout_extent: f64,
    /// The paint extent this sliver would have with unlimited room. May be
    /// infinite.
    pub max_paint_extent: f64,
    /// How much of the viewport this sliver can cover by staying pinned.
    pub max_scroll_obstruction_extent: f64,
    /// How far along the main axis, from the leading visible edge, this
    /// sliver responds to hits. Defaults to `paint_extent`.
    pub hit_test_extent: f64,
    /// Whether the sliver should be painted at all. Defaults to
    /// `paint_extent > 0`.
    pub visible: bool,
    /// Whether the sliver paints outside its paint extent, so its viewport
    /// must clip.
    pub has_visual_overflow: bool,
    /// When set, the sliver could not lay out with its scroll offset and
    /// asks the viewport to change the scroll offset by this much and lay
    /// everything out again. The other fields are ignored.
    pub scroll_offset_correction: Option<f64>,
    /// How much of the cache area this sliver used. Defaults to
    /// `layout_extent`.
    pub cache_extent: f64,
}

impl SliverGeometry {
    /// A sliver that takes no room and paints nothing.
    pub const ZERO: Self = Self {
        scroll_extent: 0.0,
        paint_extent: 0.0,
        paint_origin: 0.0,
        layout_extent: 0.0,
        max_paint_extent: 0.0,
        max_scroll_obstruction_extent: 0.0,
        hit_test_extent: 0.0,
        visible: false,
        has_visual_overflow: false,
        scroll_offset_correction: None,
        cache_extent: 0.0,
    };

    /// A geometry with Flutter's constructor defaults: `layout_extent`,
    /// `hit_test_extent` and `cache_extent` equal to `paint_extent`, and
    /// `visible` when `paint_extent > 0`.
    pub fn from_extents(scroll_extent: f64, paint_extent: f64, max_paint_extent: f64) -> Self {
        Self {
            scroll_extent,
            paint_extent,
            layout_extent: paint_extent,
            max_paint_extent,
            hit_test_extent: paint_extent,
            visible: paint_extent > 0.0,
            cache_extent: paint_extent,
            ..Self::ZERO
        }
    }

    /// A geometry that only asks the viewport to correct its scroll offset
    /// by `correction`.
    pub fn correction(correction: f64) -> Self {
        Self {
            scroll_offset_correction: Some(correction),
            ..Self::ZERO
        }
    }

    /// Whether this geometry obeys Flutter's `debugAssertIsValid` rules and
    /// fits `constraints`: no NaN, non-negative extents, finite extents
    /// except `scroll_extent` and `max_paint_extent`, `layout_extent` and
    /// `paint_extent` within bounds, and a finite, non-zero correction if
    /// one is set.
    pub fn is_valid_for(&self, constraints: &SliverConstraints) -> bool {
        if let Some(c) = self.scroll_offset_correction {
            return c.is_finite() && c != 0.0;
        }
        let tolerance = PRECISION_ERROR_TOLERANCE.max(constraints.remaining_paint_extent.abs() * 1e-12);
        let non_negative = |v: f64| !v.is_nan() && v >= 0.0;
        let finite_non_negative = |v: f64| non_negative(v) && v.is_finite();
        non_negative(self.scroll_extent)
            && finite_non_negative(self.paint_extent)
            && !self.paint_origin.is_nan()
            && self.paint_origin.is_finite()
            && finite_non_negative(self.layout_extent)
            && non_negative(self.max_paint_extent)
            && finite_non_negative(self.max_scroll_obstruction_extent)
            && finite_non_negative(self.hit_test_extent)
            && finite_non_negative(self.cache_extent)
            && self.layout_extent <= self.paint_extent + tolerance
            && self.paint_extent <= constraints.remaining_paint_extent + tolerance
            && self.max_paint_extent + tolerance >= self.paint_extent
    }

    /// This geometry forced to satisfy [`is_valid_for`](Self::is_valid_for):
    /// NaN becomes zero, negative extents zero, `paint_extent` at most the
    /// remaining paint extent, `layout_extent` at most `paint_extent`,
    /// `max_paint_extent` at least `paint_extent`. A zero or non-finite
    /// correction is dropped.
    pub fn sanitized(self, constraints: &SliverConstraints) -> Self {
        if let Some(c) = self.scroll_offset_correction
            && c.is_finite()
            && c != 0.0
        {
            return Self::correction(c);
        }
        let non_negative = |v: f64| not_nan(v, 0.0).max(0.0);
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        let paint_extent = finite(non_negative(self.paint_extent)).min(constraints.remaining_paint_extent);
        let layout_extent = finite(non_negative(self.layout_extent)).min(paint_extent);
        Self {
            scroll_extent: non_negative(self.scroll_extent),
            paint_extent,
            paint_origin: finite(not_nan(self.paint_origin, 0.0)),
            layout_extent,
            max_paint_extent: non_negative(self.max_paint_extent).max(paint_extent),
            max_scroll_obstruction_extent: finite(non_negative(self.max_scroll_obstruction_extent)),
            hit_test_extent: finite(non_negative(self.hit_test_extent)),
            visible: self.visible,
            has_visual_overflow: self.has_visual_overflow,
            scroll_offset_correction: None,
            cache_extent: finite(non_negative(self.cache_extent)),
        }
    }
}

impl Default for SliverGeometry {
    fn default() -> Self {
        Self::ZERO
    }
}

/// Parent data of a box child of a multi-box sliver such as
/// [`RenderSliverList`](crate::RenderSliverList), like Flutter's
/// `SliverMultiBoxAdaptorParentData`.
///
/// The widget layer sets `index` when it inserts the child (with
/// [`RenderTree::set_parent_data`](crate::RenderTree::set_parent_data));
/// children must be in increasing index order among their siblings. The
/// sliver writes `layout_offset` during layout. Replacing the data resets
/// the offset, so only set it when a child is inserted or its index changes.
///
/// # Keep-alive
///
/// A child with `keep_alive` set is Flutter's kept-alive child
/// (`AutomaticKeepAlive`): when it leaves the needed range the sliver does
/// not list it in [`ChildRequest::remove`](crate::ChildRequest::remove).
/// It stays attached, but is not laid out, painted, hit tested or visited
/// for semantics until its index is needed again, the molt counterpart of
/// Flutter's keep-alive bucket. Set it with
/// [`RenderTree::set_parent_data`](crate::RenderTree::set_parent_data)
/// (which resets the layout offset) or change it in place through
/// [`RenderTree::update_parent_data`](crate::RenderTree::update_parent_data).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliverMultiBoxParentData {
    /// The child's position in the logical list.
    pub index: usize,
    /// The scroll offset of the child's leading edge within the sliver,
    /// written by the sliver. `None` until the sliver has placed it.
    pub layout_offset: Option<f64>,
    /// Whether the child is kept alive outside the needed range. Defaults
    /// to false.
    pub keep_alive: bool,
}

impl SliverMultiBoxParentData {
    /// Parent data for the child at `index`, not placed yet, not kept
    /// alive.
    pub const fn new(index: usize) -> Self {
        Self {
            index,
            layout_offset: None,
            keep_alive: false,
        }
    }

    /// This data with `keep_alive` set.
    pub const fn with_keep_alive(mut self, keep_alive: bool) -> Self {
        self.keep_alive = keep_alive;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertical(scroll_offset: f64, remaining: f64) -> SliverConstraints {
        SliverConstraints {
            scroll_offset,
            remaining_paint_extent: remaining,
            cross_axis_extent: 100.0,
            viewport_main_axis_extent: remaining,
            remaining_cache_extent: remaining + 50.0,
            cache_origin: -(scroll_offset.min(25.0)),
            ..SliverConstraints::default()
        }
    }

    #[test]
    fn paint_and_cache_offsets_match_flutter() {
        let c = vertical(30.0, 100.0);
        // Visible window [30, 130).
        assert_eq!(c.calculate_paint_offset(0.0, 50.0), 20.0);
        assert_eq!(c.calculate_paint_offset(0.0, 500.0), 100.0);
        assert_eq!(c.calculate_paint_offset(140.0, 200.0), 0.0);
        assert_eq!(c.calculate_paint_offset(40.0, 60.0), 20.0);
        // Cache window starts at 30 - 25 = 5, b = 30 + 150 = 180.
        assert_eq!(c.calculate_cache_offset(0.0, 50.0), 45.0);
        assert_eq!(c.calculate_cache_offset(0.0, 1000.0), 150.0);
    }

    #[test]
    fn box_constraints_per_axis() {
        let c = vertical(0.0, 100.0);
        assert_eq!(
            c.as_box_constraints(0.0, f64::INFINITY, None),
            BoxConstraints::new(100.0, 100.0, 0.0, f64::INFINITY)
        );
        let h = SliverConstraints {
            axis_direction: AxisDirection::Left,
            cross_axis_direction: AxisDirection::Down,
            ..c
        };
        assert_eq!(
            h.as_box_constraints(10.0, 10.0, Some(40.0)),
            BoxConstraints::new(10.0, 10.0, 40.0, 40.0)
        );
        // Bad input still gives normalized constraints.
        assert!(
            c.as_box_constraints(f64::NAN, -5.0, Some(f64::INFINITY))
                .is_normalized()
        );
        assert!(c.as_box_constraints(20.0, 10.0, None).is_normalized());
    }

    #[test]
    fn normalize_fixes_everything() {
        let bad = SliverConstraints {
            axis_direction: AxisDirection::Down,
            cross_axis_direction: AxisDirection::Up,
            scroll_offset: f64::NAN,
            remaining_paint_extent: -3.0,
            cross_axis_extent: f64::INFINITY,
            cache_origin: 4.0,
            overlap: f64::NAN,
            ..SliverConstraints::default()
        };
        assert!(!bad.is_normalized());
        let fixed = bad.normalize();
        assert!(fixed.is_normalized());
        assert_eq!(fixed.cross_axis_direction, AxisDirection::Right);
        assert_eq!(fixed.scroll_offset, 0.0);
        assert_eq!(fixed.cache_origin, 0.0);
        assert!(SliverConstraints::default().is_normalized());
        let infinite = SliverConstraints {
            remaining_paint_extent: f64::INFINITY,
            remaining_cache_extent: f64::INFINITY,
            viewport_main_axis_extent: f64::INFINITY,
            ..SliverConstraints::default()
        };
        assert!(
            infinite.is_normalized(),
            "shrink-wrapping viewports pass infinite extents"
        );
    }

    #[test]
    fn position_conversions_round_trip() {
        for (axis_direction, cross_axis_direction) in [
            (AxisDirection::Down, AxisDirection::Right),
            (AxisDirection::Up, AxisDirection::Right),
            (AxisDirection::Right, AxisDirection::Down),
            (AxisDirection::Left, AxisDirection::Down),
        ] {
            let c = SliverConstraints {
                axis_direction,
                cross_axis_direction,
                ..vertical(0.0, 100.0)
            };
            let p = Offset::new(12.0, 34.0);
            let (main, cross) = c.sliver_position(80.0, p);
            assert_eq!(c.physical_position(80.0, main, cross), p);
        }
        let up = SliverConstraints {
            axis_direction: AxisDirection::Up,
            ..vertical(0.0, 100.0)
        };
        assert_eq!(up.sliver_position(80.0, Offset::new(5.0, 70.0)), (10.0, 5.0));
        // A 20-tall child 10 from the leading (bottom) edge of an 80 paint extent.
        assert_eq!(
            up.box_child_offset(80.0, 10.0, 0.0, Size::new(100.0, 20.0)),
            Offset::new(0.0, 50.0)
        );
        // Growth direction reverse flips it back.
        let reversed = SliverConstraints {
            growth_direction: GrowthDirection::Reverse,
            ..up
        };
        assert_eq!(reversed.effective_axis_direction(), AxisDirection::Down);
        assert_eq!(reversed.normalized_growth_direction(), GrowthDirection::Forward);
        assert_eq!(up.normalized_growth_direction(), GrowthDirection::Reverse);
    }

    #[test]
    fn geometry_defaults_and_validation() {
        let g = SliverGeometry::from_extents(300.0, 50.0, 300.0);
        assert_eq!(g.layout_extent, 50.0);
        assert_eq!(g.hit_test_extent, 50.0);
        assert_eq!(g.cache_extent, 50.0);
        assert!(g.visible);
        assert!(!SliverGeometry::from_extents(10.0, 0.0, 10.0).visible);
        let c = vertical(0.0, 100.0);
        assert!(g.is_valid_for(&c));
        assert!(SliverGeometry::ZERO.is_valid_for(&c));
        assert!(SliverGeometry::correction(-5.0).is_valid_for(&c));
        assert!(!SliverGeometry::correction(0.0).is_valid_for(&c));
        assert!(SliverGeometry::from_extents(f64::INFINITY, 100.0, f64::INFINITY).is_valid_for(&c));

        let bad = SliverGeometry {
            layout_extent: 80.0,
            ..SliverGeometry::from_extents(f64::NAN, 150.0, 10.0)
        };
        assert!(!bad.is_valid_for(&c));
        let fixed = bad.sanitized(&c);
        assert!(fixed.is_valid_for(&c));
        assert_eq!(fixed.paint_extent, 100.0);
        assert_eq!(fixed.layout_extent, 80.0);
        assert_eq!(fixed.max_paint_extent, 100.0);
        assert_eq!(fixed.scroll_extent, 0.0);
        assert_eq!(
            SliverGeometry::correction(f64::NAN)
                .sanitized(&c)
                .scroll_offset_correction,
            None
        );
    }

    #[test]
    fn clamp_never_panics() {
        assert_eq!(clamp_f64(5.0, 10.0, 0.0), 10.0);
        assert_eq!(clamp_f64(f64::NAN, 1.0, 2.0), 1.0);
        assert_eq!(clamp_f64(1.5, 1.0, 2.0), 1.5);
    }
}
