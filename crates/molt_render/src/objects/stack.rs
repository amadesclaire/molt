//! [`RenderStack`], [`RenderIndexedStack`] and their [`StackParentData`].

use molt_core::{
    Alignment, AlignmentDirectional, BoxConstraints, Clip, Offset, Rect, Size, StackFit, TextDirection,
};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::align::aligned_offset;
use crate::objects::child_layout::ChildLayouter;
use crate::paint::PaintCtx;
use crate::semantics::SemanticsCtx;
use crate::tree::RenderId;

/// Where a child of a [`RenderStack`] goes, like Flutter's
/// `StackParentData` (set by the `Positioned` widget).
///
/// Store it with [`RenderTree::set_parent_data`](crate::RenderTree::set_parent_data).
/// A child with no parent data, or with every field `None`, is not
/// positioned: it is sized by the stack's [`StackFit`] and placed by its
/// alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StackParentData {
    /// Distance from the stack's left edge to the child's left edge.
    pub left: Option<f64>,
    /// Distance from the stack's top edge to the child's top edge.
    pub top: Option<f64>,
    /// Distance from the stack's right edge to the child's right edge.
    pub right: Option<f64>,
    /// Distance from the stack's bottom edge to the child's bottom edge.
    pub bottom: Option<f64>,
    /// The child's width. Ignored when both `left` and `right` are set.
    pub width: Option<f64>,
    /// The child's height. Ignored when both `top` and `bottom` are set.
    pub height: Option<f64>,
}

impl StackParentData {
    /// Whether any field is set, which makes the child positioned.
    pub fn is_positioned(&self) -> bool {
        self.left.is_some()
            || self.top.is_some()
            || self.right.is_some()
            || self.bottom.is_some()
            || self.width.is_some()
            || self.height.is_some()
    }

    /// The constraints a positioned child gets in a stack of `stack_size`,
    /// as Flutter's `positionedChildConstraints` computes them.
    ///
    /// An axis with both insets is tight to the space between them (never
    /// below zero). Otherwise it is tight to `width` or `height` when set,
    /// and unbounded when not.
    pub fn positioned_child_constraints(&self, stack_size: Size) -> BoxConstraints {
        let width = match (self.left, self.right) {
            (Some(left), Some(right)) => Some(stack_size.width - right - left),
            _ => self.width,
        };
        let height = match (self.top, self.bottom) {
            (Some(top), Some(bottom)) => Some(stack_size.height - bottom - top),
            _ => self.height,
        };
        BoxConstraints::tight_for(width.map(|w| w.max(0.0)), height.map(|h| h.max(0.0)))
    }
}

/// Stacks its children on top of each other, the first one at the back,
/// like Flutter's `RenderStack` (behind `Stack`).
///
/// Children are either positioned, with a [`StackParentData`] that sets at
/// least one field, or not.
///
/// - Non-positioned children are laid out first, with constraints chosen by
///   [`fit`](Self::fit), and the stack takes the largest of their sizes (at
///   least the incoming minimum). With no non-positioned children the stack
///   takes the largest allowed size, and with no children at all the
///   largest size if it is finite, else the smallest.
/// - Positioned children are then laid out with constraints derived from
///   their insets and placed by them. An axis with neither inset falls back
///   to the alignment.
/// - Non-positioned children are placed by [`alignment`](Self::alignment).
///
/// When a positioned child sticks out of the stack and
/// [`clip_behavior`](Self::clip_behavior) is not [`Clip::None`], painting is
/// clipped to the stack's bounds. Hit testing never reaches past the
/// stack's own size, clipped or not, as in Flutter.
///
/// As in Flutter, the intrinsic sizes are the largest of the non-positioned
/// children's, dry layout runs the same sizing code as layout with each
/// child's dry size, and the baseline is the highest of the children's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderStack {
    /// How non-positioned children, and positioned ones on an axis with no
    /// inset, are placed. Already resolved for the text direction.
    pub alignment: Alignment,
    /// The constraints non-positioned children get.
    pub fit: StackFit,
    /// Whether children that overflow the stack are clipped when painting.
    pub clip_behavior: Clip,
    /// Whether the last layout put a positioned child partly outside the
    /// stack.
    has_visual_overflow: bool,
}

impl RenderStack {
    /// Creates a stack.
    pub const fn new(alignment: Alignment, fit: StackFit, clip_behavior: Clip) -> Self {
        Self {
            alignment,
            fit,
            clip_behavior,
            has_visual_overflow: false,
        }
    }

    /// Creates a stack whose alignment is resolved from a directional one.
    pub fn directional(
        alignment: AlignmentDirectional,
        text_direction: TextDirection,
        fit: StackFit,
        clip_behavior: Clip,
    ) -> Self {
        Self::new(alignment.resolve(text_direction), fit, clip_behavior)
    }

    /// Whether the last layout put a positioned child partly outside the
    /// stack, which is when painting clips.
    pub fn has_visual_overflow(&self) -> bool {
        self.has_visual_overflow
    }

    /// Flutter's `_computeSize`: sizes the non-positioned children (laid
    /// out for real, or dry) and returns the stack's size.
    fn compute_size(&self, ctx: &mut impl ChildLayouter, constraints: BoxConstraints) -> Size {
        let children = ctx.child_ids();
        if children.is_empty() {
            let biggest = constraints.biggest();
            return if biggest.is_finite() {
                biggest
            } else {
                constraints.smallest()
            };
        }
        let non_positioned = match self.fit {
            StackFit::Loose => constraints.loosen(),
            StackFit::Expand => BoxConstraints::tight(constraints.biggest()),
            StackFit::Passthrough => constraints,
        };
        let mut has_non_positioned = false;
        let mut width = constraints.min_width;
        let mut height = constraints.min_height;
        for child in children {
            if positioning(ctx, child).is_none() {
                has_non_positioned = true;
                let child_size = ctx.size_child(child, non_positioned);
                width = width.max(child_size.width);
                height = height.max(child_size.height);
            }
        }
        if has_non_positioned {
            Size::new(width, height)
        } else {
            constraints.biggest()
        }
    }

    /// Flutter's `layoutPositionedChild`: lays out and places one positioned
    /// child, and returns whether it overflows the stack.
    fn layout_positioned_child(
        &self,
        ctx: &mut LayoutCtx<'_>,
        child: RenderId,
        data: StackParentData,
        size: Size,
    ) -> bool {
        let child_size = ctx.layout_child(child, data.positioned_child_constraints(size));
        let aligned = aligned_offset(self.alignment, size, child_size);
        let x = match (data.left, data.right) {
            (Some(left), _) => left,
            (None, Some(right)) => size.width - right - child_size.width,
            (None, None) => aligned.dx,
        };
        let y = match (data.top, data.bottom) {
            (Some(top), _) => top,
            (None, Some(bottom)) => size.height - bottom - child_size.height,
            (None, None) => aligned.dy,
        };
        ctx.position_child(child, Offset::new(x, y));
        x < 0.0 || x + child_size.width > size.width || y < 0.0 || y + child_size.height > size.height
    }

    /// Flutter's `RenderStack.performLayout`.
    fn layout_stack(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.has_visual_overflow = false;
        let size = self.compute_size(ctx, constraints);
        for child in ctx.children() {
            match positioning(ctx, child) {
                None => {
                    let child_size = ctx.child_size(child);
                    ctx.position_child(child, aligned_offset(self.alignment, size, child_size));
                }
                Some(data) => {
                    let overflows = self.layout_positioned_child(ctx, child, data, size);
                    self.has_visual_overflow |= overflows;
                }
            }
        }
        size
    }

    /// The box while the children overflow and `clip_behavior` clips.
    fn overflow_clip(&self, size: Size) -> Option<Rect> {
        (self.clip_behavior.clips() && self.has_visual_overflow)
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }

    /// Flutter's `RenderStack.paint`: clips to the stack's bounds when
    /// needed, then runs `paint_stack`.
    fn paint_clipped(
        &self,
        ctx: &mut PaintCtx<'_>,
        offset: Offset,
        paint_stack: impl FnOnce(&mut PaintCtx<'_>),
    ) {
        if self.clip_behavior.clips() && self.has_visual_overflow {
            let bounds = Rect::from_origin_size(offset, ctx.size());
            ctx.canvas().save();
            ctx.canvas().clip_rect(bounds);
            paint_stack(ctx);
            ctx.canvas().restore();
        } else {
            paint_stack(ctx);
        }
    }
}

impl Default for RenderStack {
    /// Top-left (Flutter's default `topStart` read left to right), loose
    /// fit, hard-edge clipping, as Flutter's `Stack` defaults.
    fn default() -> Self {
        Self::new(Alignment::TOP_LEFT, StackFit::Loose, Clip::HardEdge)
    }
}

/// The child's positioning, or `None` when it is not positioned.
fn positioning(ctx: &impl ChildLayouter, child: RenderId) -> Option<StackParentData> {
    ctx.child_data::<StackParentData>(child)
        .filter(|data| data.is_positioned())
        .copied()
}

/// Flutter's `RenderStack.getIntrinsicDimension`: the largest answer of a
/// non-positioned child.
fn intrinsic_dimension<'a>(
    ctx: &mut IntrinsicCtx<'a>,
    extent: f64,
    child_extent: impl Fn(&mut IntrinsicCtx<'a>, RenderId, f64) -> f64,
) -> f64 {
    let mut result: f64 = 0.0;
    for child in ctx.children() {
        if positioning(ctx, child).is_none() {
            result = result.max(child_extent(ctx, child, extent));
        }
    }
    result
}

impl RenderObject for RenderStack {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.layout_stack(ctx, constraints)
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        intrinsic_dimension(ctx, height, IntrinsicCtx::child_min_intrinsic_width)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        intrinsic_dimension(ctx, height, IntrinsicCtx::child_max_intrinsic_width)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        intrinsic_dimension(ctx, width, IntrinsicCtx::child_min_intrinsic_height)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        intrinsic_dimension(ctx, width, IntrinsicCtx::child_max_intrinsic_height)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        self.compute_size(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        ctx.default_distance_to_highest_actual_baseline(baseline)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        self.paint_clipped(ctx, offset, |ctx| ctx.paint_children(offset));
    }

    /// Flutter's `RenderStack.describeApproximatePaintClip`.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        self.overflow_clip(size)
    }
}

/// A [`RenderStack`] that shows only one of its children, like Flutter's
/// `RenderIndexedStack` (behind `IndexedStack`).
///
/// Every child is laid out exactly as in the stack, so the size accounts
/// for all of them, but only the child at [`index`](Self::index) is painted
/// and hit tested. With no index, or an index past the last child, nothing
/// is.
///
/// Intrinsic sizes and dry layout are the stack's. The baseline is the
/// shown child's, plus its offset, as in Flutter, and `None` when nothing
/// is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderIndexedStack {
    /// The layout and clipping settings.
    pub stack: RenderStack,
    /// The position of the child to show among the children.
    pub index: Option<usize>,
}

impl RenderIndexedStack {
    /// Creates an indexed stack showing the child at `index`.
    pub const fn new(stack: RenderStack, index: Option<usize>) -> Self {
        Self { stack, index }
    }

    /// Flutter's `_childAtIndex`.
    fn displayed_child(&self, mut children: impl Iterator<Item = RenderId>) -> Option<RenderId> {
        children.nth(self.index?)
    }
}

impl Default for RenderIndexedStack {
    /// The default stack showing the first child, as Flutter's
    /// `IndexedStack` defaults.
    fn default() -> Self {
        Self::new(RenderStack::default(), Some(0))
    }
}

impl RenderObject for RenderIndexedStack {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.stack.layout_stack(ctx, constraints)
    }

    // Sized exactly like the stack.

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.stack.compute_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.stack.compute_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.stack.compute_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.stack.compute_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        self.stack.compute_dry_layout(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let child = self.displayed_child(ctx.children())?;
        Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(child) = self.displayed_child(ctx.children()) else {
            return;
        };
        self.stack.paint_clipped(ctx, offset, |ctx| {
            let child_offset = ctx.child_offset(child);
            ctx.paint_child(child, offset + child_offset);
        });
    }

    fn paint_clip(&self, size: Size) -> Option<Rect> {
        self.stack.overflow_clip(size)
    }

    /// Flutter's `RenderIndexedStack.visitChildrenForSemantics`: only the
    /// displayed child.
    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        if let Some(child) = self.displayed_child(ctx.children()) {
            visit(child);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let Some(child) = self.displayed_child(ctx.children()) else {
            return false;
        };
        let child_offset = ctx.child_offset(child);
        let hit = ctx.hit_test_child(child, position - child_offset);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RenderTree;
    use crate::test_support::{Fixed, Probe, counter, fill};
    use crate::{RenderPadding, RenderPositionedBox};
    use molt_core::{Color, EdgeInsets};
    use molt_paint::{DisplayList, DrawOp};

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));
    const TIGHT_100_80: BoxConstraints = BoxConstraints::tight(Size::new(100.0, 80.0));

    fn stack(t: &mut RenderTree, alignment: Alignment, fit: StackFit, clip: Clip) -> RenderId {
        t.insert(RenderStack::new(alignment, fit, clip))
    }

    fn fixed(t: &mut RenderTree, parent: RenderId, w: f64, h: f64) -> RenderId {
        let c = t.insert(Fixed::new(Size::new(w, h), counter()));
        t.append_child(parent, c).unwrap();
        c
    }

    fn positioned(t: &mut RenderTree, parent: RenderId, data: StackParentData, w: f64, h: f64) -> RenderId {
        let c = fixed(t, parent, w, h);
        assert!(t.set_parent_data(c, data));
        c
    }

    fn probe(t: &mut RenderTree, parent: RenderId, w: f64, h: f64, color: Color) -> RenderId {
        let c = t.insert(Probe::new(Size::new(w, h), color, counter()));
        t.append_child(parent, c).unwrap();
        c
    }

    fn pd() -> StackParentData {
        StackParentData::default()
    }

    // ----- StackParentData -----

    #[test]
    fn parent_data_positioning() {
        assert!(!pd().is_positioned());
        assert!(
            StackParentData {
                width: Some(1.0),
                ..pd()
            }
            .is_positioned()
        );
        assert!(
            StackParentData {
                bottom: Some(0.0),
                ..pd()
            }
            .is_positioned()
        );
        let size = Size::new(100.0, 80.0);
        assert_eq!(pd().positioned_child_constraints(size), BoxConstraints::UNBOUNDED);
        let all = StackParentData {
            left: Some(10.0),
            top: Some(5.0),
            right: Some(20.0),
            bottom: Some(15.0),
            width: Some(1.0),
            height: Some(1.0),
        };
        // Both insets win over the explicit extent.
        assert_eq!(
            all.positioned_child_constraints(size),
            BoxConstraints::tight(Size::new(70.0, 60.0))
        );
        let crossed = StackParentData {
            left: Some(60.0),
            right: Some(60.0),
            ..pd()
        };
        assert_eq!(
            crossed.positioned_child_constraints(size),
            BoxConstraints::new(0.0, 0.0, 0.0, f64::INFINITY)
        );
    }

    // ----- Sizing by fit -----

    #[test]
    fn loose_fit_sizes_to_the_largest_child() {
        let mut t = RenderTree::new();
        let s = stack(&mut t, Alignment::TOP_LEFT, StackFit::Loose, Clip::HardEdge);
        let a = fixed(&mut t, s, 30.0, 20.0);
        let b = fixed(&mut t, s, 50.0, 10.0);
        assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(50.0, 20.0)));
        assert_eq!(t.constraints(a), Some(LOOSE_100));
        assert_eq!(t.offset(a), Some(Offset::ZERO));
        assert_eq!(t.offset(b), Some(Offset::ZERO));

        // Loosened minimums still set the stack's minimum size.
        assert_eq!(
            t.layout(s, BoxConstraints::new(60.0, 100.0, 0.0, 100.0)),
            Ok(Size::new(60.0, 20.0))
        );
        assert_eq!(t.constraints(a), Some(LOOSE_100));
        assert_eq!(t.size(a), Some(Size::new(30.0, 20.0)));
    }

    #[test]
    fn expand_fit_forces_the_biggest_size() {
        let mut t = RenderTree::new();
        let s = stack(&mut t, Alignment::CENTER, StackFit::Expand, Clip::HardEdge);
        let a = fixed(&mut t, s, 30.0, 20.0);
        assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(100.0, 100.0)));
        assert_eq!(
            t.constraints(a),
            Some(BoxConstraints::tight(Size::new(100.0, 100.0)))
        );
        assert_eq!(t.offset(a), Some(Offset::ZERO));
    }

    #[test]
    fn passthrough_fit_keeps_the_constraints() {
        let mut t = RenderTree::new();
        let s = stack(&mut t, Alignment::TOP_LEFT, StackFit::Passthrough, Clip::HardEdge);
        let a = fixed(&mut t, s, 30.0, 20.0);
        let b = fixed(&mut t, s, 50.0, 10.0);
        let c = BoxConstraints::new(60.0, 100.0, 30.0, 100.0);
        assert_eq!(t.layout(s, c), Ok(Size::new(60.0, 30.0)));
        assert_eq!(t.constraints(a), Some(c));
        assert_eq!(t.size(a), Some(Size::new(60.0, 30.0)));
        assert_eq!(t.size(b), Some(Size::new(60.0, 30.0)));
    }

    #[test]
    fn unbounded_loose_stack_shrink_wraps() {
        let mut t = RenderTree::new();
        let s = stack(&mut t, Alignment::BOTTOM_RIGHT, StackFit::Loose, Clip::HardEdge);
        let a = fixed(&mut t, s, 30.0, 20.0);
        let b = fixed(&mut t, s, 50.0, 10.0);
        assert_eq!(t.layout(s, BoxConstraints::UNBOUNDED), Ok(Size::new(50.0, 20.0)));
        assert_eq!(t.offset(a), Some(Offset::new(20.0, 0.0)));
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 10.0)));
    }

    #[test]
    fn no_children() {
        let mut t = RenderTree::new();
        let s = t.insert(RenderStack::default());
        assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(100.0, 100.0)));
        assert_eq!(t.layout(s, BoxConstraints::UNBOUNDED), Ok(Size::ZERO));
        assert_eq!(
            t.layout(s, BoxConstraints::new(5.0, f64::INFINITY, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
    }

    #[test]
    fn only_positioned_children_take_the_biggest_size() {
        let mut t = RenderTree::new();
        let s = t.insert(RenderStack::default());
        let p = positioned(
            &mut t,
            s,
            StackParentData {
                left: Some(10.0),
                top: Some(10.0),
                ..pd()
            },
            20.0,
            20.0,
        );
        assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(100.0, 100.0)));
        assert_eq!(t.offset(p), Some(Offset::new(10.0, 10.0)));
        assert_eq!(t.constraints(p), Some(BoxConstraints::UNBOUNDED));
    }

    // ----- Alignment of non-positioned children -----

    #[test]
    fn non_positioned_children_are_aligned() {
        let cases = [
            (Alignment::TOP_LEFT, 0.0, 0.0),
            (Alignment::TOP_CENTER, 35.0, 0.0),
            (Alignment::TOP_RIGHT, 70.0, 0.0),
            (Alignment::CENTER_LEFT, 0.0, 30.0),
            (Alignment::CENTER, 35.0, 30.0),
            (Alignment::CENTER_RIGHT, 70.0, 30.0),
            (Alignment::BOTTOM_LEFT, 0.0, 60.0),
            (Alignment::BOTTOM_CENTER, 35.0, 60.0),
            (Alignment::BOTTOM_RIGHT, 70.0, 60.0),
        ];
        for (alignment, x, y) in cases {
            let mut t = RenderTree::new();
            let s = stack(&mut t, alignment, StackFit::Loose, Clip::HardEdge);
            let big = fixed(&mut t, s, 100.0, 80.0);
            let small = fixed(&mut t, s, 30.0, 20.0);
            assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(100.0, 80.0)));
            assert_eq!(t.offset(big), Some(Offset::ZERO));
            assert_eq!(t.offset(small), Some(Offset::new(x, y)), "{alignment:?}");
        }
    }

    #[test]
    fn directional_alignment_resolves() {
        let mut t = RenderTree::new();
        let s = t.insert(RenderStack::directional(
            AlignmentDirectional::TOP_START,
            TextDirection::Rtl,
            StackFit::Loose,
            Clip::HardEdge,
        ));
        assert_eq!(
            t.object::<RenderStack>(s).unwrap().alignment,
            Alignment::TOP_RIGHT
        );
        let a = fixed(&mut t, s, 30.0, 20.0);
        t.layout(s, TIGHT_100_80).unwrap();
        assert_eq!(t.offset(a), Some(Offset::new(70.0, 0.0)));
    }

    // ----- Positioned children -----

    /// A 100 x 80 stack (tight constraints) with one positioned child that
    /// prefers 50 x 20. Returns the child's constraints, size and offset.
    fn place(alignment: Alignment, data: StackParentData) -> (BoxConstraints, Size, Offset) {
        let mut t = RenderTree::new();
        let s = stack(&mut t, alignment, StackFit::Loose, Clip::HardEdge);
        fixed(&mut t, s, 10.0, 10.0);
        let p = positioned(&mut t, s, data, 50.0, 20.0);
        assert_eq!(t.layout(s, TIGHT_100_80), Ok(Size::new(100.0, 80.0)));
        (
            t.constraints(p).unwrap(),
            t.size(p).unwrap(),
            t.offset(p).unwrap(),
        )
    }

    #[test]
    fn left_and_width() {
        let data = StackParentData {
            left: Some(10.0),
            width: Some(30.0),
            ..pd()
        };
        assert_eq!(
            place(Alignment::TOP_LEFT, data),
            (
                BoxConstraints::new(30.0, 30.0, 0.0, f64::INFINITY),
                Size::new(30.0, 20.0),
                Offset::new(10.0, 0.0)
            )
        );
        // No vertical inset: the alignment places it vertically.
        assert_eq!(place(Alignment::CENTER, data).2, Offset::new(10.0, 30.0));
        assert_eq!(place(Alignment::BOTTOM_RIGHT, data).2, Offset::new(10.0, 60.0));
    }

    #[test]
    fn left_and_right() {
        let data = StackParentData {
            left: Some(10.0),
            right: Some(20.0),
            ..pd()
        };
        assert_eq!(
            place(Alignment::TOP_LEFT, data),
            (
                BoxConstraints::new(70.0, 70.0, 0.0, f64::INFINITY),
                Size::new(70.0, 20.0),
                Offset::new(10.0, 0.0)
            )
        );
    }

    #[test]
    fn right_only() {
        let data = StackParentData {
            right: Some(5.0),
            ..pd()
        };
        assert_eq!(
            place(Alignment::TOP_LEFT, data),
            (
                BoxConstraints::UNBOUNDED,
                Size::new(50.0, 20.0),
                Offset::new(45.0, 0.0)
            )
        );
        assert_eq!(place(Alignment::CENTER, data).2, Offset::new(45.0, 30.0));
    }

    #[test]
    fn bottom_and_height() {
        let data = StackParentData {
            bottom: Some(10.0),
            height: Some(25.0),
            ..pd()
        };
        assert_eq!(
            place(Alignment::TOP_LEFT, data),
            (
                BoxConstraints::new(0.0, f64::INFINITY, 25.0, 25.0),
                Size::new(50.0, 25.0),
                Offset::new(0.0, 45.0)
            )
        );
        // No horizontal inset: the alignment places it horizontally.
        assert_eq!(place(Alignment::CENTER, data).2, Offset::new(25.0, 45.0));
        assert_eq!(place(Alignment::TOP_RIGHT, data).2, Offset::new(50.0, 45.0));
    }

    #[test]
    fn all_four_insets() {
        let data = StackParentData {
            left: Some(10.0),
            top: Some(5.0),
            right: Some(20.0),
            bottom: Some(15.0),
            ..pd()
        };
        assert_eq!(
            place(Alignment::CENTER, data),
            (
                BoxConstraints::tight(Size::new(70.0, 60.0)),
                Size::new(70.0, 60.0),
                Offset::new(10.0, 5.0)
            )
        );
    }

    #[test]
    fn top_and_bottom_with_width_only() {
        let data = StackParentData {
            top: Some(10.0),
            bottom: Some(10.0),
            width: Some(40.0),
            ..pd()
        };
        assert_eq!(
            place(Alignment::CENTER, data),
            (
                BoxConstraints::tight(Size::new(40.0, 60.0)),
                Size::new(40.0, 60.0),
                Offset::new(30.0, 10.0)
            )
        );
    }

    #[test]
    fn positioned_children_do_not_size_the_stack() {
        let mut t = RenderTree::new();
        let s = t.insert(RenderStack::default());
        let a = fixed(&mut t, s, 30.0, 20.0);
        let p = positioned(
            &mut t,
            s,
            StackParentData {
                left: Some(0.0),
                top: Some(0.0),
                ..pd()
            },
            80.0,
            60.0,
        );
        assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(30.0, 20.0)));
        assert_eq!(t.size(a), Some(Size::new(30.0, 20.0)));
        assert_eq!(t.size(p), Some(Size::new(80.0, 60.0)));
        assert!(t.object::<RenderStack>(s).unwrap().has_visual_overflow());
    }

    #[test]
    fn parent_data_with_no_fields_is_not_positioned() {
        let mut t = RenderTree::new();
        let s = stack(&mut t, Alignment::CENTER, StackFit::Loose, Clip::HardEdge);
        let a = positioned(&mut t, s, pd(), 30.0, 20.0);
        assert_eq!(t.layout(s, LOOSE_100), Ok(Size::new(30.0, 20.0)));
        assert_eq!(t.offset(a), Some(Offset::ZERO));
        assert_eq!(t.constraints(a), Some(LOOSE_100));
    }

    #[test]
    fn changing_parent_data_relayouts() {
        let mut t = RenderTree::new();
        let s = t.insert(RenderStack::default());
        fixed(&mut t, s, 100.0, 80.0);
        let p = positioned(
            &mut t,
            s,
            StackParentData {
                left: Some(10.0),
                ..pd()
            },
            20.0,
            20.0,
        );
        t.layout(s, LOOSE_100).unwrap();
        assert_eq!(t.offset(p), Some(Offset::new(10.0, 0.0)));
        t.set_parent_data(
            p,
            StackParentData {
                right: Some(10.0),
                bottom: Some(10.0),
                ..pd()
            },
        );
        assert!(t.needs_layout(s));
        t.layout(s, LOOSE_100).unwrap();
        assert_eq!(t.offset(p), Some(Offset::new(70.0, 50.0)));
    }

    // ----- Paint -----

    /// A 100 x 80 stack with a red background child and a blue positioned
    /// child at (`left`, 10), 30 x 20.
    fn painted(clip: Clip, left: f64) -> (RenderTree, RenderId, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let s = stack(&mut t, Alignment::TOP_LEFT, StackFit::Loose, clip);
        let bg = probe(&mut t, s, 100.0, 80.0, Color::RED);
        let p = probe(&mut t, s, 0.0, 0.0, Color::BLUE);
        t.set_parent_data(
            p,
            StackParentData {
                left: Some(left),
                top: Some(10.0),
                width: Some(30.0),
                height: Some(20.0),
                ..pd()
            },
        );
        t.layout(s, LOOSE_100).unwrap();
        (t, s, bg, p)
    }

    #[test]
    fn paints_children_in_order_without_overflow() {
        let (t, s, _, _) = painted(Clip::HardEdge, 10.0);
        assert!(!t.object::<RenderStack>(s).unwrap().has_visual_overflow());
        assert_eq!(
            t.paint(s).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0), Color::RED),
                fill(Rect::from_ltwh(10.0, 10.0, 30.0, 20.0), Color::BLUE),
            ]
        );
    }

    #[test]
    fn clips_overflowing_children() {
        for clip in [Clip::HardEdge, Clip::AntiAlias] {
            let (t, s, _, _) = painted(clip, 80.0);
            assert!(t.object::<RenderStack>(s).unwrap().has_visual_overflow());
            assert_eq!(
                t.paint(s).unwrap().ops(),
                &[
                    DrawOp::Save,
                    DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0)),
                    fill(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0), Color::RED),
                    fill(Rect::from_ltwh(80.0, 10.0, 30.0, 20.0), Color::BLUE),
                    DrawOp::Restore,
                ]
            );
        }
        // Negative insets overflow too.
        let (t, s, _, _) = painted(Clip::HardEdge, -5.0);
        assert_eq!(
            t.paint(s).unwrap().ops()[1],
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0))
        );
    }

    #[test]
    fn clip_none_paints_the_overflow() {
        let (t, s, _, _) = painted(Clip::None, 80.0);
        assert!(t.object::<RenderStack>(s).unwrap().has_visual_overflow());
        assert_eq!(
            t.paint(s).unwrap().ops(),
            &[
                fill(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0), Color::RED),
                fill(Rect::from_ltwh(80.0, 10.0, 30.0, 20.0), Color::BLUE),
            ]
        );
    }

    #[test]
    fn clip_rect_follows_the_paint_offset() {
        let mut t = RenderTree::new();
        let pad = t.insert(RenderPadding::new(EdgeInsets::all(5.0)));
        let s2 = t.insert(RenderStack::default());
        t.append_child(pad, s2).unwrap();
        let bg = probe(&mut t, s2, 20.0, 20.0, Color::RED);
        let p = probe(&mut t, s2, 0.0, 0.0, Color::BLUE);
        t.set_parent_data(
            p,
            StackParentData {
                right: Some(-5.0),
                bottom: Some(0.0),
                width: Some(10.0),
                height: Some(10.0),
                ..pd()
            },
        );
        t.layout(pad, LOOSE_100).unwrap();
        assert_eq!(t.offset(s2), Some(Offset::new(5.0, 5.0)));
        assert_eq!(t.offset(bg), Some(Offset::ZERO));
        assert_eq!(t.offset(p), Some(Offset::new(15.0, 10.0)));
        assert_eq!(
            t.paint(pad).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::ClipRect(Rect::from_ltwh(5.0, 5.0, 20.0, 20.0)),
                fill(Rect::from_ltwh(5.0, 5.0, 20.0, 20.0), Color::RED),
                fill(Rect::from_ltwh(20.0, 15.0, 10.0, 10.0), Color::BLUE),
                DrawOp::Restore,
            ]
        );
    }

    // ----- Hit testing -----

    #[test]
    fn hit_tests_the_top_child_first() {
        for clip in [Clip::None, Clip::HardEdge] {
            let (t, s, bg, p) = painted(clip, 80.0);
            // Inside both: the positioned child is on top.
            let hit = t.hit_test(s, Offset::new(85.0, 15.0));
            assert_eq!(hit.path(), [p, s]);
            assert_eq!(hit.entries[0].local_position, Offset::new(5.0, 5.0));
            // Only the background.
            assert_eq!(t.hit_test(s, Offset::new(50.0, 50.0)).path(), [bg, s]);
            // Inside the overflowing child but outside the stack: no hit,
            // whatever the clip.
            assert!(t.hit_test(s, Offset::new(105.0, 15.0)).is_empty(), "{clip:?}");
        }
    }

    #[test]
    fn transparent_stack_is_not_hit_by_itself() {
        let mut t = RenderTree::new();
        let s = t.insert(RenderStack::default());
        let a = probe(&mut t, s, 10.0, 10.0, Color::RED);
        t.layout(s, BoxConstraints::tight(Size::new(50.0, 50.0))).unwrap();
        assert_eq!(t.size(a), Some(Size::new(10.0, 10.0)));
        assert!(t.hit_test(s, Offset::new(20.0, 20.0)).is_empty());
        assert_eq!(t.hit_test(s, Offset::new(5.0, 5.0)).path(), [a, s]);
    }

    // ----- RenderIndexedStack -----

    /// An indexed stack over three children: red 100 x 80, green 40 x 40 at
    /// the center, and a blue child positioned at (`left`, 0), 30 x 30.
    fn indexed(index: Option<usize>, left: f64) -> (RenderTree, RenderId, [RenderId; 3]) {
        let mut t = RenderTree::new();
        let s = t.insert(RenderIndexedStack::new(
            RenderStack::new(Alignment::CENTER, StackFit::Loose, Clip::HardEdge),
            index,
        ));
        let a = probe(&mut t, s, 100.0, 80.0, Color::RED);
        let b = probe(&mut t, s, 40.0, 40.0, Color::GREEN);
        let c = probe(&mut t, s, 0.0, 0.0, Color::BLUE);
        t.set_parent_data(
            c,
            StackParentData {
                left: Some(left),
                top: Some(0.0),
                width: Some(30.0),
                height: Some(30.0),
                ..pd()
            },
        );
        t.layout(s, LOOSE_100).unwrap();
        (t, s, [a, b, c])
    }

    #[test]
    fn indexed_stack_lays_out_every_child() {
        let (t, s, [a, b, c]) = indexed(Some(1), 0.0);
        assert_eq!(t.size(s), Some(Size::new(100.0, 80.0)));
        assert_eq!(t.size(a), Some(Size::new(100.0, 80.0)));
        assert_eq!(t.offset(b), Some(Offset::new(30.0, 20.0)));
        assert_eq!(t.size(c), Some(Size::new(30.0, 30.0)));
        assert!(!t.needs_layout(a) && !t.needs_layout(c));
    }

    #[test]
    fn indexed_stack_paints_only_the_indexed_child() {
        let (t, s, _) = indexed(Some(1), 0.0);
        assert_eq!(
            t.paint(s).unwrap().ops(),
            &[fill(Rect::from_ltwh(30.0, 20.0, 40.0, 40.0), Color::GREEN)]
        );
        let (t, s, _) = indexed(Some(0), 0.0);
        assert_eq!(
            t.paint(s).unwrap().ops(),
            &[fill(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0), Color::RED)]
        );
        let (t, s, _) = indexed(None, 0.0);
        assert_eq!(t.paint(s), Ok(DisplayList::new()));
        let (t, s, _) = indexed(Some(3), 0.0);
        assert_eq!(t.paint(s), Ok(DisplayList::new()));
    }

    #[test]
    fn indexed_stack_clips_when_any_child_overflows() {
        // The overflowing blue child is not shown, but Flutter's overflow
        // flag covers every positioned child, so the clip still applies.
        let (t, s, _) = indexed(Some(1), 90.0);
        assert_eq!(
            t.paint(s).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0)),
                fill(Rect::from_ltwh(30.0, 20.0, 40.0, 40.0), Color::GREEN),
                DrawOp::Restore,
            ]
        );
        let (t, s, _) = indexed(Some(2), 90.0);
        assert_eq!(
            t.paint(s).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 100.0, 80.0)),
                fill(Rect::from_ltwh(90.0, 0.0, 30.0, 30.0), Color::BLUE),
                DrawOp::Restore,
            ]
        );
    }

    #[test]
    fn indexed_stack_hit_tests_only_the_indexed_child() {
        let (t, s, [a, b, _]) = indexed(Some(0), 0.0);
        // The blue child covers (5, 5) and the green one (50, 40), but only
        // the red one is tested.
        assert_eq!(t.hit_test(s, Offset::new(5.0, 5.0)).path(), [a, s]);
        assert_eq!(t.hit_test(s, Offset::new(50.0, 40.0)).path(), [a, s]);

        let (t, s, _) = indexed(Some(1), 0.0);
        let hit = t.hit_test(s, Offset::new(50.0, 40.0));
        assert_eq!(hit.path(), [b, s]);
        assert_eq!(hit.entries[0].local_position, Offset::new(20.0, 20.0));
        assert!(t.hit_test(s, Offset::new(5.0, 5.0)).is_empty());

        let (t, s, _) = indexed(None, 0.0);
        assert!(t.hit_test(s, Offset::new(5.0, 5.0)).is_empty());
        let (t, s, _) = indexed(Some(7), 0.0);
        assert!(t.hit_test(s, Offset::new(5.0, 5.0)).is_empty());

        // Outside the stack, even where the shown child overflows.
        let (t, s, [_, _, c]) = indexed(Some(2), 90.0);
        assert_eq!(t.hit_test(s, Offset::new(95.0, 5.0)).path(), [c, s]);
        assert!(t.hit_test(s, Offset::new(105.0, 5.0)).is_empty());
    }

    #[test]
    fn indexed_stack_default_and_index_change() {
        let d = RenderIndexedStack::default();
        assert_eq!(d.index, Some(0));
        assert_eq!(d.stack, RenderStack::default());
        assert_eq!(d.stack.clip_behavior, Clip::HardEdge);
        let (mut t, s, _) = indexed(Some(0), 0.0);
        t.update_paint_only::<RenderIndexedStack>(s, |o| o.index = Some(1));
        assert_eq!(
            t.flush_paint(s).unwrap().ops(),
            &[fill(Rect::from_ltwh(30.0, 20.0, 40.0, 40.0), Color::GREEN)]
        );
    }

    #[test]
    fn stack_inside_center() {
        // A loose stack under a centering box shrink-wraps its children.
        let mut t = RenderTree::new();
        let center = t.insert(RenderPositionedBox::center());
        let s = t.insert(RenderStack::default());
        t.append_child(center, s).unwrap();
        fixed(&mut t, s, 30.0, 20.0);
        assert_eq!(t.layout(center, LOOSE_100), Ok(Size::new(100.0, 100.0)));
        assert_eq!(t.size(s), Some(Size::new(30.0, 20.0)));
        assert_eq!(t.offset(s), Some(Offset::new(35.0, 40.0)));
    }
}
