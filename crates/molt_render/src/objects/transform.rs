//! [`RenderTransform`], [`RenderFractionalTranslation`] and
//! [`RenderRotatedBox`].
//!
//! All three paint their child through a transform and map hit test
//! positions back through it. Flutter's `RenderTransform` and
//! `RenderFractionalTranslation` leave themselves out of the hit test path.
//! Here every object that passes a hit to its child adds itself after the
//! child, so the path always runs unbroken from the target to the root, as
//! for every other molt object. The entry's position is the untransformed
//! one, in the object's own coordinates.

use molt_core::{Affine, Alignment, BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::{self, proxy_layout};
use crate::paint::PaintCtx;
use crate::semantics::SemanticsCtx;
use crate::tree::RenderId;

/// Paints the children with `transform` applied on top of `offset`.
///
/// A pure translation is applied by moving the children, with no canvas
/// transform, as Flutter does. A transform that cannot be inverted squashes
/// everything to a line or a point, so nothing is painted, also as in
/// Flutter.
pub(super) fn paint_transformed(ctx: &mut PaintCtx<'_>, offset: Offset, transform: Affine) {
    if let Some(translation) = transform.is_translation() {
        ctx.paint_children(offset + translation);
        return;
    }
    let det = transform.determinant();
    if det == 0.0 || !det.is_finite() {
        return;
    }
    let canvas = ctx.canvas();
    canvas.save();
    if offset != Offset::ZERO {
        canvas.translate(offset.dx, offset.dy);
    }
    canvas.transform(transform);
    ctx.paint_children(Offset::ZERO);
    ctx.canvas().restore();
}

/// Hit tests the children at `child_position` and adds this node, at
/// `position`, if one of them is hit.
fn hit_test_children_at(ctx: &mut HitTestCtx<'_>, position: Offset, child_position: Offset) -> bool {
    let hit = ctx.hit_test_children(child_position);
    if hit {
        ctx.add_self(position);
    }
    hit
}

/// Applies a transform to its child when painting, like Flutter's
/// `RenderTransform`.
///
/// Layout is unaffected: the box sizes itself to its child, laid out with
/// the incoming constraints, or to the smallest allowed size without one.
///
/// The transform is applied about a pivot: `origin` (in the box's
/// coordinates) plus the point `alignment` names in the box. With neither,
/// it is applied about the box's top-left corner. See
/// [`effective_transform`](Self::effective_transform).
///
/// As in Flutter, hit testing does not check the box's own size, since the
/// child may be drawn well outside it. With `transform_hit_tests`, positions
/// are mapped through the inverse transform before reaching the child, and
/// nothing is hit when the transform cannot be inverted. Without it, the
/// child is tested at the untransformed position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderTransform {
    /// The transform, applied about the pivot.
    pub transform: Affine,
    /// Pivot offset in the box's coordinates, added to the alignment point.
    pub origin: Option<Offset>,
    /// Pivot point named relative to the box's size.
    pub alignment: Option<Alignment>,
    /// Whether hit test positions go through the inverse transform.
    pub transform_hit_tests: bool,
}

impl RenderTransform {
    /// Creates a transform about the top-left corner that also transforms
    /// hit tests, Flutter's default.
    pub const fn new(transform: Affine) -> Self {
        Self {
            transform,
            origin: None,
            alignment: None,
            transform_hit_tests: true,
        }
    }

    /// Returns a copy with the pivot offset set to `origin`.
    pub const fn with_origin(mut self, origin: Offset) -> Self {
        self.origin = Some(origin);
        self
    }

    /// Returns a copy with the pivot alignment set to `alignment`.
    pub const fn with_alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// Returns a copy with `transform_hit_tests` set.
    pub const fn with_transform_hit_tests(mut self, transform_hit_tests: bool) -> Self {
        self.transform_hit_tests = transform_hit_tests;
        self
    }

    /// The transform actually applied to a box of `size`: a translation to
    /// the pivot, then `transform`, then the translation back.
    ///
    /// Flutter's `_effectiveTransform`. Returns `transform` unchanged when
    /// there is neither an origin nor an alignment.
    pub fn effective_transform(&self, size: Size) -> Affine {
        if self.origin.is_none() && self.alignment.is_none() {
            return self.transform;
        }
        let pivot =
            self.origin.unwrap_or(Offset::ZERO) + self.alignment.map_or(Offset::ZERO, |a| a.along_size(size));
        Affine::translate(pivot) * self.transform * Affine::translate(-pivot)
    }
}

impl RenderObject for RenderTransform {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if ctx.child().is_none() {
            return;
        }
        paint_transformed(ctx, offset, self.effective_transform(ctx.size()));
    }

    fn semantics_child_transform(&self, ctx: &SemanticsCtx<'_>, child: RenderId) -> Affine {
        self.effective_transform(ctx.size()) * Affine::translate(ctx.child_offset(child))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let child_position = if self.transform_hit_tests {
            match self.effective_transform(ctx.size()).inverse() {
                Some(inverse) => inverse.transform_point(position),
                None => return false,
            }
        } else {
            position
        };
        hit_test_children_at(ctx, position, child_position)
    }
}

/// Moves its child by a fraction of its own size when painting, like
/// Flutter's `RenderFractionalTranslation`.
///
/// A `translation` of (1, 0) moves the child right by the box's width.
/// Layout is unaffected: the box sizes itself to its child, laid out with the
/// incoming constraints, or to the smallest allowed size without one.
///
/// As in Flutter, hit testing does not check the box's own size. With
/// `transform_hit_tests`, positions are moved back by the translation before
/// reaching the child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderFractionalTranslation {
    /// The translation, in fractions of the box's width and height.
    pub translation: Offset,
    /// Whether hit test positions are moved back by the translation.
    pub transform_hit_tests: bool,
}

impl RenderFractionalTranslation {
    /// Creates a fractional translation that also moves hit tests,
    /// Flutter's default.
    pub const fn new(translation: Offset) -> Self {
        Self {
            translation,
            transform_hit_tests: true,
        }
    }

    /// Returns a copy with `transform_hit_tests` set.
    pub const fn with_transform_hit_tests(mut self, transform_hit_tests: bool) -> Self {
        self.transform_hit_tests = transform_hit_tests;
        self
    }

    /// The translation in logical pixels for a box of `size`.
    pub fn pixel_offset(&self, size: Size) -> Offset {
        Offset::new(
            self.translation.dx * size.width,
            self.translation.dy * size.height,
        )
    }
}

impl RenderObject for RenderFractionalTranslation {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let shift = self.pixel_offset(ctx.size());
        ctx.paint_children(offset + shift);
    }

    fn semantics_child_transform(&self, ctx: &SemanticsCtx<'_>, child: RenderId) -> Affine {
        Affine::translate(self.pixel_offset(ctx.size()) + ctx.child_offset(child))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let child_position = if self.transform_hit_tests {
            position - self.pixel_offset(ctx.size())
        } else {
            position
        };
        hit_test_children_at(ctx, position, child_position)
    }
}

/// The rotation by `turns` quarter turns clockwise, with exact coefficients.
fn quarter_rotation(turns: i32) -> Affine {
    match turns.rem_euclid(4) {
        0 => Affine::IDENTITY,
        1 => Affine::new([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        2 => Affine::new([-1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
        _ => Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, 0.0]),
    }
}

/// Rotates its child by a whole number of quarter turns, in layout as well
/// as in paint, like Flutter's `RenderRotatedBox`.
///
/// For an odd number of turns the child gets the incoming constraints with
/// width and height swapped, and the box takes the child's size with width
/// and height swapped. The child is painted rotated clockwise about the
/// box's center. Without a child the box takes the smallest allowed size.
///
/// Hit testing checks the box's own size, then maps the position through
/// the inverse rotation to the child.
///
/// Flutter builds the rotation with `rotateZ`, whose sine and cosine are not
/// exactly 0 and 1 for quarter turns. Here the coefficients are exact, so a
/// rotated child lands on whole pixels.
///
/// Intrinsic sizes and dry layout follow Flutter: for an odd number of
/// turns the child's width and height answers are swapped. A rotated box
/// has no baseline. Unrotated (a multiple of four turns) it reports the
/// child's, which Flutter does not (its `RenderRotatedBox` never has one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderRotatedBox {
    /// Clockwise quarter turns. Any integer, taken modulo 4.
    pub quarter_turns: i32,
    /// The child's paint transform from the last layout, `None` without a
    /// child.
    paint_transform: Option<Affine>,
}

impl RenderRotatedBox {
    /// Creates a box that rotates its child by `quarter_turns` clockwise
    /// quarter turns.
    pub const fn new(quarter_turns: i32) -> Self {
        Self {
            quarter_turns,
            paint_transform: None,
        }
    }

    /// The transform from the child's coordinates to the box's, as of the
    /// last layout. `None` before layout and without a child.
    pub const fn paint_transform(&self) -> Option<Affine> {
        self.paint_transform
    }

    fn is_vertical(&self) -> bool {
        self.quarter_turns.rem_euclid(2) == 1
    }

    /// The child's constraints: `constraints` with width and height swapped
    /// for an odd number of turns.
    fn child_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        if self.is_vertical() {
            let c = constraints;
            BoxConstraints::new(c.min_height, c.max_height, c.min_width, c.max_width)
        } else {
            constraints
        }
    }

    /// The box's size for a child of `child_size`.
    fn size_for(&self, child_size: Size) -> Size {
        if self.is_vertical() {
            Size::new(child_size.height, child_size.width)
        } else {
            child_size
        }
    }
}

impl RenderObject for RenderRotatedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            self.paint_transform = None;
            return constraints.smallest();
        };
        let child_size = ctx.layout_child(child, self.child_constraints(constraints));
        ctx.position_child(child, Offset::ZERO);
        let size = self.size_for(child_size);
        self.paint_transform = Some(
            Affine::translate(size.center())
                * quarter_rotation(self.quarter_turns)
                * Affine::translate(-child_size.center()),
        );
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if ctx.child().is_none() {
            return;
        }
        if let Some(transform) = self.paint_transform {
            paint_transformed(ctx, offset, transform);
        }
    }

    fn semantics_child_transform(&self, ctx: &SemanticsCtx<'_>, child: RenderId) -> Affine {
        self.paint_transform.unwrap_or(Affine::IDENTITY) * Affine::translate(ctx.child_offset(child))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let Some(inverse) = self.paint_transform.and_then(Affine::inverse) else {
            return false;
        };
        hit_test_children_at(ctx, position, inverse.transform_point(position))
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        if self.is_vertical() {
            ctx.child_min_intrinsic_height(child, height)
        } else {
            ctx.child_min_intrinsic_width(child, height)
        }
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        if self.is_vertical() {
            ctx.child_max_intrinsic_height(child, height)
        } else {
            ctx.child_max_intrinsic_width(child, height)
        }
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        if self.is_vertical() {
            ctx.child_min_intrinsic_width(child, width)
        } else {
            ctx.child_min_intrinsic_height(child, width)
        }
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let Some(child) = ctx.child() else {
            return 0.0;
        };
        if self.is_vertical() {
            ctx.child_max_intrinsic_width(child, width)
        } else {
            ctx.child_max_intrinsic_height(child, width)
        }
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => self.size_for(ctx.child_dry_layout(child, self.child_constraints(constraints))),
            None => constraints.smallest(),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        if self.quarter_turns.rem_euclid(4) != 0 {
            return None;
        }
        proxy::proxy_baseline(ctx, baseline)
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use super::*;
    use crate::test_support::{Probe, counter, fill};
    use crate::{RenderId, RenderPadding, RenderTree};
    use molt_core::{Color, EdgeInsets, Rect};
    use molt_paint::DrawOp;

    const LOOSE_100: BoxConstraints = BoxConstraints::loose(Size::new(100.0, 100.0));

    /// `object` with an opaque child that wants `child`, inside a padding of
    /// (5, 6), all laid out loose at 100 x 100.
    fn padded(object: impl RenderObject, child: Size) -> (RenderTree, RenderId, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(5.0, 6.0, 0.0, 0.0)));
        let o = t.insert(object);
        let c = t.insert(Probe::new(child, Color::RED, counter()));
        t.append_child(pad, o).unwrap();
        t.append_child(o, c).unwrap();
        t.layout(pad, LOOSE_100).unwrap();
        (t, pad, o, c)
    }

    /// `object` with an opaque child that wants `child`, laid out tight at
    /// `size`.
    fn alone(object: impl RenderObject, size: Size) -> (RenderTree, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let o = t.insert(object);
        let c = t.insert(Probe::new(Size::ZERO, Color::RED, counter()));
        t.append_child(o, c).unwrap();
        t.layout(o, BoxConstraints::tight(size)).unwrap();
        (t, o, c)
    }

    fn red(rect: Rect) -> DrawOp {
        fill(rect, Color::RED)
    }

    #[test]
    fn transform_layout_passes_through() {
        let (t, _, o, c) = padded(
            RenderTransform::new(Affine::scale(2.0, 2.0)),
            Size::new(30.0, 20.0),
        );
        assert_eq!(t.size(o), Some(Size::new(30.0, 20.0)));
        assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 95.0, 0.0, 94.0)));
        assert_eq!(t.offset(c), Some(Offset::ZERO));
        let mut t = RenderTree::new();
        let lone = t.insert(RenderTransform::new(Affine::IDENTITY));
        assert_eq!(
            t.layout(lone, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
        assert!(t.paint(lone).unwrap().is_empty());
    }

    #[test]
    fn effective_transform_pivots_about_origin_and_alignment() {
        let size = Size::new(40.0, 20.0);
        let s = Affine::scale(2.0, 3.0);
        assert_eq!(RenderTransform::new(s).effective_transform(size), s);
        let centered = RenderTransform::new(s).with_alignment(Alignment::CENTER);
        let pivot = Offset::new(20.0, 10.0);
        assert_eq!(
            centered.effective_transform(size),
            Affine::translate(pivot) * s * Affine::translate(-pivot)
        );
        // The pivot stays put.
        assert_eq!(centered.effective_transform(size).transform_point(pivot), pivot);
        let both = centered.with_origin(Offset::new(1.0, 2.0));
        let pivot = Offset::new(21.0, 12.0);
        assert_eq!(both.effective_transform(size).transform_point(pivot), pivot);
        let origin_only = RenderTransform::new(s).with_origin(Offset::new(4.0, 4.0));
        assert_eq!(
            origin_only
                .effective_transform(size)
                .transform_point(Offset::new(4.0, 4.0)),
            Offset::new(4.0, 4.0)
        );
    }

    #[test]
    fn transform_paint_ops() {
        let rotate = Affine::rotate(FRAC_PI_2);
        let object = RenderTransform::new(rotate).with_alignment(Alignment::CENTER);
        let (t, pad, ..) = padded(object, Size::new(30.0, 20.0));
        let effective = object.effective_transform(Size::new(30.0, 20.0));
        assert_eq!(
            t.paint(pad).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::Transform(Affine::translate(Offset::new(5.0, 6.0))),
                DrawOp::Transform(effective),
                red(Rect::from_ltwh(0.0, 0.0, 30.0, 20.0)),
                DrawOp::Restore,
            ]
        );

        // At offset zero there is no translate.
        let (t, o, _) = alone(
            RenderTransform::new(Affine::scale(2.0, 2.0)),
            Size::new(10.0, 10.0),
        );
        assert_eq!(
            t.paint(o).unwrap().ops(),
            &[
                DrawOp::Save,
                DrawOp::Transform(Affine::scale(2.0, 2.0)),
                red(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
                DrawOp::Restore,
            ]
        );
    }

    #[test]
    fn translation_only_moves_the_child() {
        let object = RenderTransform::new(Affine::translate(Offset::new(10.0, -2.0)));
        let (t, pad, ..) = padded(object, Size::new(30.0, 20.0));
        assert_eq!(
            t.paint(pad).unwrap().ops(),
            &[red(Rect::from_ltwh(15.0, 4.0, 30.0, 20.0))]
        );
        // A scale of 1 about the center is a pure translation (of zero).
        let object = RenderTransform::new(Affine::IDENTITY).with_alignment(Alignment::CENTER);
        let (t, pad, ..) = padded(object, Size::new(30.0, 20.0));
        assert_eq!(
            t.paint(pad).unwrap().ops(),
            &[red(Rect::from_ltwh(5.0, 6.0, 30.0, 20.0))]
        );
    }

    #[test]
    fn non_invertible_transform_paints_and_hits_nothing() {
        let object = RenderTransform::new(Affine::scale(0.0, 1.0));
        let (t, o, _) = alone(object, Size::new(10.0, 10.0));
        assert!(t.paint(o).unwrap().is_empty());
        assert!(t.hit_test(o, Offset::new(0.0, 5.0)).is_empty());
        // Unless hit tests are not transformed.
        let (t, o, c) = alone(object.with_transform_hit_tests(false), Size::new(10.0, 10.0));
        assert_eq!(t.hit_test(o, Offset::new(1.0, 5.0)).path(), [c, o]);
    }

    #[test]
    fn transform_hit_test_under_scale() {
        // Doubled about the top-left: the child covers (0, 0) to (20, 20).
        let (t, o, c) = alone(
            RenderTransform::new(Affine::scale(2.0, 2.0)),
            Size::new(10.0, 10.0),
        );
        let hit = t.hit_test(o, Offset::new(15.0, 15.0));
        assert_eq!(hit.path(), [c, o], "outside the box but inside the drawn child");
        assert_eq!(hit.entries[0].local_position, Offset::new(7.5, 7.5));
        assert_eq!(hit.entries[1].local_position, Offset::new(15.0, 15.0));
        assert!(t.hit_test(o, Offset::new(21.0, 5.0)).is_empty());

        // Halved about the center: the child covers (2.5, 2.5) to (7.5, 7.5).
        let half = RenderTransform::new(Affine::scale(0.5, 0.5)).with_alignment(Alignment::CENTER);
        let (t, o, c) = alone(half, Size::new(10.0, 10.0));
        assert_eq!(t.hit_test(o, Offset::new(5.0, 5.0)).path(), [c, o]);
        assert!(t.hit_test(o, Offset::new(1.0, 1.0)).is_empty());
        assert!(t.hit_test(o, Offset::new(8.0, 5.0)).is_empty());
    }

    #[test]
    fn transform_hit_test_under_rotation_and_translation() {
        // A 40 x 20 child turned a quarter clockwise about its center covers
        // (10, -10) to (30, 30).
        let object = RenderTransform::new(Affine::rotate(FRAC_PI_2)).with_alignment(Alignment::CENTER);
        let (t, o, c) = alone(object, Size::new(40.0, 20.0));
        assert_eq!(t.hit_test(o, Offset::new(20.0, -5.0)).path(), [c, o]);
        assert_eq!(t.hit_test(o, Offset::new(20.0, 25.0)).path(), [c, o]);
        assert!(t.hit_test(o, Offset::new(5.0, 10.0)).is_empty());
        assert!(t.hit_test(o, Offset::new(35.0, 10.0)).is_empty());
        let local = t.hit_test(o, Offset::new(29.0, -9.0)).entries[0].local_position;
        assert!((local - Offset::new(1.0, 1.0)).distance() < 1e-9, "{local:?}");

        let moved = RenderTransform::new(Affine::translate(Offset::new(50.0, 0.0)));
        let (t, o, c) = alone(moved, Size::new(10.0, 10.0));
        assert_eq!(t.hit_test(o, Offset::new(55.0, 5.0)).path(), [c, o]);
        assert!(t.hit_test(o, Offset::new(5.0, 5.0)).is_empty());
        let (t, o, c) = alone(moved.with_transform_hit_tests(false), Size::new(10.0, 10.0));
        assert_eq!(t.hit_test(o, Offset::new(5.0, 5.0)).path(), [c, o]);
        assert!(t.hit_test(o, Offset::new(55.0, 5.0)).is_empty());
    }

    #[test]
    fn fractional_translation() {
        let object = RenderFractionalTranslation::new(Offset::new(0.5, -1.0));
        let (t, pad, o, c) = padded(object, Size::new(30.0, 20.0));
        assert_eq!(t.size(o), Some(Size::new(30.0, 20.0)));
        assert_eq!(t.offset(c), Some(Offset::ZERO));
        assert_eq!(
            t.paint(pad).unwrap().ops(),
            &[red(Rect::from_ltwh(20.0, -14.0, 30.0, 20.0))]
        );
        // In the object's coordinates the child covers (15, -20) to (45, 0).
        assert_eq!(t.hit_test(o, Offset::new(40.0, -5.0)).path(), [c, o]);
        assert!(t.hit_test(o, Offset::new(5.0, 5.0)).is_empty());
        assert_eq!(
            t.hit_test(o, Offset::new(40.0, -5.0)).entries[0].local_position,
            Offset::new(25.0, 15.0)
        );

        let still = object.with_transform_hit_tests(false);
        let (t, _, o, c) = padded(still, Size::new(30.0, 20.0));
        assert_eq!(t.hit_test(o, Offset::new(5.0, 5.0)).path(), [c, o]);
        assert!(t.hit_test(o, Offset::new(40.0, -5.0)).is_empty());
        assert_eq!(still.pixel_offset(Size::new(10.0, 4.0)), Offset::new(5.0, -4.0));
    }

    #[test]
    fn rotated_box_layout_for_each_quarter_turn() {
        for turns in -4..8 {
            let mut t = RenderTree::new();
            let r = t.insert(RenderRotatedBox::new(turns));
            let c = t.insert(Probe::new(Size::new(30.0, 20.0), Color::RED, counter()));
            t.append_child(r, c).unwrap();
            let constraints = BoxConstraints::new(0.0, 100.0, 0.0, 50.0);
            let size = t.layout(r, constraints).unwrap();
            if turns.rem_euclid(2) == 1 {
                assert_eq!(size, Size::new(20.0, 30.0), "turns {turns}");
                assert_eq!(t.constraints(c), Some(BoxConstraints::new(0.0, 50.0, 0.0, 100.0)));
            } else {
                assert_eq!(size, Size::new(30.0, 20.0), "turns {turns}");
                assert_eq!(t.constraints(c), Some(constraints));
            }
            assert_eq!(t.offset(c), Some(Offset::ZERO));
        }
        let mut t = RenderTree::new();
        let lone = t.insert(RenderRotatedBox::new(1));
        assert_eq!(
            t.layout(lone, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
        assert_eq!(
            t.object::<RenderRotatedBox>(lone).unwrap().paint_transform(),
            None
        );
        assert!(t.paint(lone).unwrap().is_empty());
        assert!(t.hit_test(lone, Offset::new(1.0, 1.0)).is_empty());
    }

    /// Where each quarter turn puts the child's top-left corner, for a
    /// 30 x 20 child.
    #[test]
    fn rotated_box_paint_transforms() {
        let corners = [
            (0, Offset::new(0.0, 0.0)),
            (1, Offset::new(20.0, 0.0)),
            (2, Offset::new(30.0, 20.0)),
            (3, Offset::new(0.0, 30.0)),
        ];
        for (turns, corner) in corners {
            let (t, pad, r, _) = padded(RenderRotatedBox::new(turns), Size::new(30.0, 20.0));
            let transform = t
                .object::<RenderRotatedBox>(r)
                .unwrap()
                .paint_transform()
                .unwrap();
            assert_eq!(transform.transform_point(Offset::ZERO), corner, "turns {turns}");
            let child = red(Rect::from_ltwh(0.0, 0.0, 30.0, 20.0));
            let expected = if turns == 0 {
                vec![red(Rect::from_ltwh(5.0, 6.0, 30.0, 20.0))]
            } else {
                vec![
                    DrawOp::Save,
                    DrawOp::Transform(Affine::translate(Offset::new(5.0, 6.0))),
                    DrawOp::Transform(transform),
                    child,
                    DrawOp::Restore,
                ]
            };
            assert_eq!(t.paint(pad).unwrap().ops(), expected.as_slice(), "turns {turns}");
        }
        assert_eq!(quarter_rotation(1), quarter_rotation(-3));
        let exact = quarter_rotation(1).coeffs();
        let approx = Affine::rotate(FRAC_PI_2).coeffs();
        for (e, a) in exact.iter().zip(approx) {
            assert!((e - a).abs() < 1e-12);
        }
    }

    #[test]
    fn rotated_box_hit_test() {
        // One turn: the 30 x 20 child's top-left corner is at the box's
        // top-right corner (20, 0), and the box is 20 x 30.
        let (t, _, r, c) = padded(RenderRotatedBox::new(1), Size::new(30.0, 20.0));
        let hit = t.hit_test(r, Offset::new(19.0, 1.0));
        assert_eq!(hit.path(), [c, r]);
        assert_eq!(hit.entries[0].local_position, Offset::new(1.0, 1.0));
        assert_eq!(hit.entries[1].local_position, Offset::new(19.0, 1.0));
        assert!(
            t.hit_test(r, Offset::new(25.0, 5.0)).is_empty(),
            "outside the box"
        );

        // Two turns: the box's bottom-right is the child's top-left.
        let (t, _, r, c) = padded(RenderRotatedBox::new(2), Size::new(30.0, 20.0));
        let hit = t.hit_test(r, Offset::new(29.0, 19.0));
        assert_eq!(hit.path(), [c, r]);
        assert_eq!(hit.entries[0].local_position, Offset::new(1.0, 1.0));

        // Three turns: the box's bottom-left is the child's top-left.
        let (t, _, r, _) = padded(RenderRotatedBox::new(3), Size::new(30.0, 20.0));
        let hit = t.hit_test(r, Offset::new(1.0, 29.0));
        assert_eq!(hit.entries[0].local_position, Offset::new(1.0, 1.0));
    }
}
