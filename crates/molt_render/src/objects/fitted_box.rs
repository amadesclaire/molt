//! [`RenderFittedBox`].

use molt_core::{Affine, Alignment, BoxConstraints, BoxFit, Clip, Offset, Rect, Size, apply_box_fit};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy;
use crate::objects::transform::paint_transformed;
use crate::paint::PaintCtx;
use crate::semantics::SemanticsCtx;
use crate::tree::RenderId;

/// Scales and positions its child within itself according to `fit`, like
/// Flutter's `RenderFittedBox`.
///
/// The child is laid out with unbounded constraints, so it takes its natural
/// size. The box then takes the size closest to the child's that the
/// incoming constraints allow, keeping the child's aspect ratio where it can
/// ([`BoxFit::ScaleDown`] never grows past the child's size). The child is
/// painted scaled by [`apply_box_fit`] and placed by `alignment`. Without a
/// child the box takes the smallest allowed size.
///
/// When the fit crops the child (cover, or a child larger than the box with
/// [`BoxFit::None`]), the overflow is clipped to the box unless
/// `clip_behavior` is [`Clip::None`]. Hit test positions are mapped through
/// the inverse of the paint transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderFittedBox {
    /// How to fit the child into the box.
    pub fit: BoxFit,
    /// Where to put the fitted child, and which part of the child to keep
    /// when it is cropped.
    pub alignment: Alignment,
    /// Whether to clip a cropped child. Flutter's default is [`Clip::None`].
    pub clip_behavior: Clip,
    /// Child-to-box transform and whether the child overflows, from the last
    /// layout.
    paint_data: Option<PaintData>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PaintData {
    transform: Affine,
    has_visual_overflow: bool,
}

impl RenderFittedBox {
    /// Creates a fitted box.
    pub const fn new(fit: BoxFit, alignment: Alignment, clip_behavior: Clip) -> Self {
        Self {
            fit,
            alignment,
            clip_behavior,
            paint_data: None,
        }
    }

    /// The transform from the child's coordinates to the box's, as of the
    /// last layout. `None` before layout and without a child.
    pub fn paint_transform(&self) -> Option<Affine> {
        self.paint_data.map(|d| d.transform)
    }

    /// Whether the fitted child sticks out of the box, as of the last
    /// layout.
    pub fn has_visual_overflow(&self) -> bool {
        self.paint_data.is_some_and(|d| d.has_visual_overflow)
    }

    /// The box's size for a child of `child_size`, shared by layout and dry
    /// layout as in Flutter's `performLayout` and `computeDryLayout`.
    fn size_for(&self, constraints: BoxConstraints, child_size: Size) -> Size {
        if self.fit == BoxFit::ScaleDown {
            let unconstrained = constraints
                .loosen()
                .constrain_size_and_attempt_to_preserve_aspect_ratio(child_size);
            constraints.constrain(unconstrained)
        } else {
            constraints.constrain_size_and_attempt_to_preserve_aspect_ratio(child_size)
        }
    }

    /// Flutter's `_updatePaintData`.
    fn compute_paint_data(&self, child_size: Size, size: Size) -> PaintData {
        let sizes = apply_box_fit(self.fit, child_size, size);
        if sizes.source.is_empty() {
            // An empty child or box paints nothing, so any transform will do.
            return PaintData {
                transform: Affine::IDENTITY,
                has_visual_overflow: false,
            };
        }
        let scale_x = sizes.destination.width / sizes.source.width;
        let scale_y = sizes.destination.height / sizes.source.height;
        let source = self
            .alignment
            .inscribe(sizes.source, Rect::from_origin_size(Offset::ZERO, child_size));
        let destination = self
            .alignment
            .inscribe(sizes.destination, Rect::from_origin_size(Offset::ZERO, size));
        PaintData {
            transform: Affine::translate(destination.top_left())
                * Affine::scale(scale_x, scale_y)
                * Affine::translate(-source.top_left()),
            has_visual_overflow: source.width() < child_size.width || source.height() < child_size.height,
        }
    }
}

impl Default for RenderFittedBox {
    /// [`BoxFit::Contain`], centered, no clip: Flutter's defaults.
    fn default() -> Self {
        Self::new(BoxFit::Contain, Alignment::CENTER, Clip::None)
    }
}

impl RenderObject for RenderFittedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            self.paint_data = None;
            return constraints.smallest();
        };
        let child_size = ctx.layout_child(child, BoxConstraints::UNBOUNDED);
        ctx.position_child(child, Offset::ZERO);
        let size = self.size_for(constraints, child_size);
        self.paint_data = Some(self.compute_paint_data(child_size, size));
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let (Some(child), Some(data)) = (ctx.child(), self.paint_data) else {
            return;
        };
        let size = ctx.size();
        if size.is_empty() || ctx.child_size(child).is_empty() {
            return;
        }
        if data.has_visual_overflow && self.clip_behavior.clips() {
            ctx.canvas().save();
            ctx.canvas().clip_rect(Rect::from_origin_size(offset, size));
            paint_transformed(ctx, offset, data.transform);
            ctx.canvas().restore();
        } else {
            paint_transformed(ctx, offset, data.transform);
        }
    }

    fn semantics_child_transform(&self, ctx: &SemanticsCtx<'_>, child: RenderId) -> Affine {
        self.paint_data.map_or(Affine::IDENTITY, |d| d.transform) * Affine::translate(ctx.child_offset(child))
    }

    /// Flutter's `RenderFittedBox.describeApproximatePaintClip`: the box
    /// while the child overflows it and `clip_behavior` clips.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        (self.clip_behavior.clips() && self.paint_data.is_some_and(|d| d.has_visual_overflow))
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let size = ctx.size();
        let (Some(child), Some(data)) = (ctx.children().next(), self.paint_data) else {
            return false;
        };
        if size.is_empty() || ctx.child_size(child).is_empty() || !size.contains(position) {
            return false;
        }
        let Some(inverse) = data.transform.inverse() else {
            return false;
        };
        let hit = ctx.hit_test_children(inverse.transform_point(position));
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    // Flutter's `RenderFittedBox` keeps the `RenderProxyBox` intrinsics and
    // baseline: the child's, unscaled.

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => self.size_for(
                constraints,
                ctx.child_dry_layout(child, BoxConstraints::UNBOUNDED),
            ),
            None => constraints.smallest(),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Probe, counter, fill};
    use crate::{RenderId, RenderPadding, RenderTree};
    use molt_core::{Color, EdgeInsets};
    use molt_paint::DrawOp;

    const TIGHT_100: BoxConstraints = BoxConstraints::tight(Size::new(100.0, 100.0));

    /// A fitted box with an opaque child that wants `child`, laid out with
    /// `constraints`.
    fn fitted(
        fit: BoxFit,
        clip: Clip,
        child: Size,
        constraints: BoxConstraints,
    ) -> (RenderTree, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let f = t.insert(RenderFittedBox::new(fit, Alignment::CENTER, clip));
        let c = t.insert(Probe::new(child, Color::RED, counter()));
        t.append_child(f, c).unwrap();
        t.layout(f, constraints).unwrap();
        (t, f, c)
    }

    fn transform_of(t: &RenderTree, f: RenderId) -> Affine {
        t.object::<RenderFittedBox>(f).unwrap().paint_transform().unwrap()
    }

    #[test]
    fn child_is_laid_out_unconstrained() {
        let (t, f, c) = fitted(BoxFit::Contain, Clip::None, Size::new(200.0, 100.0), TIGHT_100);
        assert_eq!(t.constraints(c), Some(BoxConstraints::UNBOUNDED));
        assert_eq!(t.size(c), Some(Size::new(200.0, 100.0)));
        assert_eq!(t.offset(c), Some(Offset::ZERO));
        assert_eq!(t.size(f), Some(Size::new(100.0, 100.0)));

        let mut t = RenderTree::new();
        let lone = t.insert(RenderFittedBox::default());
        assert_eq!(
            t.layout(lone, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
            Ok(Size::new(5.0, 7.0))
        );
        assert_eq!(t.object::<RenderFittedBox>(lone).unwrap().paint_transform(), None);
        assert!(t.paint(lone).unwrap().is_empty());
        assert!(t.hit_test(lone, Offset::new(1.0, 1.0)).is_empty());
    }

    #[test]
    fn sizes_for_each_fit() {
        let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
        let min = BoxConstraints::new(50.0, 100.0, 80.0, 100.0);
        let fits = [
            BoxFit::Fill,
            BoxFit::Contain,
            BoxFit::Cover,
            BoxFit::FitWidth,
            BoxFit::FitHeight,
            BoxFit::None,
        ];
        for fit in fits {
            let size = |child, constraints| {
                let (t, f, _) = fitted(fit, Clip::None, child, constraints);
                t.size(f).unwrap()
            };
            assert_eq!(
                size(Size::new(40.0, 20.0), loose),
                Size::new(40.0, 20.0),
                "{fit:?}"
            );
            assert_eq!(
                size(Size::new(200.0, 100.0), loose),
                Size::new(100.0, 50.0),
                "{fit:?}"
            );
            assert_eq!(
                size(Size::new(40.0, 20.0), min),
                Size::new(100.0, 80.0),
                "{fit:?}"
            );
            assert_eq!(
                size(Size::new(40.0, 20.0), TIGHT_100),
                Size::new(100.0, 100.0),
                "{fit:?}"
            );
        }
        // Scale down never grows past the child, but respects the minimums.
        let size = |child, constraints| {
            let (t, f, _) = fitted(BoxFit::ScaleDown, Clip::None, child, constraints);
            t.size(f).unwrap()
        };
        assert_eq!(size(Size::new(40.0, 20.0), loose), Size::new(40.0, 20.0));
        assert_eq!(size(Size::new(200.0, 100.0), loose), Size::new(100.0, 50.0));
        assert_eq!(size(Size::new(40.0, 20.0), min), Size::new(50.0, 80.0));
        assert_eq!(size(Size::new(40.0, 20.0), TIGHT_100), Size::new(100.0, 100.0));
    }

    /// A 40 x 20 child in a tight 100 x 100 box, centered.
    #[test]
    fn transforms_for_each_fit() {
        let child = Size::new(40.0, 20.0);
        let cases = [
            (BoxFit::Fill, Affine::scale(2.5, 5.0), false),
            (
                BoxFit::Contain,
                Affine::translate(Offset::new(0.0, 25.0)) * Affine::scale(2.5, 2.5),
                false,
            ),
            (
                BoxFit::FitWidth,
                Affine::translate(Offset::new(0.0, 25.0)) * Affine::scale(2.5, 2.5),
                false,
            ),
            (
                BoxFit::Cover,
                Affine::scale(5.0, 5.0) * Affine::translate(Offset::new(-10.0, 0.0)),
                true,
            ),
            (
                BoxFit::FitHeight,
                Affine::scale(5.0, 5.0) * Affine::translate(Offset::new(-10.0, 0.0)),
                true,
            ),
            (BoxFit::None, Affine::translate(Offset::new(30.0, 40.0)), false),
            (
                BoxFit::ScaleDown,
                Affine::translate(Offset::new(30.0, 40.0)),
                false,
            ),
        ];
        for (fit, expected, overflow) in cases {
            let (t, f, _) = fitted(fit, Clip::None, child, TIGHT_100);
            let object = t.object::<RenderFittedBox>(f).unwrap();
            assert_eq!(transform_of(&t, f), expected, "{fit:?}");
            assert_eq!(object.has_visual_overflow(), overflow, "{fit:?}");
        }
        // A child larger than the box with no fit overflows.
        let (t, f, _) = fitted(BoxFit::None, Clip::None, Size::new(300.0, 300.0), TIGHT_100);
        assert_eq!(
            transform_of(&t, f),
            Affine::translate(Offset::new(-100.0, -100.0))
        );
        assert!(t.object::<RenderFittedBox>(f).unwrap().has_visual_overflow());
    }

    #[test]
    fn alignment_places_the_child() {
        let mut t = RenderTree::new();
        let f = t.insert(RenderFittedBox::new(
            BoxFit::Contain,
            Alignment::BOTTOM_RIGHT,
            Clip::None,
        ));
        let c = t.insert(Probe::new(Size::new(40.0, 20.0), Color::RED, counter()));
        t.append_child(f, c).unwrap();
        t.layout(f, TIGHT_100).unwrap();
        assert_eq!(
            transform_of(&t, f),
            Affine::translate(Offset::new(0.0, 50.0)) * Affine::scale(2.5, 2.5)
        );
        // Cover keeps the right end of the child.
        t.update::<RenderFittedBox>(f, |o| o.fit = BoxFit::Cover);
        t.flush_layout().unwrap();
        assert_eq!(
            transform_of(&t, f),
            Affine::scale(5.0, 5.0) * Affine::translate(Offset::new(-20.0, 0.0))
        );
    }

    /// Paint ops for a 40 x 20 child in a tight 100 x 100 box at (5, 6).
    fn paint_ops(fit: BoxFit, clip: Clip) -> (Vec<DrawOp>, Affine) {
        let mut t = RenderTree::new();
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(5.0, 6.0, 0.0, 0.0)));
        let f = t.insert(RenderFittedBox::new(fit, Alignment::CENTER, clip));
        let c = t.insert(Probe::new(Size::new(40.0, 20.0), Color::RED, counter()));
        t.append_child(pad, f).unwrap();
        t.append_child(f, c).unwrap();
        t.layout(pad, BoxConstraints::tight(Size::new(105.0, 106.0)))
            .unwrap();
        (t.paint(pad).unwrap().ops().to_vec(), transform_of(&t, f))
    }

    #[test]
    fn paint_ops_scale_translate_and_clip() {
        let child = fill(Rect::from_ltwh(0.0, 0.0, 40.0, 20.0), Color::RED);
        let at = DrawOp::Transform(Affine::translate(Offset::new(5.0, 6.0)));
        let (ops, transform) = paint_ops(BoxFit::Contain, Clip::HardEdge);
        assert_eq!(
            ops,
            [
                DrawOp::Save,
                at.clone(),
                DrawOp::Transform(transform),
                child.clone(),
                DrawOp::Restore
            ],
            "contain never overflows, so there is no clip"
        );
        let (ops, transform) = paint_ops(BoxFit::Cover, Clip::HardEdge);
        assert_eq!(
            ops,
            [
                DrawOp::Save,
                DrawOp::ClipRect(Rect::from_ltwh(5.0, 6.0, 100.0, 100.0)),
                DrawOp::Save,
                at.clone(),
                DrawOp::Transform(transform),
                child.clone(),
                DrawOp::Restore,
                DrawOp::Restore,
            ]
        );
        let (ops, transform) = paint_ops(BoxFit::Cover, Clip::None);
        assert_eq!(
            ops,
            [
                DrawOp::Save,
                at,
                DrawOp::Transform(transform),
                child,
                DrawOp::Restore
            ]
        );
        // A pure translation moves the child with no transform op.
        let (ops, _) = paint_ops(BoxFit::None, Clip::HardEdge);
        assert_eq!(ops, [fill(Rect::from_ltwh(35.0, 46.0, 40.0, 20.0), Color::RED)]);
    }

    #[test]
    fn empty_child_paints_and_hits_nothing() {
        let (t, f, _) = fitted(BoxFit::Contain, Clip::None, Size::ZERO, TIGHT_100);
        assert!(t.paint(f).unwrap().is_empty());
        assert!(t.hit_test(f, Offset::new(50.0, 50.0)).is_empty());
    }

    #[test]
    fn hit_test_goes_through_the_inverse() {
        // Contain: the child covers (0, 25) to (100, 75), scaled by 2.5.
        let (t, f, c) = fitted(BoxFit::Contain, Clip::None, Size::new(40.0, 20.0), TIGHT_100);
        let hit = t.hit_test(f, Offset::new(50.0, 30.0));
        assert_eq!(hit.path(), [c, f]);
        assert_eq!(hit.entries[0].local_position, Offset::new(20.0, 2.0));
        assert!(t.hit_test(f, Offset::new(50.0, 10.0)).is_empty(), "letterbox");
        assert!(t.hit_test(f, Offset::new(50.0, 80.0)).is_empty(), "letterbox");
        assert!(t.hit_test(f, Offset::new(150.0, 50.0)).is_empty(), "outside");

        // Cover: the parts of the child outside the box are not hit.
        let (t, f, c) = fitted(BoxFit::Cover, Clip::None, Size::new(40.0, 20.0), TIGHT_100);
        let hit = t.hit_test(f, Offset::new(0.0, 0.0));
        assert_eq!(hit.path(), [c, f]);
        assert_eq!(hit.entries[0].local_position, Offset::new(10.0, 0.0));
        assert!(t.hit_test(f, Offset::new(-10.0, 0.0)).is_empty());
    }
}
