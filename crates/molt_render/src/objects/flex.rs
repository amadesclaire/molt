//! [`RenderFlex`] and its per-child [`FlexParentData`].

use molt_core::{
    Axis, BoxConstraints, Clip, CrossAxisAlignment, FlexFit, MainAxisAlignment, MainAxisSize, Offset, Rect,
    Size, TextDirection, VerticalDirection,
};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::child_layout::ChildLayouter;
use crate::paint::PaintCtx;
use crate::tree::RenderId;

/// What a [`RenderFlex`] needs to know about one child: its flex factor and
/// how it fills its share of the free space. Like Flutter's `FlexParentData`.
///
/// Store it with [`RenderTree::set_parent_data`](crate::RenderTree::set_parent_data).
/// A child without it is inflexible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexParentData {
    /// The child's share of the free main-axis space, relative to the other
    /// flexible children. Zero, negative, NaN or infinite means inflexible.
    /// Flutter uses an integer. Fractions are allowed here.
    pub flex: f64,
    /// Whether the child must fill its share ([`FlexFit::Tight`], as
    /// `Expanded` does) or may be smaller ([`FlexFit::Loose`], as
    /// `Flexible` does).
    pub fit: FlexFit,
}

impl FlexParentData {
    /// Creates parent data with the given flex factor and fit.
    pub const fn new(flex: f64, fit: FlexFit) -> Self {
        Self { flex, fit }
    }

    /// A child that must fill its share of the free space, like Flutter's
    /// `Expanded`.
    pub const fn tight(flex: f64) -> Self {
        Self::new(flex, FlexFit::Tight)
    }

    /// A child that may be smaller than its share of the free space, like
    /// Flutter's `Flexible`.
    pub const fn loose(flex: f64) -> Self {
        Self::new(flex, FlexFit::Loose)
    }
}

impl Default for FlexParentData {
    /// Inflexible, with [`FlexFit::Tight`]: Flutter treats an unset `fit` as
    /// tight.
    fn default() -> Self {
        Self::new(0.0, FlexFit::Tight)
    }
}

/// Lays its children out in a line along `direction`, like Flutter's
/// `RenderFlex` (the render object behind `Row`, `Column` and `Flex`).
///
/// Layout follows Flutter's algorithm:
///
/// 1. Inflexible children are laid out first, with an unbounded main axis.
///    Their cross axis is tight to the maximum with
///    [`CrossAxisAlignment::Stretch`] and loose otherwise.
/// 2. The main-axis space left over, after those children and the gaps of
///    `spacing` between all children, is divided by the total flex. Each
///    flexible child gets `flex` times that share as its maximum main extent
///    ([`FlexFit::Tight`] also makes it the minimum). The last flexible child
///    gets exactly what remains, so rounding cannot leave a gap.
/// 3. The flex takes the full main extent with [`MainAxisSize::Max`] (when it
///    is bounded) or the children's total with [`MainAxisSize::Min`], and the
///    largest child cross extent, both clamped to the constraints. With
///    baseline alignment the cross extent is at least the largest distance
///    above the baseline plus the largest distance below it.
/// 4. Leftover space is distributed by `main_axis_alignment`, and each child
///    is placed on the cross axis by `cross_axis_alignment`.
///
/// [`CrossAxisAlignment::Baseline`] only applies to a horizontal flex, as in
/// Flutter. The children that report the `text_baseline` baseline
/// (Alphabetic when `None`) are moved down so their baselines share one
/// line, set by the child whose baseline is furthest from its top. A child
/// without one, and every child of a vertical flex, is placed at cross
/// offset zero (the top or left edge, whatever the directions), as in
/// Flutter.
///
/// The flex's own baseline is the highest one of its children for a row
/// and the first child's that has one for a column, as in Flutter.
///
/// Intrinsic sizes follow Flutter's `_getIntrinsicSize`, and dry layout runs
/// the same sizing code as layout, with each child's dry size. There is no
/// dry baseline yet (Flutter's `getDryBaseline`), so intrinsic sizes and dry
/// layout treat baseline alignment as start alignment. Real layout of a
/// baseline-aligned row whose children report baselines can therefore be
/// taller than its dry layout.
///
/// `text_direction` decides where a horizontal main axis or a vertical
/// flex's cross axis starts, `vertical_direction` the same for a vertical
/// main axis or a horizontal flex's cross axis.
///
/// Differences from Flutter:
///
/// - Flexible children under an unbounded main axis are an error in
///   Flutter. Here their flex is treated as zero and they are laid out like
///   inflexible children.
/// - The last flexible child gets exactly the space the others left, so
///   rounding cannot leave a gap. Flutter gives it `space per flex * flex`.
/// - No debug overflow stripes are painted. The amount is available from
///   [`overflow`](Self::overflow).
///
/// Paint and hit testing are the defaults: children at their offsets, the
/// last child on top. When the children overflow and `clip_behavior` clips,
/// they are clipped to the flex's bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderFlex {
    /// The main axis.
    pub direction: Axis,
    /// How leftover main-axis space is distributed.
    pub main_axis_alignment: MainAxisAlignment,
    /// Whether the flex takes the full main extent or shrink-wraps its
    /// children.
    pub main_axis_size: MainAxisSize,
    /// How children are placed on the cross axis.
    pub cross_axis_alignment: CrossAxisAlignment,
    /// Where a horizontal axis starts: left for [`TextDirection::Ltr`],
    /// right for [`TextDirection::Rtl`].
    pub text_direction: TextDirection,
    /// Where a vertical axis starts: top for [`VerticalDirection::Down`],
    /// bottom for [`VerticalDirection::Up`].
    pub vertical_direction: VerticalDirection,
    /// Main-axis gap between adjacent children.
    pub spacing: f64,
    /// Whether children that overflow are clipped. Only applied when they do.
    pub clip_behavior: Clip,
    /// Which baseline [`CrossAxisAlignment::Baseline`] aligns. Flutter
    /// requires it with baseline alignment. Here `None` means
    /// [`TextBaseline::Alphabetic`].
    pub text_baseline: Option<TextBaseline>,
    overflow: f64,
}

impl RenderFlex {
    /// Creates a flex along `direction` with the defaults of Flutter's `Row`
    /// and `Column`: start alignment, maximum main size, centered cross
    /// axis, left to right, top to bottom, no spacing, no clipping, and no
    /// text baseline.
    pub const fn new(direction: Axis) -> Self {
        Self {
            direction,
            main_axis_alignment: MainAxisAlignment::Start,
            main_axis_size: MainAxisSize::Max,
            cross_axis_alignment: CrossAxisAlignment::Center,
            text_direction: TextDirection::Ltr,
            vertical_direction: VerticalDirection::Down,
            spacing: 0.0,
            clip_behavior: Clip::None,
            text_baseline: None,
            overflow: 0.0,
        }
    }

    /// How far the children extend past the main extent at the last layout,
    /// or zero if they fit. Flutter's `_overflow`.
    pub fn overflow(&self) -> f64 {
        self.overflow
    }

    /// Whether the main axis runs against its natural direction (right to
    /// left, or bottom to top).
    fn flip_main_axis(&self) -> bool {
        match self.direction {
            Axis::Horizontal => self.text_direction == TextDirection::Rtl,
            Axis::Vertical => self.vertical_direction == VerticalDirection::Up,
        }
    }

    /// Whether the cross axis runs against its natural direction.
    fn flip_cross_axis(&self) -> bool {
        match self.direction {
            Axis::Horizontal => self.vertical_direction == VerticalDirection::Up,
            Axis::Vertical => self.text_direction == TextDirection::Rtl,
        }
    }

    fn stretches(&self) -> bool {
        self.cross_axis_alignment == CrossAxisAlignment::Stretch
    }

    /// Flutter's `_constraintsForNonFlexChild`.
    fn non_flex_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        let max_cross = constraints.max_along(self.direction.flip());
        let min_cross = if self.stretches() { max_cross } else { 0.0 };
        axis_constraints(self.direction, 0.0, f64::INFINITY, min_cross, max_cross)
    }

    /// Flutter's `_constraintsForFlexChild`.
    fn flex_constraints(&self, fit: FlexFit, constraints: BoxConstraints, max_extent: f64) -> BoxConstraints {
        let min_extent = match fit {
            FlexFit::Tight => max_extent,
            FlexFit::Loose => 0.0,
        };
        let max_cross = constraints.max_along(self.direction.flip());
        let min_cross = if self.stretches() { max_cross } else { 0.0 };
        axis_constraints(self.direction, min_extent, max_extent, min_cross, max_cross)
    }

    /// The cross-axis offset of a child given the cross space it leaves
    /// free. Flutter's `CrossAxisAlignment._getChildCrossAxisOffset`.
    fn cross_offset(&self, free: f64, flipped: bool) -> f64 {
        let start = |flipped: bool| if flipped { free } else { 0.0 };
        match self.cross_axis_alignment {
            // A baseline-aligned child is placed by its baseline before this
            // is asked. One without a baseline, or in a vertical flex, goes
            // to offset zero, as in Flutter.
            CrossAxisAlignment::Stretch | CrossAxisAlignment::Baseline => 0.0,
            CrossAxisAlignment::Start => start(flipped),
            CrossAxisAlignment::Center => free / 2.0,
            CrossAxisAlignment::End => start(!flipped),
        }
    }
}

impl Default for RenderFlex {
    /// A horizontal flex, like Flutter's `Row`.
    fn default() -> Self {
        Self::new(Axis::Horizontal)
    }
}

/// The sizes a flex computes before placing its children, Flutter's
/// `_LayoutSizes`.
#[derive(Clone, Copy, Debug)]
struct LayoutSizes {
    /// The flex's size, within the constraints.
    size: Size,
    /// The children's total main extent plus the spacing between them.
    allocated_main: f64,
    /// With baseline alignment, the largest distance from a child's top to
    /// its baseline: where the shared baseline lies. `None` when no child
    /// is baseline-aligned.
    max_ascent: Option<f64>,
}

/// Running totals of [`RenderFlex::compute_sizes`]: Flutter's accumulated
/// `_AxisSize` and `_AscentDescent`.
#[derive(Clone, Copy, Debug)]
struct Accumulated {
    main: f64,
    cross: f64,
    /// Largest ascent and largest descent among baseline-aligned children.
    ascent_descent: Option<(f64, f64)>,
}

impl Accumulated {
    fn add(&mut self, axis: Axis, size: Size, baseline: Option<f64>) {
        self.main += size.along(axis);
        let cross = size.along(axis.flip());
        self.cross = self.cross.max(cross);
        if let Some(ascent) = baseline {
            let descent = cross - ascent;
            self.ascent_descent = Some(match self.ascent_descent {
                Some((a, d)) => (a.max(ascent), d.max(descent)),
                None => (ascent, descent),
            });
        }
    }
}

impl RenderFlex {
    /// The baseline children are aligned on, when they are: with
    /// [`CrossAxisAlignment::Baseline`] in a horizontal flex only.
    fn aligned_baseline(&self) -> Option<TextBaseline> {
        (self.cross_axis_alignment == CrossAxisAlignment::Baseline && self.direction == Axis::Horizontal)
            .then(|| self.text_baseline.unwrap_or(TextBaseline::Alphabetic))
    }

    /// The flex data of `child` if it is flexible, Flutter's `_getFlex`.
    fn flex_data(layouter: &impl ChildLayouter, child: RenderId) -> Option<FlexParentData> {
        layouter
            .child_data::<FlexParentData>(child)
            .copied()
            .filter(|data| data.flex > 0.0 && data.flex.is_finite())
    }

    /// Flutter's `_computeSizes`: sizes every child (inflexible ones first,
    /// then the flexible ones with their share of the free space) and
    /// returns the flex's size. Shared by layout, dry layout and the
    /// cross-axis intrinsic sizes, which differ only in how `layouter`
    /// sizes a child.
    fn compute_sizes(
        &self,
        layouter: &mut impl ChildLayouter,
        constraints: BoxConstraints,
        baseline: Option<TextBaseline>,
    ) -> LayoutSizes {
        let axis = self.direction;
        let children = layouter.child_ids();
        let max_main = constraints.max_along(axis);
        let can_flex = max_main.is_finite();
        let non_flex = self.non_flex_constraints(constraints);
        let flex_of = |layouter: &_, child| Self::flex_data(layouter, child).filter(|_| can_flex);

        // First pass: inflexible children, and the total flex.
        let mut acc = Accumulated {
            main: self.spacing * count(children.len().saturating_sub(1)),
            cross: 0.0,
            ascent_descent: None,
        };
        let mut total_flex = 0.0;
        let mut last_flex_child = None;
        for &child in &children {
            if let Some(data) = flex_of(layouter, child) {
                total_flex += data.flex;
                last_flex_child = Some(child);
            } else {
                let size = layouter.size_child(child, non_flex);
                let child_baseline = baseline.and_then(|b| layouter.child_baseline_after_sizing(child, b));
                acc.add(axis, size, child_baseline);
            }
        }

        // Second pass: divide the free space among the flexible children.
        if let Some(last) = last_flex_child {
            let free = (max_main - acc.main).max(0.0);
            let space_per_flex = free / total_flex;
            let mut allocated_flex = 0.0;
            for &child in &children {
                let Some(data) = flex_of(layouter, child) else {
                    continue;
                };
                let max_extent = if child == last {
                    (free - allocated_flex).max(0.0)
                } else {
                    space_per_flex * data.flex
                };
                allocated_flex += max_extent;
                let size =
                    layouter.size_child(child, self.flex_constraints(data.fit, constraints, max_extent));
                let child_baseline = baseline.and_then(|b| layouter.child_baseline_after_sizing(child, b));
                acc.add(axis, size, child_baseline);
            }
        }

        // Baseline-aligned children need room above and below the baseline.
        let cross = match acc.ascent_descent {
            Some((ascent, descent)) => acc.cross.max(ascent + descent),
            None => acc.cross,
        };
        let ideal_main = match self.main_axis_size {
            MainAxisSize::Max if can_flex => max_main,
            MainAxisSize::Max | MainAxisSize::Min => acc.main,
        };
        LayoutSizes {
            size: constraints.constrain(Size::from_axes(axis, ideal_main, cross)),
            allocated_main: acc.main,
            max_ascent: acc.ascent_descent.map(|(ascent, _)| ascent),
        }
    }

    /// Flutter's `_getIntrinsicSize` for the main axis: the smallest main
    /// extent at which every flexible child gets at least `child_extent` of
    /// it in proportion to its flex, plus the inflexible children and the
    /// spacing. `child_extent` answers for a child at cross extent `extent`.
    fn intrinsic_main<'a>(
        &self,
        ctx: &mut IntrinsicCtx<'a>,
        extent: f64,
        child_extent: impl Fn(&mut IntrinsicCtx<'a>, RenderId, f64) -> f64,
    ) -> f64 {
        let children: Vec<RenderId> = ctx.children().collect();
        let mut total_flex = 0.0;
        let mut inflexible = self.spacing * count(children.len().saturating_sub(1));
        let mut max_flex_fraction: f64 = 0.0;
        for child in children {
            let child_size = child_extent(ctx, child, extent);
            match Self::flex_data(ctx, child) {
                Some(data) => {
                    total_flex += data.flex;
                    max_flex_fraction = max_flex_fraction.max(child_size / data.flex);
                }
                None => inflexible += child_size,
            }
        }
        max_flex_fraction * total_flex + inflexible
    }

    /// Flutter's `_getIntrinsicSize` for the cross axis: the cross extent of
    /// a sizing pass with a main extent of at most `extent`, where each
    /// child takes its max intrinsic main extent (a flexible one, its
    /// share) and the cross extent `max` or min intrinsic at that.
    fn intrinsic_cross(&self, ctx: &mut IntrinsicCtx<'_>, extent: f64, max: bool) -> f64 {
        let axis = self.direction;
        let constraints = axis_constraints(axis, 0.0, extent, 0.0, f64::INFINITY);
        let mut layouter = IntrinsicCrossLayouter { ctx, axis, max };
        // There is no dry baseline: baseline alignment is start alignment here.
        self.compute_sizes(&mut layouter, constraints, None)
            .size
            .along(axis.flip())
    }
}

/// Sizes each child from its intrinsic sizes, for
/// [`RenderFlex::intrinsic_cross`]. Flutter's local `layoutChild` in
/// `_getIntrinsicSize`.
struct IntrinsicCrossLayouter<'c, 'a> {
    ctx: &'c mut IntrinsicCtx<'a>,
    axis: Axis,
    max: bool,
}

impl ChildLayouter for IntrinsicCrossLayouter<'_, '_> {
    fn child_ids(&self) -> Vec<RenderId> {
        self.ctx.children().collect()
    }

    fn child_data<T: std::any::Any>(&self, child: RenderId) -> Option<&T> {
        self.ctx.child_parent_data(child)
    }

    fn size_child(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        let ctx = &mut *self.ctx;
        let from_constraints = constraints.max_along(self.axis);
        // Only a flexible child gets a finite main extent.
        let main = if from_constraints.is_finite() {
            from_constraints
        } else {
            match self.axis {
                Axis::Horizontal => ctx.child_max_intrinsic_width(child, f64::INFINITY),
                Axis::Vertical => ctx.child_max_intrinsic_height(child, f64::INFINITY),
            }
        };
        let cross = match (self.axis, self.max) {
            (Axis::Horizontal, false) => ctx.child_min_intrinsic_height(child, main),
            (Axis::Horizontal, true) => ctx.child_max_intrinsic_height(child, main),
            (Axis::Vertical, false) => ctx.child_min_intrinsic_width(child, main),
            (Axis::Vertical, true) => ctx.child_max_intrinsic_width(child, main),
        };
        Size::from_axes(self.axis, main, cross)
    }

    fn child_baseline_after_sizing(&mut self, _child: RenderId, _baseline: TextBaseline) -> Option<f64> {
        None
    }
}

impl RenderObject for RenderFlex {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let axis = self.direction;
        let baseline = self.aligned_baseline();
        let sizes = self.compute_sizes(ctx, constraints, baseline);
        let size = sizes.size;
        let children = ctx.children();
        let main_extent = size.along(axis);
        let cross_extent = size.along(axis.flip());
        let free_main = main_extent - sizes.allocated_main;
        self.overflow = (-free_main).max(0.0);

        let flip_main = !children.is_empty() && self.flip_main_axis();
        let flip_cross = self.flip_cross_axis();
        let (leading, between) = distribute_space(
            self.main_axis_alignment,
            free_main.max(0.0),
            children.len(),
            flip_main,
            self.spacing,
        );

        // Place the children in visual order, from the one nearest the origin.
        let mut main_position = leading;
        let mut visual_order = children;
        if flip_main {
            visual_order.reverse();
        }
        for child in visual_order {
            let child_size = ctx.child_size(child);
            let aligned = match (sizes.max_ascent, baseline) {
                (Some(max_ascent), Some(b)) => ctx.child_baseline(child, b).map(|ascent| max_ascent - ascent),
                _ => None,
            };
            let cross = aligned.unwrap_or_else(|| {
                self.cross_offset(cross_extent - child_size.along(axis.flip()), flip_cross)
            });
            ctx.position_child(child, axis_offset(axis, main_position, cross));
            main_position += child_size.along(axis) + between;
        }
        size
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => self.intrinsic_main(ctx, height, IntrinsicCtx::child_min_intrinsic_width),
            Axis::Vertical => self.intrinsic_cross(ctx, height, false),
        }
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => self.intrinsic_main(ctx, height, IntrinsicCtx::child_max_intrinsic_width),
            Axis::Vertical => self.intrinsic_cross(ctx, height, true),
        }
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => self.intrinsic_cross(ctx, width, false),
            Axis::Vertical => self.intrinsic_main(ctx, width, IntrinsicCtx::child_min_intrinsic_height),
        }
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => self.intrinsic_cross(ctx, width, true),
            Axis::Vertical => self.intrinsic_main(ctx, width, IntrinsicCtx::child_max_intrinsic_height),
        }
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        // The dry layouter reports no child baselines (there is no dry
        // baseline yet), so baseline alignment sizes like start alignment.
        self.compute_sizes(ctx, constraints, self.aligned_baseline()).size
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        match self.direction {
            Axis::Horizontal => ctx.default_distance_to_highest_actual_baseline(baseline),
            Axis::Vertical => ctx.default_distance_to_first_actual_baseline(baseline),
        }
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if self.overflow <= 0.0 {
            ctx.paint_children(offset);
            return;
        }
        let size = ctx.size();
        // As in Flutter, an empty flex paints nothing once its children overflow.
        if size.is_empty() {
            return;
        }
        if self.clip_behavior.clips() {
            ctx.canvas().save();
            ctx.canvas().clip_rect(Rect::from_origin_size(offset, size));
            ctx.paint_children(offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_children(offset);
        }
    }

    /// Flutter's `RenderFlex.describeApproximatePaintClip`: the box while
    /// the children overflow and `clip_behavior` clips.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        (self.overflow > 0.0 && self.clip_behavior.clips())
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }
}

/// `n` as a float, for counts of children.
#[allow(clippy::cast_precision_loss, reason = "child counts are far below 2^52")]
pub(crate) fn count(n: usize) -> f64 {
    n as f64
}

/// The offset whose main-axis component is `main` and cross-axis component
/// is `cross`.
pub(crate) fn axis_offset(axis: Axis, main: f64, cross: f64) -> Offset {
    match axis {
        Axis::Horizontal => Offset::new(main, cross),
        Axis::Vertical => Offset::new(cross, main),
    }
}

fn axis_constraints(
    axis: Axis,
    min_main: f64,
    max_main: f64,
    min_cross: f64,
    max_cross: f64,
) -> BoxConstraints {
    match axis {
        Axis::Horizontal => BoxConstraints::new(min_main, max_main, min_cross, max_cross),
        Axis::Vertical => BoxConstraints::new(min_cross, max_cross, min_main, max_main),
    }
}

/// Returns `(leading space, space between children)` for `alignment`.
/// Flutter's `MainAxisAlignment._distributeSpace`.
fn distribute_space(
    alignment: MainAxisAlignment,
    free: f64,
    item_count: usize,
    flipped: bool,
    spacing: f64,
) -> (f64, f64) {
    let start = |flipped: bool| if flipped { (free, spacing) } else { (0.0, spacing) };
    let n = count(item_count);
    match alignment {
        MainAxisAlignment::Start => start(flipped),
        MainAxisAlignment::End => start(!flipped),
        MainAxisAlignment::SpaceBetween if item_count < 2 => start(flipped),
        MainAxisAlignment::SpaceAround if item_count == 0 => start(flipped),
        MainAxisAlignment::Center => (free / 2.0, spacing),
        MainAxisAlignment::SpaceBetween => (0.0, free / (n - 1.0) + spacing),
        MainAxisAlignment::SpaceAround => (free / n / 2.0, free / n + spacing),
        MainAxisAlignment::SpaceEvenly => (free / (n + 1.0), free / (n + 1.0) + spacing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RenderTree;
    use crate::test_support::{Counter, Fixed, Probe, Wrapper, counter, fill};
    use molt_core::Color;
    use molt_paint::DrawOp;

    fn loose(w: f64, h: f64) -> BoxConstraints {
        BoxConstraints::loose(Size::new(w, h))
    }

    fn row() -> RenderFlex {
        RenderFlex::new(Axis::Horizontal)
    }

    fn column() -> RenderFlex {
        RenderFlex::new(Axis::Vertical)
    }

    /// Inserts `flex` with one `Fixed` leaf per preferred `(width, height)`.
    fn build(t: &mut RenderTree, flex: RenderFlex, sizes: &[(f64, f64)]) -> (RenderId, Vec<RenderId>) {
        let f = t.insert(flex);
        let children = sizes
            .iter()
            .map(|&(w, h)| {
                let c = t.insert(Fixed::new(Size::new(w, h), counter()));
                t.append_child(f, c).unwrap();
                c
            })
            .collect();
        (f, children)
    }

    /// Lays out `flex` with `sizes` under `constraints` and returns the flex
    /// size and the child offsets.
    fn run(flex: RenderFlex, sizes: &[(f64, f64)], constraints: BoxConstraints) -> (Size, Vec<(f64, f64)>) {
        let mut t = RenderTree::new();
        let (f, children) = build(&mut t, flex, sizes);
        let size = t.layout(f, constraints).unwrap();
        (size, offsets(&t, &children))
    }

    fn offsets(t: &RenderTree, ids: &[RenderId]) -> Vec<(f64, f64)> {
        ids.iter()
            .map(|&c| {
                let o = t.offset(c).unwrap();
                (o.dx, o.dy)
            })
            .collect()
    }

    fn sizes(t: &RenderTree, ids: &[RenderId]) -> Vec<(f64, f64)> {
        ids.iter()
            .map(|&c| {
                let s = t.size(c).unwrap();
                (s.width, s.height)
            })
            .collect()
    }

    fn overflow(t: &RenderTree, f: RenderId) -> f64 {
        t.object::<RenderFlex>(f).unwrap().overflow()
    }

    #[test]
    fn defaults_match_row_and_column() {
        let f = RenderFlex::default();
        assert_eq!(f, row());
        assert_eq!(f.main_axis_alignment, MainAxisAlignment::Start);
        assert_eq!(f.main_axis_size, MainAxisSize::Max);
        assert_eq!(f.cross_axis_alignment, CrossAxisAlignment::Center);
        assert_eq!(f.text_direction, TextDirection::Ltr);
        assert_eq!(f.vertical_direction, VerticalDirection::Down);
        assert_eq!(f.spacing, 0.0);
        assert_eq!(f.clip_behavior, Clip::None);
        assert_eq!(f.overflow(), 0.0);
        assert_eq!(FlexParentData::default(), FlexParentData::tight(0.0));
        assert_eq!(
            FlexParentData::loose(2.0),
            FlexParentData::new(2.0, FlexFit::Loose)
        );
    }

    #[test]
    fn row_lays_children_left_to_right() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(30.0, 10.0), (50.0, 20.0)]);
        assert_eq!(t.layout(f, loose(200.0, 100.0)), Ok(Size::new(200.0, 20.0)));
        // Inflexible children get an unbounded main axis and a loose cross axis.
        assert_eq!(
            t.constraints(c[0]),
            Some(BoxConstraints::new(0.0, f64::INFINITY, 0.0, 100.0))
        );
        assert_eq!(sizes(&t, &c), [(30.0, 10.0), (50.0, 20.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 5.0), (30.0, 0.0)]);
        assert_eq!(overflow(&t, f), 0.0);
    }

    #[test]
    fn column_lays_children_top_to_bottom() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, column(), &[(30.0, 10.0), (50.0, 20.0)]);
        assert_eq!(t.layout(f, loose(100.0, 200.0)), Ok(Size::new(50.0, 200.0)));
        assert_eq!(
            t.constraints(c[0]),
            Some(BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY))
        );
        assert_eq!(offsets(&t, &c), [(10.0, 0.0), (0.0, 10.0)]);
    }

    #[test]
    fn main_axis_alignments() {
        // Widths 10 + 10 + 20 in 100 leave 60 free.
        let children = [(10.0, 10.0), (10.0, 10.0), (20.0, 10.0)];
        let cases = [
            (MainAxisAlignment::Start, [0.0, 10.0, 20.0]),
            (MainAxisAlignment::End, [60.0, 70.0, 80.0]),
            (MainAxisAlignment::Center, [30.0, 40.0, 50.0]),
            (MainAxisAlignment::SpaceBetween, [0.0, 40.0, 80.0]),
            (MainAxisAlignment::SpaceAround, [10.0, 40.0, 70.0]),
            (MainAxisAlignment::SpaceEvenly, [15.0, 40.0, 65.0]),
        ];
        for (alignment, xs) in cases {
            let mut flex = row();
            flex.main_axis_alignment = alignment;
            let (size, offsets) = run(flex, &children, loose(100.0, 50.0));
            assert_eq!(size, Size::new(100.0, 10.0), "{alignment:?}");
            assert_eq!(offsets, xs.map(|x| (x, 0.0)), "{alignment:?}");
        }
    }

    #[test]
    fn main_axis_alignments_with_spacing() {
        // Two gaps of 6: 40 + 12 in 100 leaves 48 free.
        let children = [(10.0, 10.0), (10.0, 10.0), (20.0, 10.0)];
        let cases = [
            (MainAxisAlignment::Start, [0.0, 16.0, 32.0]),
            (MainAxisAlignment::End, [48.0, 64.0, 80.0]),
            (MainAxisAlignment::Center, [24.0, 40.0, 56.0]),
            (MainAxisAlignment::SpaceBetween, [0.0, 40.0, 80.0]),
            (MainAxisAlignment::SpaceAround, [8.0, 40.0, 72.0]),
            (MainAxisAlignment::SpaceEvenly, [12.0, 40.0, 68.0]),
        ];
        for (alignment, xs) in cases {
            let mut flex = row();
            flex.main_axis_alignment = alignment;
            flex.spacing = 6.0;
            let (size, offsets) = run(flex, &children, loose(100.0, 50.0));
            assert_eq!(size, Size::new(100.0, 10.0), "{alignment:?}");
            assert_eq!(offsets, xs.map(|x| (x, 0.0)), "{alignment:?}");
        }
    }

    #[test]
    fn space_alignments_with_one_child() {
        let cases = [
            (MainAxisAlignment::SpaceBetween, 0.0),
            (MainAxisAlignment::SpaceAround, 45.0),
            (MainAxisAlignment::SpaceEvenly, 45.0),
        ];
        for (alignment, x) in cases {
            let mut flex = row();
            flex.main_axis_alignment = alignment;
            flex.spacing = 7.0;
            let (_, offsets) = run(flex, &[(10.0, 10.0)], loose(100.0, 50.0));
            assert_eq!(offsets, [(x, 0.0)], "{alignment:?}");
        }
    }

    #[test]
    fn cross_axis_alignments() {
        let children = [(10.0, 10.0), (10.0, 30.0)];
        let cases = [
            (CrossAxisAlignment::Start, [0.0, 0.0]),
            (CrossAxisAlignment::End, [20.0, 0.0]),
            (CrossAxisAlignment::Center, [10.0, 0.0]),
            // Children without a baseline go to the top.
            (CrossAxisAlignment::Baseline, [0.0, 0.0]),
        ];
        for (alignment, ys) in cases {
            let mut flex = row();
            flex.cross_axis_alignment = alignment;
            let (size, offsets) = run(flex, &children, loose(100.0, 40.0));
            assert_eq!(size, Size::new(100.0, 30.0), "{alignment:?}");
            assert_eq!(offsets, [(0.0, ys[0]), (10.0, ys[1])], "{alignment:?}");
        }
    }

    #[test]
    fn stretch_makes_children_fill_the_cross_axis() {
        let mut flex = row();
        flex.cross_axis_alignment = CrossAxisAlignment::Stretch;
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, flex, &[(10.0, 10.0), (20.0, 30.0)]);
        t.set_parent_data(c[1], FlexParentData::loose(1.0));
        assert_eq!(t.layout(f, loose(100.0, 40.0)), Ok(Size::new(100.0, 40.0)));
        assert_eq!(
            t.constraints(c[0]),
            Some(BoxConstraints::new(0.0, f64::INFINITY, 40.0, 40.0))
        );
        assert_eq!(
            t.constraints(c[1]),
            Some(BoxConstraints::new(0.0, 90.0, 40.0, 40.0))
        );
        assert_eq!(sizes(&t, &c), [(10.0, 40.0), (20.0, 40.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (10.0, 0.0)]);
    }

    #[test]
    fn upward_row_flips_the_cross_axis() {
        let children = [(10.0, 10.0), (10.0, 30.0)];
        for (alignment, y) in [
            (CrossAxisAlignment::Start, 20.0),
            (CrossAxisAlignment::End, 0.0),
            (CrossAxisAlignment::Center, 10.0),
        ] {
            let mut flex = row();
            flex.cross_axis_alignment = alignment;
            flex.vertical_direction = VerticalDirection::Up;
            let (_, offsets) = run(flex, &children, loose(100.0, 40.0));
            // The main axis of a row is not affected.
            assert_eq!(offsets, [(0.0, y), (10.0, 0.0)], "{alignment:?}");
        }
    }

    #[test]
    fn one_tight_flex_child_takes_the_free_space() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(50.0, 20.0), (10.0, 10.0)]);
        t.set_parent_data(c[1], FlexParentData::tight(1.0));
        assert_eq!(t.layout(f, loose(300.0, 50.0)), Ok(Size::new(300.0, 20.0)));
        assert_eq!(
            t.constraints(c[1]),
            Some(BoxConstraints::new(250.0, 250.0, 0.0, 50.0))
        );
        assert_eq!(sizes(&t, &c), [(50.0, 20.0), (250.0, 10.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (50.0, 5.0)]);
    }

    #[test]
    fn two_flex_children_split_by_factor() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(1.0, 10.0), (60.0, 10.0), (1.0, 10.0)]);
        t.set_parent_data(c[0], FlexParentData::tight(1.0));
        t.set_parent_data(c[2], FlexParentData::tight(2.0));
        t.layout(f, loose(300.0, 50.0)).unwrap();
        // 240 free, 80 per flex.
        assert_eq!(sizes(&t, &c), [(80.0, 10.0), (60.0, 10.0), (160.0, 10.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (80.0, 0.0), (140.0, 0.0)]);
    }

    #[test]
    fn three_flex_children_with_fractional_factors() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(1.0, 10.0), (1.0, 10.0), (1.0, 10.0)]);
        t.set_parent_data(c[0], FlexParentData::tight(1.0));
        t.set_parent_data(c[1], FlexParentData::tight(0.5));
        t.set_parent_data(c[2], FlexParentData::tight(2.5));
        t.layout(f, loose(400.0, 50.0)).unwrap();
        assert_eq!(sizes(&t, &c), [(100.0, 10.0), (50.0, 10.0), (250.0, 10.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (100.0, 0.0), (150.0, 0.0)]);
    }

    #[test]
    fn last_flex_child_absorbs_rounding() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(1.0, 1.0); 3]);
        for &child in &c {
            t.set_parent_data(child, FlexParentData::tight(1.0));
        }
        t.layout(f, loose(100.0, 10.0)).unwrap();
        let share = 100.0 / 3.0;
        assert_eq!(t.size(c[0]).unwrap().width, share);
        assert_eq!(t.size(c[1]).unwrap().width, share);
        assert_eq!(t.size(c[2]).unwrap().width, 100.0 - (share + share));
        assert_eq!(overflow(&t, f), 0.0);
    }

    #[test]
    fn flex_children_share_space_after_spacing() {
        let mut flex = row();
        flex.spacing = 10.0;
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, flex, &[(20.0, 10.0), (1.0, 10.0), (1.0, 10.0)]);
        t.set_parent_data(c[1], FlexParentData::tight(1.0));
        t.set_parent_data(c[2], FlexParentData::tight(1.0));
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(sizes(&t, &c), [(20.0, 10.0), (30.0, 10.0), (30.0, 10.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (30.0, 0.0), (70.0, 0.0)]);
    }

    #[test]
    fn loose_fit_caps_but_does_not_force() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(30.0, 10.0), (500.0, 10.0)]);
        t.set_parent_data(c[0], FlexParentData::loose(1.0));
        t.set_parent_data(c[1], FlexParentData::loose(1.0));
        assert_eq!(t.layout(f, loose(200.0, 10.0)), Ok(Size::new(200.0, 10.0)));
        assert_eq!(
            t.constraints(c[0]),
            Some(BoxConstraints::new(0.0, 100.0, 0.0, 10.0))
        );
        // The first child takes less than its share, the second is capped.
        assert_eq!(sizes(&t, &c), [(30.0, 10.0), (100.0, 10.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (30.0, 0.0)]);

        t.set_parent_data(c[0], FlexParentData::tight(1.0));
        t.layout(f, loose(200.0, 10.0)).unwrap();
        assert_eq!(sizes(&t, &c), [(100.0, 10.0), (100.0, 10.0)]);
    }

    #[test]
    fn unset_parent_data_and_bad_factors_are_inflexible() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(10.0, 10.0); 4]);
        t.set_parent_data(c[1], FlexParentData::tight(0.0));
        t.set_parent_data(c[2], FlexParentData::tight(-1.0));
        t.set_parent_data(c[3], FlexParentData::tight(f64::NAN));
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(sizes(&t, &c), [(10.0, 10.0); 4]);
    }

    #[test]
    fn main_axis_size_min_shrink_wraps() {
        let mut flex = row();
        flex.main_axis_size = MainAxisSize::Min;
        let (size, offsets) = run(flex, &[(30.0, 10.0), (50.0, 10.0)], loose(200.0, 50.0));
        assert_eq!(size, Size::new(80.0, 10.0));
        assert_eq!(offsets, [(0.0, 0.0), (30.0, 0.0)]);

        // A minimum main extent still applies, and alignment uses the space.
        flex.main_axis_alignment = MainAxisAlignment::Center;
        let (size, offsets) = run(
            flex,
            &[(30.0, 10.0), (20.0, 10.0)],
            BoxConstraints::new(100.0, 200.0, 0.0, 50.0),
        );
        assert_eq!(size, Size::new(100.0, 10.0));
        assert_eq!(offsets, [(25.0, 0.0), (55.0, 0.0)]);
    }

    #[test]
    fn main_axis_size_min_with_flex_children() {
        let mut flex = row();
        flex.main_axis_size = MainAxisSize::Min;
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, flex, &[(30.0, 10.0), (20.0, 10.0)]);
        // A loose flex child keeps its own size, so the flex shrinks around it.
        t.set_parent_data(c[1], FlexParentData::loose(1.0));
        assert_eq!(t.layout(f, loose(200.0, 50.0)), Ok(Size::new(50.0, 10.0)));
        // A tight one fills the free space, so the flex is as wide as allowed.
        t.set_parent_data(c[1], FlexParentData::tight(1.0));
        assert_eq!(t.layout(f, loose(200.0, 50.0)), Ok(Size::new(200.0, 10.0)));
        assert_eq!(sizes(&t, &c), [(30.0, 10.0), (170.0, 10.0)]);

        let mut max = row();
        max.main_axis_size = MainAxisSize::Max;
        let (size, _) = run(max, &[(30.0, 10.0)], loose(200.0, 50.0));
        assert_eq!(size, Size::new(200.0, 10.0));
    }

    #[test]
    fn rtl_row_starts_at_the_right() {
        let children = [(10.0, 10.0), (20.0, 10.0)];
        let cases = [
            (MainAxisAlignment::Start, 0.0, [(90.0, 0.0), (70.0, 0.0)]),
            (MainAxisAlignment::End, 0.0, [(20.0, 0.0), (0.0, 0.0)]),
            (MainAxisAlignment::Start, 5.0, [(90.0, 0.0), (65.0, 0.0)]),
            (MainAxisAlignment::SpaceBetween, 0.0, [(90.0, 0.0), (0.0, 0.0)]),
            (MainAxisAlignment::Center, 0.0, [(55.0, 0.0), (35.0, 0.0)]),
        ];
        for (alignment, spacing, expected) in cases {
            let mut flex = row();
            flex.text_direction = TextDirection::Rtl;
            flex.main_axis_alignment = alignment;
            flex.spacing = spacing;
            let (_, offsets) = run(flex, &children, loose(100.0, 10.0));
            assert_eq!(offsets, expected, "{alignment:?} spacing {spacing}");
        }
    }

    #[test]
    fn upward_column_starts_at_the_bottom() {
        let mut flex = column();
        flex.vertical_direction = VerticalDirection::Up;
        let (size, offsets) = run(flex, &[(10.0, 10.0), (10.0, 20.0)], loose(50.0, 100.0));
        assert_eq!(size, Size::new(10.0, 100.0));
        assert_eq!(offsets, [(0.0, 90.0), (0.0, 70.0)]);

        flex.main_axis_alignment = MainAxisAlignment::End;
        let (_, offsets) = run(flex, &[(10.0, 10.0), (10.0, 20.0)], loose(50.0, 100.0));
        assert_eq!(offsets, [(0.0, 20.0), (0.0, 0.0)]);
    }

    #[test]
    fn rtl_column_flips_the_cross_axis() {
        let children = [(10.0, 10.0), (30.0, 10.0)];
        for (alignment, x) in [
            (CrossAxisAlignment::Start, 20.0),
            (CrossAxisAlignment::End, 0.0),
            (CrossAxisAlignment::Center, 10.0),
        ] {
            let mut flex = column();
            flex.text_direction = TextDirection::Rtl;
            flex.cross_axis_alignment = alignment;
            let (_, offsets) = run(flex, &children, loose(50.0, 100.0));
            assert_eq!(offsets, [(x, 0.0), (0.0, 10.0)], "{alignment:?}");
        }
    }

    #[test]
    fn overflow_is_recorded() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(60.0, 10.0), (70.0, 10.0)]);
        assert_eq!(t.layout(f, loose(100.0, 10.0)), Ok(Size::new(100.0, 10.0)));
        assert_eq!(overflow(&t, f), 30.0);
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (60.0, 0.0)]);

        // No free space to distribute: centering starts at zero.
        assert!(t.update::<RenderFlex>(f, |o| o.main_axis_alignment = MainAxisAlignment::Center));
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (60.0, 0.0)]);

        // Right to left, the overflow spills off the right edge.
        assert!(t.update::<RenderFlex>(f, |o| o.text_direction = TextDirection::Rtl));
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(offsets(&t, &c), [(70.0, 0.0), (0.0, 0.0)]);

        // Spacing counts, and the amount resets once everything fits.
        assert!(t.update::<RenderFlex>(f, |o| o.spacing = 30.0));
        t.layout(f, loose(150.0, 10.0)).unwrap();
        assert_eq!(overflow(&t, f), 10.0);
        t.layout(f, loose(200.0, 10.0)).unwrap();
        assert_eq!(overflow(&t, f), 0.0);
    }

    #[test]
    fn flex_children_under_unbounded_main_axis_are_inflexible() {
        let mut t = RenderTree::new();
        let (f, c) = build(&mut t, row(), &[(30.0, 10.0), (20.0, 10.0), (15.0, 10.0)]);
        t.set_parent_data(c[1], FlexParentData::tight(1.0));
        t.set_parent_data(c[2], FlexParentData::loose(3.0));
        let unbounded = BoxConstraints::new(0.0, f64::INFINITY, 0.0, 50.0);
        // With an unbounded main axis even `Max` shrink-wraps.
        assert_eq!(t.layout(f, unbounded), Ok(Size::new(65.0, 10.0)));
        let non_flex = BoxConstraints::new(0.0, f64::INFINITY, 0.0, 50.0);
        assert_eq!(t.constraints(c[1]), Some(non_flex));
        assert_eq!(t.constraints(c[2]), Some(non_flex));
        assert_eq!(offsets(&t, &c), [(0.0, 0.0), (30.0, 0.0), (50.0, 0.0)]);
        assert_eq!(overflow(&t, f), 0.0);
    }

    #[test]
    fn zero_children() {
        let mut t = RenderTree::new();
        let (f, _) = build(&mut t, row(), &[]);
        assert_eq!(t.layout(f, loose(100.0, 50.0)), Ok(Size::new(100.0, 0.0)));
        assert!(t.update::<RenderFlex>(f, |o| o.main_axis_size = MainAxisSize::Min));
        assert_eq!(t.layout(f, loose(100.0, 50.0)), Ok(Size::ZERO));
        assert_eq!(
            t.layout(f, BoxConstraints::new(10.0, 100.0, 20.0, 50.0)),
            Ok(Size::new(10.0, 20.0))
        );
        assert_eq!(overflow(&t, f), 0.0);
        assert!(t.paint(f).unwrap().ops().is_empty());
    }

    #[test]
    fn nested_row_in_column_in_row() {
        let mut t = RenderTree::new();
        let outer = t.insert(row());
        let a = t.insert(Fixed::new(Size::new(50.0, 50.0), counter()));
        let col = t.insert(column());
        let b = t.insert(Fixed::new(Size::new(20.0, 30.0), counter()));
        let inner = t.insert(row());
        let d = t.insert(Fixed::new(Size::new(10.0, 10.0), counter()));
        let e = t.insert(Fixed::new(Size::new(10.0, 10.0), counter()));
        for (parent, child) in [
            (outer, a),
            (outer, col),
            (col, b),
            (col, inner),
            (inner, d),
            (inner, e),
        ] {
            t.append_child(parent, child).unwrap();
        }
        t.set_parent_data(col, FlexParentData::tight(1.0));
        t.set_parent_data(inner, FlexParentData::tight(1.0));
        t.set_parent_data(e, FlexParentData::tight(1.0));

        assert_eq!(t.layout(outer, loose(300.0, 200.0)), Ok(Size::new(300.0, 200.0)));
        assert_eq!(
            t.constraints(col),
            Some(BoxConstraints::new(250.0, 250.0, 0.0, 200.0))
        );
        assert_eq!(
            t.constraints(inner),
            Some(BoxConstraints::new(0.0, 250.0, 170.0, 170.0))
        );
        assert_eq!(
            t.constraints(e),
            Some(BoxConstraints::new(240.0, 240.0, 0.0, 170.0))
        );
        assert_eq!(
            sizes(&t, &[a, col, b, inner, d, e]),
            [
                (50.0, 50.0),
                (250.0, 200.0),
                (20.0, 30.0),
                (250.0, 170.0),
                (10.0, 10.0),
                (240.0, 10.0)
            ]
        );
        assert_eq!(
            offsets(&t, &[a, col, b, inner, d, e]),
            [
                (0.0, 75.0),
                (50.0, 0.0),
                (115.0, 0.0),
                (0.0, 30.0),
                (0.0, 80.0),
                (10.0, 80.0)
            ]
        );
    }

    #[test]
    fn changing_a_flex_factor_relays_out_only_what_changed() {
        let mut t = RenderTree::new();
        let host_calls = counter();
        let host = t.insert(Wrapper::tight(Size::new(200.0, 50.0), host_calls.clone()));
        let f = t.insert(row());
        t.append_child(host, f).unwrap();
        let calls: Vec<Counter> = (0..3).map(|_| counter()).collect();
        let c: Vec<RenderId> = [50.0, 10.0, 30.0]
            .iter()
            .zip(&calls)
            .map(|(&w, n)| {
                let id = t.insert(Fixed::new(Size::new(w, 10.0), n.clone()));
                t.append_child(f, id).unwrap();
                id
            })
            .collect();
        t.set_parent_data(c[1], FlexParentData::tight(1.0));
        t.layout(host, BoxConstraints::UNBOUNDED).unwrap();
        let counts = || calls.iter().map(|n| n.get()).collect::<Vec<_>>();
        assert_eq!(counts(), [1, 1, 1]);
        assert_eq!(sizes(&t, &c), [(50.0, 10.0), (120.0, 10.0), (30.0, 10.0)]);

        // The third child becomes flexible: the flex and both flexible
        // children re-run, the inflexible first child and the host do not.
        assert!(t.set_parent_data(c[2], FlexParentData::tight(1.0)));
        assert!(t.needs_layout(f));
        t.flush_layout().unwrap();
        assert_eq!(counts(), [1, 2, 2]);
        assert_eq!(host_calls.get(), 1);
        assert_eq!(sizes(&t, &c), [(50.0, 10.0), (75.0, 10.0), (75.0, 10.0)]);
        assert_eq!(offsets(&t, &c), [(0.0, 20.0), (50.0, 20.0), (125.0, 20.0)]);

        // Same data again: the flex re-runs, every child's constraints are
        // unchanged, so none of them does.
        t.set_parent_data(c[2], FlexParentData::tight(1.0));
        t.flush_layout().unwrap();
        assert_eq!(counts(), [1, 2, 2]);

        // Only the factor of the second child changes.
        t.set_parent_data(c[1], FlexParentData::tight(2.0));
        t.flush_layout().unwrap();
        assert_eq!(counts(), [1, 3, 3]);
        assert_eq!(sizes(&t, &c), [(50.0, 10.0), (100.0, 10.0), (50.0, 10.0)]);
        assert_eq!(host_calls.get(), 1);
    }

    fn probe_row(t: &mut RenderTree, flex: RenderFlex, widths: &[f64]) -> (RenderId, Vec<RenderId>) {
        let f = t.insert(flex);
        let colors = [Color::RED, Color::GREEN, Color::BLUE];
        let children = widths
            .iter()
            .zip(colors)
            .map(|(&w, color)| {
                let c = t.insert(Probe::new(Size::new(w, 10.0), color, counter()));
                t.append_child(f, c).unwrap();
                c
            })
            .collect();
        (f, children)
    }

    #[test]
    fn paints_children_in_order_at_their_offsets() {
        let mut t = RenderTree::new();
        let mut flex = row();
        flex.main_axis_alignment = MainAxisAlignment::SpaceBetween;
        let (f, _) = probe_row(&mut t, flex, &[30.0, 20.0]);
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(
            t.paint(f).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 30.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(80.0, 0.0, 20.0, 10.0), Color::GREEN),
            ]
        );
        // Right to left, the paint order is still the child order.
        assert!(t.update::<RenderFlex>(f, |o| o.text_direction = TextDirection::Rtl));
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(
            t.paint(f).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(70.0, 0.0, 30.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(0.0, 0.0, 20.0, 10.0), Color::GREEN),
            ]
        );
    }

    #[test]
    fn clips_only_when_overflowing_and_asked() {
        let mut t = RenderTree::new();
        let mut flex = row();
        flex.clip_behavior = Clip::HardEdge;
        let (f, _) = probe_row(&mut t, flex, &[30.0, 20.0]);
        t.layout(f, loose(100.0, 10.0)).unwrap();
        assert_eq!(t.paint(f).unwrap().ops().len(), 2, "fits: no clip");

        t.layout(f, loose(40.0, 10.0)).unwrap();
        assert_eq!(overflow(&t, f), 10.0);
        assert_eq!(
            t.paint(f).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 40.0, 10.0)),
                fill(Rect::from_ltwh(0.0, 0.0, 30.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(30.0, 0.0, 20.0, 10.0), Color::GREEN),
                DrawOp::Restore,
            ]
        );

        assert!(t.update_paint_only::<RenderFlex>(f, |o| o.clip_behavior = Clip::None));
        assert_eq!(t.paint(f).unwrap().ops().len(), 2, "overflow without clipping");
    }

    #[test]
    fn hit_tests_children_where_they_are() {
        let mut t = RenderTree::new();
        let mut flex = row();
        flex.main_axis_alignment = MainAxisAlignment::Center;
        let (f, c) = probe_row(&mut t, flex, &[30.0, 20.0]);
        t.layout(f, loose(100.0, 10.0)).unwrap();
        // Children at x 25..55 and 55..75.
        assert_eq!(t.hit_test(f, Offset::new(30.0, 5.0)).path(), [c[0], f]);
        assert_eq!(t.hit_test(f, Offset::new(55.0, 5.0)).path(), [c[1], f]);
        let entry = t.hit_test(f, Offset::new(60.0, 2.0));
        assert_eq!(entry.target(), Some(c[1]));
        // The flex itself is transparent.
        assert!(t.hit_test(f, Offset::new(10.0, 5.0)).is_empty());
        assert!(t.hit_test(f, Offset::new(100.0, 5.0)).is_empty());
    }

    #[test]
    fn overflowing_children_are_hit_only_inside_the_flex() {
        let mut t = RenderTree::new();
        let (f, c) = probe_row(&mut t, row(), &[30.0, 20.0]);
        t.layout(f, loose(40.0, 10.0)).unwrap();
        assert_eq!(t.hit_test(f, Offset::new(35.0, 5.0)).path(), [c[1], f]);
        assert!(t.hit_test(f, Offset::new(45.0, 5.0)).is_empty());
    }
}
