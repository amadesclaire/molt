//! [`RenderClipRect`], [`RenderClipRRect`], [`RenderClipOval`] and
//! [`RenderClipPath`].
//!
//! Each one is a single-child pass-through box that clips its child to a
//! shape filling the box. They follow Flutter's `RenderClip*` objects with
//! the default clippers, plus a path builder for [`RenderClipPath`] in place
//! of Flutter's `CustomClipper<Path>`.
//!
//! Like Flutter, they paint nothing without a child, and hit testing rejects
//! positions outside the shape whatever the [`Clip`] behavior. The display
//! list has no anti-aliasing flag on clips yet, so [`Clip::HardEdge`] and
//! [`Clip::AntiAlias`] record the same ops.

use std::fmt;

use molt_core::{BorderRadius, BoxConstraints, Clip, Offset, Rect, Size};
use molt_paint::{Canvas, Path, PathEl};

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;
use crate::paint::PaintCtx;

/// Paints the children at `offset`, clipped by `clip` unless
/// `clip_behavior` is [`Clip::None`]. Paints nothing without a child, as
/// Flutter's clip objects do.
fn paint_clipped(
    ctx: &mut PaintCtx<'_>,
    offset: Offset,
    clip_behavior: Clip,
    clip: impl FnOnce(&mut Canvas, Rect),
) {
    if ctx.child().is_none() {
        return;
    }
    if !clip_behavior.clips() {
        ctx.paint_children(offset);
        return;
    }
    let rect = Rect::from_origin_size(offset, ctx.size());
    ctx.canvas().save();
    clip(ctx.canvas(), rect);
    ctx.paint_children(offset);
    ctx.canvas().restore();
}

/// The default hit test, after rejecting positions outside the clip shape.
fn hit_test_clipped(ctx: &mut HitTestCtx<'_>, position: Offset, inside_clip: bool) -> bool {
    if !inside_clip || !ctx.size().contains(position) {
        return false;
    }
    let hit = ctx.hit_test_children(position);
    if hit {
        ctx.add_self(position);
    }
    hit
}

/// The approximate paint clip of a clip object filling a box of `size`:
/// the box, unless `clip_behavior` does not clip. Flutter's
/// `describeApproximatePaintClip` with the default clippers.
fn box_clip(clip_behavior: Clip, size: Size) -> Option<Rect> {
    clip_behavior
        .clips()
        .then(|| Rect::from_origin_size(Offset::ZERO, size))
}

/// Clips its child to its own rectangle, like Flutter's `RenderClipRect`.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one. Transparent to hit testing itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderClipRect {
    /// Whether to clip. Flutter's default for `ClipRect` is
    /// [`Clip::HardEdge`].
    pub clip_behavior: Clip,
}

impl RenderClipRect {
    /// Creates a rectangular clip.
    pub const fn new(clip_behavior: Clip) -> Self {
        Self { clip_behavior }
    }
}

impl Default for RenderClipRect {
    fn default() -> Self {
        Self::new(Clip::HardEdge)
    }
}

impl RenderObject for RenderClipRect {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_clipped(ctx, offset, self.clip_behavior, Canvas::clip_rect);
    }

    fn paint_clip(&self, size: Size) -> Option<Rect> {
        box_clip(self.clip_behavior, size)
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        // The clip is the box itself, so the size check is the clip check.
        hit_test_clipped(ctx, position, true)
    }
}

/// Clips its child to its own rectangle with rounded corners, like Flutter's
/// `RenderClipRRect`.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one. Positions in the cut-off corners
/// do not hit the child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderClipRRect {
    /// The corner radii.
    pub border_radius: BorderRadius,
    /// Whether to clip. Flutter's default for `ClipRRect` is
    /// [`Clip::AntiAlias`].
    pub clip_behavior: Clip,
}

impl RenderClipRRect {
    /// Creates a rounded rectangle clip.
    pub const fn new(border_radius: BorderRadius, clip_behavior: Clip) -> Self {
        Self {
            border_radius,
            clip_behavior,
        }
    }
}

impl RenderObject for RenderClipRRect {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let radius = self.border_radius;
        paint_clipped(ctx, offset, self.clip_behavior, |canvas, rect| {
            canvas.clip_rrect(radius.to_rrect(rect));
        });
    }

    fn paint_clip(&self, size: Size) -> Option<Rect> {
        box_clip(self.clip_behavior, size)
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let rrect = self
            .border_radius
            .to_rrect(Rect::from_origin_size(Offset::ZERO, ctx.size()));
        hit_test_clipped(ctx, position, rrect.contains(position))
    }
}

/// Clips its child to the ellipse inscribed in its own rectangle, like
/// Flutter's `RenderClipOval`.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one. Positions outside the ellipse do
/// not hit the child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderClipOval {
    /// Whether to clip. Flutter's default for `ClipOval` is
    /// [`Clip::AntiAlias`].
    pub clip_behavior: Clip,
}

impl RenderClipOval {
    /// Creates an oval clip.
    pub const fn new(clip_behavior: Clip) -> Self {
        Self { clip_behavior }
    }
}

impl Default for RenderClipOval {
    fn default() -> Self {
        Self::new(Clip::AntiAlias)
    }
}

impl RenderObject for RenderClipOval {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_clipped(ctx, offset, self.clip_behavior, |canvas, rect| {
            let mut oval = Path::new();
            oval.add_oval(rect);
            canvas.clip_path(&oval);
        });
    }

    fn paint_clip(&self, size: Size) -> Option<Rect> {
        box_clip(self.clip_behavior, size)
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        // Flutter's test: the position, relative to the center and divided
        // by the box size, must lie in the circle of radius 0.5.
        let size = ctx.size();
        let center = size.center();
        let relative = Offset::new(
            (position.dx - center.dx) / size.width,
            (position.dy - center.dy) / size.height,
        );
        hit_test_clipped(ctx, position, relative.distance_squared() <= 0.25)
    }
}

/// Builds the clip path of a [`RenderClipPath`] for a box of the given size,
/// with the box's origin at (0, 0).
pub type PathClipper = Box<dyn Fn(Size) -> Path>;

/// Clips its child to a path, like Flutter's `RenderClipPath`.
///
/// The path comes from `clipper`, which plays the part of Flutter's
/// `CustomClipper<Path>.getClip`: it gets the box size and returns the path
/// in the box's own coordinates. It is called on every paint and hit test.
///
/// Sizes itself to its child, laid out with the incoming constraints, or to
/// the smallest allowed size without one.
///
/// Hit testing rejects positions outside the path, under the path's fill
/// type, with [`Path::contains`], as Flutter does.
pub struct RenderClipPath {
    /// Builds the clip path for a box size.
    pub clipper: PathClipper,
    /// Whether to clip. Flutter's default for `ClipPath` is
    /// [`Clip::AntiAlias`].
    pub clip_behavior: Clip,
}

impl RenderClipPath {
    /// Creates a path clip.
    pub fn new(clipper: impl Fn(Size) -> Path + 'static, clip_behavior: Clip) -> Self {
        Self {
            clipper: Box::new(clipper),
            clip_behavior,
        }
    }
}

impl fmt::Debug for RenderClipPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderClipPath")
            .field("clipper", &"<fn>")
            .field("clip_behavior", &self.clip_behavior)
            .finish()
    }
}

/// `path` moved by `offset`.
fn shift_path(path: &Path, offset: Offset) -> Path {
    if offset == Offset::ZERO {
        return path.clone();
    }
    let mut shifted = Path::new();
    shifted.set_fill_type(path.fill_type());
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => shifted.move_to(p + offset),
            PathEl::LineTo(p) => shifted.line_to(p + offset),
            PathEl::QuadTo(c, p) => shifted.quad_to(c + offset, p + offset),
            PathEl::CubicTo(c1, c2, p) => shifted.cubic_to(c1 + offset, c2 + offset, p + offset),
            PathEl::Close => shifted.close(),
        };
    }
    shifted
}

impl RenderObject for RenderClipPath {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_clipped(ctx, offset, self.clip_behavior, |canvas, rect| {
            let path = (self.clipper)(rect.size());
            canvas.clip_path(&shift_path(&path, offset));
        });
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let path = (self.clipper)(ctx.size());
        let inside = path.contains(position);
        hit_test_clipped(ctx, position, inside)
    }

    /// The path's bounds: everything painted is inside the path. Flutter
    /// uses the box here; the bounds are tighter and still conservative.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        if !self.clip_behavior.clips() {
            return None;
        }
        let path = (self.clipper)(size);
        Some(if path.is_empty() {
            Rect::ZERO
        } else {
            path.bounds()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Probe, counter, fill};
    use crate::{RenderId, RenderPadding, RenderTree};
    use molt_core::{Color, EdgeInsets, Radius};
    use molt_paint::{DrawOp, PathFillType};

    const TIGHT_40: BoxConstraints = BoxConstraints::tight(Size::new(40.0, 40.0));

    /// `clip` with an opaque probe child, laid out tight at 40 x 40.
    fn clipped(object: impl RenderObject) -> (RenderTree, RenderId, RenderId) {
        let mut t = RenderTree::new();
        let clip = t.insert(object);
        let child = t.insert(Probe::new(Size::ZERO, Color::RED, counter()));
        t.append_child(clip, child).unwrap();
        t.layout(clip, TIGHT_40).unwrap();
        (t, clip, child)
    }

    /// Paints `object` with a child inside a padding of (5, 6), so the clip
    /// sits at a non-zero offset.
    fn paint_offset(object: impl RenderObject) -> Vec<DrawOp> {
        let mut t = RenderTree::new();
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(5.0, 6.0, 0.0, 0.0)));
        let clip = t.insert(object);
        let child = t.insert(Probe::new(Size::ZERO, Color::RED, counter()));
        t.append_child(pad, clip).unwrap();
        t.append_child(clip, child).unwrap();
        t.layout(pad, BoxConstraints::tight(Size::new(45.0, 46.0)))
            .unwrap();
        t.paint(pad).unwrap().ops().to_vec()
    }

    fn child_fill() -> DrawOp {
        fill(Rect::from_ltwh(5.0, 6.0, 40.0, 40.0), Color::RED)
    }

    fn triangle(size: Size) -> Path {
        let mut p = Path::new();
        p.move_to(Offset::new(size.width / 2.0, 0.0))
            .line_to(Offset::new(size.width, size.height))
            .line_to(Offset::new(0.0, size.height))
            .close();
        p
    }

    #[test]
    fn layout_passes_through() {
        let mut t = RenderTree::new();
        let objects: [Box<dyn RenderObject>; 4] = [
            Box::new(RenderClipRect::default()),
            Box::new(RenderClipRRect::new(BorderRadius::circular(3.0), Clip::AntiAlias)),
            Box::new(RenderClipOval::default()),
            Box::new(RenderClipPath::new(triangle, Clip::AntiAlias)),
        ];
        let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
        for object in objects {
            let clip = t.insert_boxed(object);
            let child = t.insert(Probe::new(Size::new(30.0, 20.0), Color::RED, counter()));
            t.append_child(clip, child).unwrap();
            assert_eq!(t.layout(clip, loose), Ok(Size::new(30.0, 20.0)));
            assert_eq!(t.constraints(child), Some(loose));
            assert_eq!(t.offset(child), Some(Offset::ZERO));
            t.detach(child).unwrap();
            assert_eq!(
                t.layout(clip, BoxConstraints::new(5.0, 50.0, 7.0, 50.0)),
                Ok(Size::new(5.0, 7.0))
            );
        }
    }

    #[test]
    fn clip_rect_paint() {
        let rect = Rect::from_ltwh(5.0, 6.0, 40.0, 40.0);
        assert_eq!(
            paint_offset(RenderClipRect::default()),
            [
                DrawOp::Save,
                DrawOp::ClipRect(rect),
                child_fill(),
                DrawOp::Restore
            ]
        );
        assert_eq!(
            paint_offset(RenderClipRect::new(Clip::AntiAlias)),
            [
                DrawOp::Save,
                DrawOp::ClipRect(rect),
                child_fill(),
                DrawOp::Restore
            ]
        );
        assert_eq!(paint_offset(RenderClipRect::new(Clip::None)), [child_fill()]);
    }

    #[test]
    fn clip_rrect_paint() {
        let radius = BorderRadius::all(Radius::elliptical(4.0, 2.0));
        let rrect = radius.to_rrect(Rect::from_ltwh(5.0, 6.0, 40.0, 40.0));
        assert_eq!(
            paint_offset(RenderClipRRect::new(radius, Clip::AntiAlias)),
            [
                DrawOp::Save,
                DrawOp::ClipRRect(rrect),
                child_fill(),
                DrawOp::Restore
            ]
        );
        assert_eq!(
            paint_offset(RenderClipRRect::new(radius, Clip::None)),
            [child_fill()]
        );
    }

    #[test]
    fn clip_oval_paint() {
        let mut oval = Path::new();
        oval.add_oval(Rect::from_ltwh(5.0, 6.0, 40.0, 40.0));
        assert_eq!(
            paint_offset(RenderClipOval::default()),
            [
                DrawOp::Save,
                DrawOp::ClipPath(oval),
                child_fill(),
                DrawOp::Restore
            ]
        );
        assert_eq!(paint_offset(RenderClipOval::new(Clip::None)), [child_fill()]);
    }

    #[test]
    fn clip_path_paint_shifts_the_path_to_the_offset() {
        let mut expected = Path::new();
        expected
            .move_to(Offset::new(25.0, 6.0))
            .line_to(Offset::new(45.0, 46.0))
            .line_to(Offset::new(5.0, 46.0))
            .close();
        assert_eq!(
            paint_offset(RenderClipPath::new(triangle, Clip::HardEdge)),
            [
                DrawOp::Save,
                DrawOp::ClipPath(expected),
                child_fill(),
                DrawOp::Restore
            ]
        );
        assert_eq!(
            paint_offset(RenderClipPath::new(triangle, Clip::None)),
            [child_fill()]
        );

        // Curves move too.
        let mut curve = Path::new();
        curve
            .move_to(Offset::ZERO)
            .quad_to(Offset::new(1.0, 2.0), Offset::new(3.0, 4.0))
            .cubic_to(
                Offset::new(5.0, 6.0),
                Offset::new(7.0, 8.0),
                Offset::new(9.0, 10.0),
            );
        let mut moved = Path::new();
        moved
            .move_to(Offset::new(1.0, 1.0))
            .quad_to(Offset::new(2.0, 3.0), Offset::new(4.0, 5.0))
            .cubic_to(
                Offset::new(6.0, 7.0),
                Offset::new(8.0, 9.0),
                Offset::new(10.0, 11.0),
            );
        assert_eq!(shift_path(&curve, Offset::new(1.0, 1.0)), moved);
        assert_eq!(shift_path(&curve, Offset::ZERO), curve);

        // The fill type moves with the path.
        curve.set_fill_type(PathFillType::EvenOdd);
        assert_eq!(
            shift_path(&curve, Offset::new(1.0, 1.0)).fill_type(),
            PathFillType::EvenOdd
        );
    }

    #[test]
    fn nothing_is_painted_without_a_child() {
        let mut t = RenderTree::new();
        let clip = t.insert(RenderClipRect::default());
        t.layout(clip, TIGHT_40).unwrap();
        assert!(t.paint(clip).unwrap().is_empty());
    }

    #[test]
    fn clip_rect_hit_test() {
        let (t, clip, child) = clipped(RenderClipRect::default());
        assert_eq!(t.hit_test(clip, Offset::new(0.0, 0.0)).path(), [child, clip]);
        assert_eq!(t.hit_test(clip, Offset::new(39.9, 39.9)).path(), [child, clip]);
        assert!(t.hit_test(clip, Offset::new(40.0, 10.0)).is_empty());
        assert!(t.hit_test(clip, Offset::new(-1.0, 10.0)).is_empty());

        // Childless, it is transparent.
        let mut t = RenderTree::new();
        let lone = t.insert(RenderClipRect::default());
        t.layout(lone, TIGHT_40).unwrap();
        assert!(t.hit_test(lone, Offset::new(1.0, 1.0)).is_empty());
    }

    #[test]
    fn clip_rrect_hit_test() {
        let (t, clip, child) = clipped(RenderClipRRect::new(
            BorderRadius::circular(10.0),
            Clip::AntiAlias,
        ));
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 20.0)).path(), [child, clip]);
        assert_eq!(t.hit_test(clip, Offset::new(10.0, 0.5)).path(), [child, clip]);
        assert!(
            t.hit_test(clip, Offset::new(1.0, 1.0)).is_empty(),
            "top-left corner"
        );
        assert!(
            t.hit_test(clip, Offset::new(39.0, 39.0)).is_empty(),
            "bottom-right corner"
        );
        assert!(t.hit_test(clip, Offset::new(50.0, 20.0)).is_empty());
        // The shape is checked even with no clipping, as in Flutter.
        let (t, clip, _) = clipped(RenderClipRRect::new(BorderRadius::circular(10.0), Clip::None));
        assert!(t.hit_test(clip, Offset::new(1.0, 1.0)).is_empty());
    }

    #[test]
    fn clip_oval_hit_test() {
        let mut t = RenderTree::new();
        let clip = t.insert(RenderClipOval::default());
        let child = t.insert(Probe::new(Size::ZERO, Color::RED, counter()));
        t.append_child(clip, child).unwrap();
        t.layout(clip, BoxConstraints::tight(Size::new(40.0, 20.0)))
            .unwrap();
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 10.0)).path(), [child, clip]);
        assert_eq!(t.hit_test(clip, Offset::new(1.0, 10.0)).path(), [child, clip]);
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 0.5)).path(), [child, clip]);
        assert!(t.hit_test(clip, Offset::new(3.0, 3.0)).is_empty(), "corner");
        // (34, 17) is ((14/40)^2 + (7/20)^2) = 0.245 inside, (36, 17) is outside.
        assert_eq!(t.hit_test(clip, Offset::new(34.0, 17.0)).path(), [child, clip]);
        assert!(t.hit_test(clip, Offset::new(36.0, 17.0)).is_empty());
        assert!(t.hit_test(clip, Offset::new(41.0, 10.0)).is_empty());
    }

    #[test]
    fn clip_path_hit_test_is_exact() {
        // A small square in the middle of the box.
        let square = |size: Size| {
            let mut p = Path::new();
            p.add_rect(Rect::from_center(size.center(), 20.0, 20.0));
            p
        };
        let (t, clip, child) = clipped(RenderClipPath::new(square, Clip::AntiAlias));
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 20.0)).path(), [child, clip]);
        assert_eq!(t.hit_test(clip, Offset::new(11.0, 11.0)).path(), [child, clip]);
        assert!(t.hit_test(clip, Offset::new(5.0, 20.0)).is_empty());
        assert!(t.hit_test(clip, Offset::new(20.0, 35.0)).is_empty());

        // A point inside the triangle's bounds but outside the triangle
        // misses; one inside hits.
        let (t, clip, child) = clipped(RenderClipPath::new(triangle, Clip::AntiAlias));
        assert!(t.hit_test(clip, Offset::new(2.0, 2.0)).is_empty());
        assert!(t.hit_test(clip, Offset::new(38.0, 30.0)).is_empty());
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 30.0)).path(), [child, clip]);
        assert_eq!(t.hit_test(clip, Offset::new(10.0, 38.0)).path(), [child, clip]);

        // An empty path hits nothing.
        let (t, clip, _) = clipped(RenderClipPath::new(|_| Path::new(), Clip::AntiAlias));
        assert!(t.hit_test(clip, Offset::new(20.0, 20.0)).is_empty());
    }

    #[test]
    fn clip_path_hit_test_follows_curves_and_fill_type() {
        // An oval path: the corner of its bounds is outside.
        let oval = |size: Size| {
            let mut p = Path::new();
            p.add_oval(Rect::from_origin_size(Offset::ZERO, size));
            p
        };
        let (t, clip, child) = clipped(RenderClipPath::new(oval, Clip::AntiAlias));
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 1.0)).path(), [child, clip]);
        assert!(t.hit_test(clip, Offset::new(3.0, 3.0)).is_empty());

        // Two nested squares wound the same way: filled under non-zero, a
        // hole under even-odd.
        let nested = |fill: PathFillType| {
            move |size: Size| {
                let mut p = Path::new();
                p.add_rect(Rect::from_origin_size(Offset::ZERO, size));
                p.add_rect(Rect::from_center(size.center(), 10.0, 10.0));
                p.set_fill_type(fill);
                p
            }
        };
        let (t, clip, child) = clipped(RenderClipPath::new(
            nested(PathFillType::NonZero),
            Clip::AntiAlias,
        ));
        assert_eq!(t.hit_test(clip, Offset::new(20.0, 20.0)).path(), [child, clip]);
        let (t, clip, child) = clipped(RenderClipPath::new(
            nested(PathFillType::EvenOdd),
            Clip::AntiAlias,
        ));
        assert!(t.hit_test(clip, Offset::new(20.0, 20.0)).is_empty());
        assert_eq!(t.hit_test(clip, Offset::new(5.0, 20.0)).path(), [child, clip]);
    }

    #[test]
    fn clips_report_semantics_paint_clips() {
        let size = Size::new(40.0, 30.0);
        let full = Some(Rect::from_ltwh(0.0, 0.0, 40.0, 30.0));
        assert_eq!(RenderClipRect::default().paint_clip(size), full);
        assert_eq!(RenderClipRect::new(Clip::None).paint_clip(size), None);
        let rrect = RenderClipRRect::new(BorderRadius::circular(3.0), Clip::AntiAlias);
        assert_eq!(rrect.paint_clip(size), full);
        assert_eq!(RenderClipOval::default().paint_clip(size), full);
        assert_eq!(RenderClipOval::new(Clip::None).paint_clip(size), None);
        let square = |_: Size| {
            let mut p = Path::new();
            p.add_rect(Rect::from_ltwh(5.0, 5.0, 10.0, 10.0));
            p
        };
        assert_eq!(
            RenderClipPath::new(square, Clip::HardEdge).paint_clip(size),
            Some(Rect::from_ltwh(5.0, 5.0, 10.0, 10.0))
        );
        assert_eq!(RenderClipPath::new(square, Clip::None).paint_clip(size), None);
        assert_eq!(
            RenderClipPath::new(|_| Path::new(), Clip::HardEdge).paint_clip(size),
            Some(Rect::ZERO)
        );
    }

    #[test]
    fn clip_path_debug_names_the_fields() {
        let clip = RenderClipPath::new(triangle, Clip::HardEdge);
        assert_eq!(
            format!("{clip:?}"),
            "RenderClipPath { clipper: \"<fn>\", clip_behavior: HardEdge }"
        );
    }
}
