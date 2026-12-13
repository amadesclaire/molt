//! [`RenderSingleChildViewport`], the render object behind
//! `SingleChildScrollView`, ported from Flutter's `_RenderSingleChildViewport`.

use molt_core::{Affine, Axis, AxisDirection, BoxConstraints, Clip, Offset, Rect, Size};

use molt_semantics::SemanticsConfiguration;

use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::viewport::{describe_scroll_semantics, grow_along};
use crate::paint::PaintCtx;
use crate::transform::TransformCtx;
use crate::tree::{Dirty, RenderId, RenderTree};

/// A box that shows one box child scrolled by `offset`, like Flutter's
/// `_RenderSingleChildViewport`.
///
/// The child is laid out unbounded along the main axis and with the
/// incoming constraints across it. The viewport sizes itself to the child,
/// constrained by its own constraints. It exposes
/// [`max_scroll_extent`](Self::max_scroll_extent), the child's overflow
/// along the main axis.
///
/// As in Flutter, changing the offset only repaints
/// ([`set_offset`](Self::set_offset) marks paint, not layout), so scroll
/// physics may overscroll. When layout does run, an offset outside
/// `[0, max_scroll_extent]` is clamped into it, and the change is exposed
/// by [`applied_correction`](Self::applied_correction).
#[derive(Clone, Debug, PartialEq)]
pub struct RenderSingleChildViewport {
    /// The direction in which the scroll offset increases. Defaults to down.
    pub axis_direction: AxisDirection,
    /// The scroll position in pixels.
    pub offset: f64,
    /// How to clip a child that overflows. Defaults to [`Clip::HardEdge`].
    pub clip_behavior: Clip,
    max_scroll_extent: f64,
    viewport_dimension: f64,
    applied_correction: f64,
}

impl Default for RenderSingleChildViewport {
    fn default() -> Self {
        Self::new(AxisDirection::Down)
    }
}

impl RenderSingleChildViewport {
    /// A viewport scrolling toward `axis_direction`, at offset zero.
    pub const fn new(axis_direction: AxisDirection) -> Self {
        Self {
            axis_direction,
            offset: 0.0,
            clip_behavior: Clip::HardEdge,
            max_scroll_extent: 0.0,
            viewport_dimension: 0.0,
            applied_correction: 0.0,
        }
    }

    /// This viewport at scroll offset `pixels`.
    pub const fn with_offset(mut self, pixels: f64) -> Self {
        self.offset = pixels;
        self
    }

    /// Sets the scroll offset of the viewport at `id` to `pixels`. Marks
    /// paint only, and moves the child to its new paint offset so its
    /// recorded position stays accurate. Returns false for a stale id or a
    /// node of another type.
    pub fn set_offset(tree: &mut RenderTree, id: RenderId, pixels: f64) -> bool {
        let mut child_offset = None;
        let updated = tree.update_with::<Self>(id, |v| {
            if v.offset == pixels {
                return Dirty::None;
            }
            v.offset = pixels;
            Dirty::Paint
        });
        if updated
            && let (Some(child), Some(size), Some(viewport)) =
                (tree.first_child(id), tree.size(id), tree.object::<Self>(id))
            && let Some(child_size) = tree.size(child)
        {
            child_offset = Some((child, viewport.paint_offset(size, child_size)));
        }
        if let Some((child, offset)) = child_offset
            && let Some(node) = tree.tree.get_mut(child)
        {
            node.offset = offset;
        }
        updated
    }

    /// How far the child extends past the viewport along the main axis,
    /// after the last layout.
    pub fn max_scroll_extent(&self) -> f64 {
        self.max_scroll_extent
    }

    /// Always zero.
    pub fn min_scroll_extent(&self) -> f64 {
        0.0
    }

    /// The viewport's extent along its main axis, after the last layout.
    pub fn viewport_dimension(&self) -> f64 {
        self.viewport_dimension
    }

    /// How much the last layout moved `offset` to bring it into range.
    pub fn applied_correction(&self) -> f64 {
        self.applied_correction
    }

    /// The child's constraints: unbounded along the main axis, the incoming
    /// ones across it.
    fn inner_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        match self.axis_direction.axis() {
            Axis::Horizontal => {
                BoxConstraints::new(0.0, f64::INFINITY, constraints.min_height, constraints.max_height)
            }
            Axis::Vertical => {
                BoxConstraints::new(constraints.min_width, constraints.max_width, 0.0, f64::INFINITY)
            }
        }
    }

    /// The child's paint offset for the current scroll offset, Flutter's
    /// `_paintOffsetForPosition`.
    fn paint_offset(&self, size: Size, child_size: Size) -> Offset {
        let position = if self.offset.is_finite() { self.offset } else { 0.0 };
        match self.axis_direction {
            AxisDirection::Up => Offset::new(0.0, position - child_size.height + size.height),
            AxisDirection::Down => Offset::new(0.0, -position),
            AxisDirection::Left => Offset::new(position - child_size.width + size.width, 0.0),
            AxisDirection::Right => Offset::new(-position, 0.0),
        }
    }
}

impl RenderObject for RenderSingleChildViewport {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let axis = self.axis_direction.axis();
        let (size, child_size) = match ctx.child() {
            Some(child) => {
                let child_size = ctx.layout_child(child, self.inner_constraints(constraints));
                (constraints.constrain(child_size), Some((child, child_size)))
            }
            None => (constraints.smallest(), None),
        };
        let fix = |v: f64| if v.is_finite() { v } else { 0.0 };
        let size = Size::new(fix(size.width), fix(size.height));
        self.viewport_dimension = size.along(axis);
        self.max_scroll_extent =
            child_size.map_or(0.0, |(_, s)| (s.along(axis) - self.viewport_dimension).max(0.0));
        self.applied_correction = 0.0;
        if !self.offset.is_finite() {
            self.applied_correction = -self.offset;
            self.offset = 0.0;
        }
        if self.offset > self.max_scroll_extent {
            self.applied_correction = self.max_scroll_extent - self.offset;
            self.offset = self.max_scroll_extent;
        } else if self.offset < 0.0 {
            self.applied_correction = -self.offset;
            self.offset = 0.0;
        }
        if let Some((child, child_size)) = child_size {
            let offset = self.paint_offset(size, child_size);
            ctx.position_child(child, offset);
        }
        size
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_width(c, height))
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_width(c, height))
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_height(c, width))
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_height(c, width))
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => {
                constraints.constrain(ctx.child_dry_layout(child, self.inner_constraints(constraints)))
            }
            None => constraints.smallest(),
        }
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(child) = ctx.child() else {
            return;
        };
        let size = ctx.size();
        let child_size = ctx.child_size(child);
        let paint_offset = self.paint_offset(size, child_size);
        let overflows = paint_offset.dx < 0.0
            || paint_offset.dy < 0.0
            || paint_offset.dx + child_size.width > size.width
            || paint_offset.dy + child_size.height > size.height;
        if overflows && self.clip_behavior.clips() {
            ctx.canvas().save();
            ctx.canvas().clip_rect(Rect::from_origin_size(offset, size));
            ctx.paint_child(child, offset + paint_offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_child(child, offset + paint_offset);
        }
    }

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        describe_scroll_semantics(
            config,
            self.axis_direction,
            self.offset,
            0.0,
            self.max_scroll_extent,
        );
    }

    /// The viewport, unless `clip_behavior` does not clip. Flutter returns
    /// it only while the child overflows; when it does not, the child is
    /// inside the viewport anyway, so the answer is the same.
    fn paint_clip(&self, size: Size) -> Option<Rect> {
        self.clip_behavior
            .clips()
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }

    /// Flutter's `_RenderSingleChildViewport.describeSemanticsClip`: the
    /// viewport grown to cover the whole child, so content scrolled out of
    /// view is kept and marked hidden.
    fn semantics_clip(&self, size: Size) -> Option<Rect> {
        let pixels = if self.offset.is_finite() { self.offset } else { 0.0 };
        let remaining = self.max_scroll_extent - pixels;
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let axis = self.axis_direction.axis();
        Some(match self.axis_direction {
            AxisDirection::Down | AxisDirection::Right => grow_along(rect, axis, pixels, remaining),
            AxisDirection::Up | AxisDirection::Left => grow_along(rect, axis, remaining, pixels),
        })
    }

    /// The child's paint offset for the current `offset`, which may be
    /// newer than the child's stored offset: [`set_offset`](Self::set_offset)
    /// only marks paint.
    fn child_paint_transform(&self, ctx: &TransformCtx<'_>, child: RenderId) -> Affine {
        Affine::translate(self.paint_offset(ctx.size(), ctx.child_size(child)))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let size = ctx.size();
        if !size.contains(position) {
            return false;
        }
        let Some(child) = ctx.children().next() else {
            return false;
        };
        let paint_offset = self.paint_offset(size, ctx.child_size(child));
        let hit = ctx.hit_test_child(child, position - paint_offset);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}
