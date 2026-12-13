//! [`RenderWrap`], with [`WrapAlignment`] and [`WrapCrossAlignment`].

use molt_core::{Axis, BoxConstraints, Clip, Offset, Rect, Size, TextDirection, VerticalDirection};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::child_layout::ChildLayouter;
use crate::objects::flex::{axis_offset, count};
use crate::paint::PaintCtx;

/// How a [`RenderWrap`] places children within a run, or runs within the
/// wrap. Mirrors Flutter's `WrapAlignment`. Defaults to
/// [`Start`](Self::Start), as `Wrap` does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WrapAlignment {
    /// Pack toward the start.
    #[default]
    Start,
    /// Pack toward the end.
    End,
    /// Pack in the middle.
    Center,
    /// Spread the free space evenly between items, none before the first or
    /// after the last.
    SpaceBetween,
    /// Spread the free space evenly between items, with half of that gap
    /// before the first and after the last.
    SpaceAround,
    /// Spread the free space evenly between items and before the first and
    /// after the last.
    SpaceEvenly,
}

impl WrapAlignment {
    /// Returns `(leading space, space between items)` for `free` space
    /// shared by `item_count` items. Matches the switch statements in
    /// Flutter's `RenderWrap.performLayout`.
    fn distribute(self, free: f64, item_count: usize) -> (f64, f64) {
        let n = count(item_count);
        match self {
            Self::SpaceBetween if item_count > 1 => (0.0, free / (n - 1.0)),
            Self::Start | Self::SpaceBetween => (0.0, 0.0),
            Self::End => (free, 0.0),
            Self::Center => (free / 2.0, 0.0),
            Self::SpaceAround => (free / n / 2.0, free / n),
            Self::SpaceEvenly => (free / (n + 1.0), free / (n + 1.0)),
        }
    }
}

/// How a [`RenderWrap`] places children within their run on the cross axis.
/// Mirrors Flutter's `WrapCrossAlignment`. Defaults to
/// [`Start`](Self::Start), as `Wrap` does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WrapCrossAlignment {
    /// Place children at the start of the run's cross axis.
    #[default]
    Start,
    /// Place children at the end of the run's cross axis.
    End,
    /// Center children in the run's cross axis.
    Center,
}

/// Lays its children out in runs along `direction`, starting a new run when
/// the next child does not fit, like Flutter's `RenderWrap`.
///
/// Every child is laid out with a loose main axis capped at the wrap's
/// maximum and an unbounded cross axis. A child starts a new run when the
/// run's extent plus `spacing` plus the child's extent would exceed the
/// maximum main extent. The first child of a run always stays in it, even
/// if it is too big. Runs are stacked along the cross axis with
/// `run_spacing` between them.
///
/// The wrap sizes itself to the longest run and the runs' total cross
/// extent, clamped to the constraints. Leftover main-axis space within each
/// run is distributed by `alignment`, leftover cross-axis space between
/// runs by `run_alignment`, and each child is placed within its run by
/// `cross_axis_alignment`.
///
/// `text_direction` decides where a horizontal axis starts and
/// `vertical_direction` where a vertical one does, for both the main and
/// the cross axis.
///
/// Paint and hit testing are the defaults: children at their offsets, the
/// last child on top. When the children overflow the wrap and
/// `clip_behavior` clips, they are clipped to its bounds.
///
/// Intrinsic sizes follow Flutter: along the main axis the min is the
/// widest child's min and the max is the sum of the children's max (without
/// the spacing, as in Flutter); across it, the extent of a dry layout with
/// the given main extent. Dry layout runs the same run-breaking code as
/// layout. The baseline is the highest of the children's, as Flutter's
/// `RenderWrap` reports it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderWrap {
    /// The main axis, along which runs extend.
    pub direction: Axis,
    /// How children are placed within a run along the main axis.
    pub alignment: WrapAlignment,
    /// Main-axis gap between adjacent children of a run.
    pub spacing: f64,
    /// How runs are placed along the cross axis.
    pub run_alignment: WrapAlignment,
    /// Cross-axis gap between adjacent runs.
    pub run_spacing: f64,
    /// How children are placed within their run along the cross axis.
    pub cross_axis_alignment: WrapCrossAlignment,
    /// Where a horizontal axis starts: left for [`TextDirection::Ltr`],
    /// right for [`TextDirection::Rtl`].
    pub text_direction: TextDirection,
    /// Where a vertical axis starts: top for [`VerticalDirection::Down`],
    /// bottom for [`VerticalDirection::Up`].
    pub vertical_direction: VerticalDirection,
    /// Whether children that overflow are clipped. Only applied when they do.
    pub clip_behavior: Clip,
    has_visual_overflow: bool,
}

impl RenderWrap {
    /// Creates a wrap along `direction` with the defaults of Flutter's
    /// `Wrap`: everything at the start, no spacing, left to right, top to
    /// bottom, no clipping.
    pub const fn new(direction: Axis) -> Self {
        Self {
            direction,
            alignment: WrapAlignment::Start,
            spacing: 0.0,
            run_alignment: WrapAlignment::Start,
            run_spacing: 0.0,
            cross_axis_alignment: WrapCrossAlignment::Start,
            text_direction: TextDirection::Ltr,
            vertical_direction: VerticalDirection::Down,
            clip_behavior: Clip::None,
            has_visual_overflow: false,
        }
    }

    /// Whether the children extended past the wrap's bounds at the last
    /// layout.
    pub fn has_visual_overflow(&self) -> bool {
        self.has_visual_overflow
    }

    /// Whether the main and the cross axis run against their natural
    /// direction (right to left, or bottom to top).
    fn flips(&self) -> (bool, bool) {
        let rtl = self.text_direction == TextDirection::Rtl;
        let up = self.vertical_direction == VerticalDirection::Up;
        match self.direction {
            Axis::Horizontal => (rtl, up),
            Axis::Vertical => (up, rtl),
        }
    }

    /// The constraints every child gets, and the main extent a run may not
    /// exceed.
    fn child_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        match self.direction {
            Axis::Horizontal => BoxConstraints::new(0.0, constraints.max_width, 0.0, f64::INFINITY),
            Axis::Vertical => BoxConstraints::new(0.0, f64::INFINITY, 0.0, constraints.max_height),
        }
    }

    /// Sizes every child and breaks them into runs. Shared by layout and
    /// dry layout, like Flutter's `_computeDryLayout` and `performLayout`.
    fn measure(&self, layouter: &mut impl ChildLayouter, constraints: BoxConstraints) -> Measured {
        let axis = self.direction;
        let main_limit = constraints.max_along(axis);
        let child_constraints = self.child_constraints(constraints);
        let mut measured = Measured {
            runs: Vec::new(),
            child_sizes: Vec::new(),
            main_extent: 0.0,
            cross_extent: 0.0,
        };
        let mut run = Run::EMPTY;
        for child in layouter.child_ids() {
            let size = layouter.size_child(child, child_constraints);
            let child_main = size.along(axis);
            if run.child_count > 0 && run.main + self.spacing + child_main > main_limit {
                measured.close_run(run, self.run_spacing);
                run = Run::EMPTY;
            }
            run.main += child_main;
            if run.child_count > 0 {
                run.main += self.spacing;
            }
            run.cross = run.cross.max(size.along(axis.flip()));
            run.child_count += 1;
            measured.child_sizes.push(size);
        }
        measured.close_run(run, self.run_spacing);
        measured
    }

    /// The wrap's size for `constraints`, from [`measure`](Self::measure).
    fn size_for(&self, measured: &Measured, constraints: BoxConstraints) -> Size {
        if measured.child_sizes.is_empty() {
            return constraints.smallest();
        }
        constraints.constrain(Size::from_axes(
            self.direction,
            measured.main_extent,
            measured.cross_extent,
        ))
    }

    /// The dry size for `constraints`. Flutter's intrinsics ask
    /// `getDryLayout`, which goes through the node's cache; asking the same
    /// computation directly gives the same answer.
    fn dry_size(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let measured = self.measure(ctx, constraints);
        self.size_for(&measured, constraints)
    }

    fn child_cross_offset(&self, flip_cross: bool, run_cross: f64, child_cross: f64) -> f64 {
        let free = run_cross - child_cross;
        match (self.cross_axis_alignment, flip_cross) {
            (WrapCrossAlignment::Start, false) | (WrapCrossAlignment::End, true) => 0.0,
            (WrapCrossAlignment::Start, true) | (WrapCrossAlignment::End, false) => free,
            (WrapCrossAlignment::Center, _) => free / 2.0,
        }
    }
}

impl Default for RenderWrap {
    /// A horizontal wrap, like Flutter's `Wrap`.
    fn default() -> Self {
        Self::new(Axis::Horizontal)
    }
}

/// One run of children: its extents and how many children it holds.
#[derive(Clone, Copy, Debug)]
struct Run {
    main: f64,
    cross: f64,
    child_count: usize,
}

impl Run {
    const EMPTY: Self = Self {
        main: 0.0,
        cross: 0.0,
        child_count: 0,
    };
}

/// Every child's size and the runs they form, from [`RenderWrap::measure`].
#[derive(Clone, Debug)]
struct Measured {
    runs: Vec<Run>,
    child_sizes: Vec<Size>,
    /// The longest run.
    main_extent: f64,
    /// The runs' total cross extent, with the spacing between them.
    cross_extent: f64,
}

impl Measured {
    fn close_run(&mut self, run: Run, run_spacing: f64) {
        self.main_extent = self.main_extent.max(run.main);
        self.cross_extent += run.cross;
        if !self.runs.is_empty() {
            self.cross_extent += run_spacing;
        }
        self.runs.push(run);
    }
}

impl RenderObject for RenderWrap {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.has_visual_overflow = false;
        let children = ctx.children();
        if children.is_empty() {
            return constraints.smallest();
        }
        let axis = self.direction;
        let (flip_main, flip_cross) = self.flips();
        let Measured {
            runs,
            child_sizes,
            main_extent,
            cross_extent,
        } = self.measure(ctx, constraints);

        let size = constraints.constrain(Size::from_axes(axis, main_extent, cross_extent));
        let container_main = size.along(axis);
        let container_cross = size.along(axis.flip());
        self.has_visual_overflow = container_main < main_extent || container_cross < cross_extent;

        let cross_free = (container_cross - cross_extent).max(0.0);
        let (run_leading, run_between) = self.run_alignment.distribute(cross_free, runs.len());
        let run_between = run_between + self.run_spacing;
        let mut cross_offset = if flip_cross {
            container_cross - run_leading
        } else {
            run_leading
        };

        let mut next = children.iter().zip(&child_sizes);
        for run in &runs {
            let main_free = (container_main - run.main).max(0.0);
            let (leading, between) = self.alignment.distribute(main_free, run.child_count);
            let between = between + self.spacing;
            let mut main_position = if flip_main {
                container_main - leading
            } else {
                leading
            };
            if flip_cross {
                cross_offset -= run.cross;
            }
            for (&child, &child_size) in next.by_ref().take(run.child_count) {
                let child_main = child_size.along(axis);
                let child_cross =
                    self.child_cross_offset(flip_cross, run.cross, child_size.along(axis.flip()));
                if flip_main {
                    main_position -= child_main;
                }
                ctx.position_child(
                    child,
                    axis_offset(axis, main_position, cross_offset + child_cross),
                );
                if flip_main {
                    main_position -= between;
                } else {
                    main_position += child_main + between;
                }
            }
            if flip_cross {
                cross_offset -= run_between;
            } else {
                cross_offset += run.cross + run_between;
            }
        }
        size
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => ctx
                .children()
                .map(|c| ctx.child_min_intrinsic_width(c, f64::INFINITY))
                .fold(0.0, f64::max),
            Axis::Vertical => {
                self.dry_size(ctx, BoxConstraints::new(0.0, f64::INFINITY, 0.0, height))
                    .width
            }
        }
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => ctx
                .children()
                .map(|c| ctx.child_max_intrinsic_width(c, f64::INFINITY))
                .sum(),
            Axis::Vertical => {
                self.dry_size(ctx, BoxConstraints::new(0.0, f64::INFINITY, 0.0, height))
                    .width
            }
        }
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => {
                self.dry_size(ctx, BoxConstraints::new(0.0, width, 0.0, f64::INFINITY))
                    .height
            }
            Axis::Vertical => ctx
                .children()
                .map(|c| ctx.child_min_intrinsic_height(c, f64::INFINITY))
                .fold(0.0, f64::max),
        }
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        match self.direction {
            Axis::Horizontal => {
                self.dry_size(ctx, BoxConstraints::new(0.0, width, 0.0, f64::INFINITY))
                    .height
            }
            Axis::Vertical => ctx
                .children()
                .map(|c| ctx.child_max_intrinsic_height(c, f64::INFINITY))
                .sum(),
        }
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        self.dry_size(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        ctx.default_distance_to_highest_actual_baseline(baseline)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if self.has_visual_overflow && self.clip_behavior.clips() {
            let rect = Rect::from_origin_size(offset, ctx.size());
            ctx.canvas().save();
            ctx.canvas().clip_rect(rect);
            ctx.paint_children(offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_children(offset);
        }
    }

    /// Flutter's `RenderWrap.describeApproximatePaintClip`.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        (self.has_visual_overflow && self.clip_behavior.clips())
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Fixed, Probe, counter, fill};
    use crate::{RenderId, RenderTree};
    use molt_core::Color;
    use molt_paint::DrawOp;

    fn loose(w: f64, h: f64) -> BoxConstraints {
        BoxConstraints::loose(Size::new(w, h))
    }

    fn build(t: &mut RenderTree, wrap: RenderWrap, sizes: &[(f64, f64)]) -> (RenderId, Vec<RenderId>) {
        let w = t.insert(wrap);
        let children = sizes
            .iter()
            .map(|&(cw, ch)| {
                let c = t.insert(Fixed::new(Size::new(cw, ch), counter()));
                t.append_child(w, c).unwrap();
                c
            })
            .collect();
        (w, children)
    }

    /// Lays out `wrap` with `sizes` under `constraints` and returns the wrap
    /// size and the child offsets.
    fn run(wrap: RenderWrap, sizes: &[(f64, f64)], constraints: BoxConstraints) -> (Size, Vec<(f64, f64)>) {
        let mut t = RenderTree::new();
        let (w, children) = build(&mut t, wrap, sizes);
        let size = t.layout(w, constraints).unwrap();
        let offsets = children
            .iter()
            .map(|&c| {
                let o = t.offset(c).unwrap();
                (o.dx, o.dy)
            })
            .collect();
        (size, offsets)
    }

    fn horizontal() -> RenderWrap {
        RenderWrap::new(Axis::Horizontal)
    }

    #[test]
    fn defaults_match_flutter_wrap() {
        let w = RenderWrap::default();
        assert_eq!(w, horizontal());
        assert_eq!(w.alignment, WrapAlignment::Start);
        assert_eq!(w.run_alignment, WrapAlignment::Start);
        assert_eq!(w.cross_axis_alignment, WrapCrossAlignment::Start);
        assert_eq!((w.spacing, w.run_spacing), (0.0, 0.0));
        assert_eq!(w.text_direction, TextDirection::Ltr);
        assert_eq!(w.vertical_direction, VerticalDirection::Down);
        assert_eq!(w.clip_behavior, Clip::None);
        assert_eq!(WrapAlignment::default(), WrapAlignment::Start);
        assert_eq!(WrapCrossAlignment::default(), WrapCrossAlignment::Start);
    }

    #[test]
    fn single_run_shrink_wraps() {
        let mut t = RenderTree::new();
        let (w, c) = build(&mut t, horizontal(), &[(20.0, 10.0), (30.0, 20.0)]);
        assert_eq!(t.layout(w, loose(100.0, 100.0)), Ok(Size::new(50.0, 20.0)));
        assert_eq!(
            t.constraints(c[0]),
            Some(BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY))
        );
        assert_eq!(t.offset(c[0]), Some(Offset::ZERO));
        assert_eq!(t.offset(c[1]), Some(Offset::new(20.0, 0.0)));
        assert!(!t.object::<RenderWrap>(w).unwrap().has_visual_overflow());
    }

    #[test]
    fn breaks_into_runs() {
        let children = [(40.0, 10.0), (40.0, 20.0), (40.0, 10.0)];
        let (size, offsets) = run(horizontal(), &children, loose(100.0, 100.0));
        assert_eq!(size, Size::new(80.0, 30.0));
        assert_eq!(offsets, [(0.0, 0.0), (40.0, 0.0), (0.0, 20.0)]);

        let mut wrap = horizontal();
        wrap.spacing = 10.0;
        wrap.run_spacing = 5.0;
        let (size, offsets) = run(wrap, &children, loose(100.0, 100.0));
        assert_eq!(size, Size::new(90.0, 35.0));
        assert_eq!(offsets, [(0.0, 0.0), (50.0, 0.0), (0.0, 25.0)]);

        // Exactly filling the run does not break it.
        let (size, offsets) = run(wrap, &[(45.0, 10.0), (45.0, 10.0)], loose(100.0, 100.0));
        assert_eq!(size, Size::new(100.0, 10.0));
        assert_eq!(offsets, [(0.0, 0.0), (55.0, 0.0)]);
    }

    #[test]
    fn a_child_too_big_for_a_run_gets_its_own() {
        let mut t = RenderTree::new();
        let (w, c) = build(&mut t, horizontal(), &[(10.0, 10.0), (150.0, 10.0), (10.0, 10.0)]);
        assert_eq!(t.layout(w, loose(100.0, 100.0)), Ok(Size::new(100.0, 30.0)));
        // The big child is capped by its constraints.
        assert_eq!(t.size(c[1]), Some(Size::new(100.0, 10.0)));
        assert_eq!(t.offset(c[1]), Some(Offset::new(0.0, 10.0)));
        assert_eq!(t.offset(c[2]), Some(Offset::new(0.0, 20.0)));
    }

    #[test]
    fn alignments_within_a_run() {
        // Widths 10 + 30 in a tight 100 leave 60 free.
        let children = [(10.0, 10.0), (30.0, 10.0)];
        let width_100 = BoxConstraints::new(100.0, 100.0, 0.0, 100.0);
        let cases = [
            (WrapAlignment::Start, [0.0, 10.0]),
            (WrapAlignment::End, [60.0, 70.0]),
            (WrapAlignment::Center, [30.0, 40.0]),
            (WrapAlignment::SpaceBetween, [0.0, 70.0]),
            (WrapAlignment::SpaceAround, [15.0, 55.0]),
            (WrapAlignment::SpaceEvenly, [20.0, 50.0]),
        ];
        for (alignment, xs) in cases {
            let mut wrap = horizontal();
            wrap.alignment = alignment;
            let (size, offsets) = run(wrap, &children, width_100);
            assert_eq!(size, Size::new(100.0, 10.0), "{alignment:?}");
            assert_eq!(offsets, xs.map(|x| (x, 0.0)), "{alignment:?}");
        }
    }

    #[test]
    fn alignments_with_spacing() {
        // 10 + 6 + 30 in 100 leaves 54 free.
        let children = [(10.0, 10.0), (30.0, 10.0)];
        let width_100 = BoxConstraints::new(100.0, 100.0, 0.0, 100.0);
        let cases = [
            (WrapAlignment::Start, [0.0, 16.0]),
            (WrapAlignment::End, [54.0, 70.0]),
            (WrapAlignment::Center, [27.0, 43.0]),
            (WrapAlignment::SpaceBetween, [0.0, 70.0]),
            (WrapAlignment::SpaceAround, [13.5, 56.5]),
            (WrapAlignment::SpaceEvenly, [18.0, 52.0]),
        ];
        for (alignment, xs) in cases {
            let mut wrap = horizontal();
            wrap.alignment = alignment;
            wrap.spacing = 6.0;
            let (_, offsets) = run(wrap, &children, width_100);
            assert_eq!(offsets, xs.map(|x| (x, 0.0)), "{alignment:?}");
        }
    }

    #[test]
    fn each_run_is_aligned_separately() {
        let mut wrap = horizontal();
        wrap.alignment = WrapAlignment::End;
        let (size, offsets) = run(
            wrap,
            &[(40.0, 10.0), (40.0, 10.0), (30.0, 10.0)],
            loose(100.0, 100.0),
        );
        // The wrap is as wide as its longest run, 80, so only the second
        // run has free space.
        assert_eq!(size, Size::new(80.0, 20.0));
        assert_eq!(offsets, [(0.0, 0.0), (40.0, 0.0), (50.0, 10.0)]);
    }

    #[test]
    fn run_alignments() {
        // Two runs, 10 and 30 tall, in a tight height of 100: 60 free.
        let children = [(60.0, 10.0), (60.0, 30.0)];
        let height_100 = BoxConstraints::new(0.0, 100.0, 100.0, 100.0);
        let cases = [
            (WrapAlignment::Start, [0.0, 10.0]),
            (WrapAlignment::End, [60.0, 70.0]),
            (WrapAlignment::Center, [30.0, 40.0]),
            (WrapAlignment::SpaceBetween, [0.0, 70.0]),
            (WrapAlignment::SpaceAround, [15.0, 55.0]),
            (WrapAlignment::SpaceEvenly, [20.0, 50.0]),
        ];
        for (alignment, ys) in cases {
            let mut wrap = horizontal();
            wrap.run_alignment = alignment;
            let (size, offsets) = run(wrap, &children, height_100);
            assert_eq!(size, Size::new(60.0, 100.0), "{alignment:?}");
            assert_eq!(offsets, ys.map(|y| (0.0, y)), "{alignment:?}");
        }

        // Run spacing is added to the between space: 55 free.
        let mut wrap = horizontal();
        wrap.run_spacing = 5.0;
        wrap.run_alignment = WrapAlignment::SpaceBetween;
        let (_, offsets) = run(wrap, &children, height_100);
        assert_eq!(offsets, [(0.0, 0.0), (0.0, 70.0)]);
        wrap.run_alignment = WrapAlignment::Start;
        let (_, offsets) = run(wrap, &children, height_100);
        assert_eq!(offsets, [(0.0, 0.0), (0.0, 15.0)]);
    }

    #[test]
    fn cross_alignments_within_a_run() {
        let children = [(10.0, 10.0), (10.0, 30.0)];
        for (alignment, y) in [
            (WrapCrossAlignment::Start, 0.0),
            (WrapCrossAlignment::End, 20.0),
            (WrapCrossAlignment::Center, 10.0),
        ] {
            let mut wrap = horizontal();
            wrap.cross_axis_alignment = alignment;
            let (size, offsets) = run(wrap, &children, loose(100.0, 100.0));
            assert_eq!(size, Size::new(20.0, 30.0));
            assert_eq!(offsets, [(0.0, y), (10.0, 0.0)], "{alignment:?}");

            wrap.vertical_direction = VerticalDirection::Up;
            let (_, offsets) = run(wrap, &children, loose(100.0, 100.0));
            assert_eq!(offsets, [(0.0, 20.0 - y), (10.0, 0.0)], "{alignment:?} up");
        }
    }

    #[test]
    fn rtl_runs_start_at_the_right() {
        let children = [(40.0, 10.0), (40.0, 10.0), (40.0, 10.0)];
        let mut wrap = horizontal();
        wrap.text_direction = TextDirection::Rtl;
        let (size, offsets) = run(wrap, &children, loose(100.0, 100.0));
        assert_eq!(size, Size::new(80.0, 20.0));
        assert_eq!(offsets, [(40.0, 0.0), (0.0, 0.0), (40.0, 10.0)]);

        wrap.spacing = 10.0;
        wrap.alignment = WrapAlignment::End;
        let (size, offsets) = run(wrap, &children, BoxConstraints::new(100.0, 100.0, 0.0, 100.0));
        assert_eq!(size, Size::new(100.0, 20.0));
        // End is the left edge when right to left: 10 free per run.
        assert_eq!(offsets, [(50.0, 0.0), (0.0, 0.0), (0.0, 10.0)]);
    }

    #[test]
    fn upward_runs_start_at_the_bottom() {
        let children = [(40.0, 10.0), (40.0, 10.0), (40.0, 10.0)];
        let mut wrap = horizontal();
        wrap.vertical_direction = VerticalDirection::Up;
        let (size, offsets) = run(wrap, &children, loose(100.0, 100.0));
        assert_eq!(size, Size::new(80.0, 20.0));
        assert_eq!(offsets, [(0.0, 10.0), (40.0, 10.0), (0.0, 0.0)]);

        wrap.run_spacing = 5.0;
        let (size, offsets) = run(wrap, &children, BoxConstraints::new(0.0, 100.0, 50.0, 50.0));
        assert_eq!(size, Size::new(80.0, 50.0));
        assert_eq!(offsets, [(0.0, 40.0), (40.0, 40.0), (0.0, 25.0)]);
    }

    #[test]
    fn vertical_wrap() {
        let children = [(10.0, 20.0), (10.0, 20.0), (15.0, 20.0)];
        let mut wrap = RenderWrap::new(Axis::Vertical);
        let mut t = RenderTree::new();
        let (w, c) = build(&mut t, wrap, &children);
        assert_eq!(t.layout(w, loose(100.0, 50.0)), Ok(Size::new(25.0, 40.0)));
        assert_eq!(
            t.constraints(c[0]),
            Some(BoxConstraints::new(0.0, f64::INFINITY, 0.0, 50.0))
        );
        let offsets: Vec<Offset> = c.iter().map(|&id| t.offset(id).unwrap()).collect();
        assert_eq!(
            offsets,
            [
                Offset::new(0.0, 0.0),
                Offset::new(0.0, 20.0),
                Offset::new(10.0, 0.0)
            ]
        );

        // Up flips the main axis of a vertical wrap, RTL its cross axis.
        wrap.vertical_direction = VerticalDirection::Up;
        wrap.text_direction = TextDirection::Rtl;
        let (size, offsets) = run(wrap, &children, loose(100.0, 50.0));
        assert_eq!(size, Size::new(25.0, 40.0));
        assert_eq!(offsets, [(15.0, 20.0), (15.0, 0.0), (0.0, 20.0)]);
    }

    #[test]
    fn unbounded_main_axis_never_wraps() {
        let children = [(40.0, 10.0), (40.0, 10.0), (40.0, 10.0)];
        let (size, offsets) = run(horizontal(), &children, BoxConstraints::UNBOUNDED);
        assert_eq!(size, Size::new(120.0, 10.0));
        assert_eq!(offsets, [(0.0, 0.0), (40.0, 0.0), (80.0, 0.0)]);
    }

    #[test]
    fn zero_children_take_the_smallest_size() {
        let (size, _) = run(horizontal(), &[], BoxConstraints::new(10.0, 100.0, 20.0, 100.0));
        assert_eq!(size, Size::new(10.0, 20.0));
    }

    #[test]
    fn clips_only_when_overflowing_and_asked() {
        let mut t = RenderTree::new();
        let mut wrap = horizontal();
        wrap.clip_behavior = Clip::AntiAlias;
        let w = t.insert(wrap);
        let a = t.insert(Probe::new(Size::new(30.0, 10.0), Color::RED, counter()));
        let b = t.insert(Probe::new(Size::new(30.0, 10.0), Color::GREEN, counter()));
        t.append_child(w, a).unwrap();
        t.append_child(w, b).unwrap();
        t.layout(w, loose(100.0, 100.0)).unwrap();
        assert_eq!(
            t.paint(w).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 30.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(30.0, 0.0, 30.0, 10.0), Color::GREEN),
            ]
        );
        // Two runs of 10 in a height of 15.
        t.layout(w, loose(40.0, 15.0)).unwrap();
        assert!(t.object::<RenderWrap>(w).unwrap().has_visual_overflow());
        assert_eq!(
            t.paint(w).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 30.0, 15.0)),
                fill(Rect::from_ltwh(0.0, 0.0, 30.0, 10.0), Color::RED),
                fill(Rect::from_ltwh(0.0, 10.0, 30.0, 10.0), Color::GREEN),
                DrawOp::Restore,
            ]
        );
        // Hit testing follows the layout and stays inside the wrap.
        assert_eq!(t.hit_test(w, Offset::new(5.0, 12.0)).path(), [b, w]);
        assert_eq!(t.hit_test(w, Offset::new(5.0, 2.0)).path(), [a, w]);
        assert!(t.hit_test(w, Offset::new(5.0, 17.0)).is_empty());
    }
}
