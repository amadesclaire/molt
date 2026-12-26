//! Touch target padding. Flutter's private `_InputPadding` and
//! `_RenderInputPadding`.

use molt_core::{BoxConstraints, Offset, Size};
use molt_render::{BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderObject, TextBaseline};
use molt_widgets::{BuildCx, Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};

/// Grows to at least `min_size`, centers its child, and sends taps that
/// land in the extra space to the child's center, so a 40 px button still
/// has a 48 px touch target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderInputPadding {
    /// The smallest size.
    pub min_size: Size,
    /// Whether a tap in the extra space keeps its horizontal position and
    /// is only moved to the child's vertical middle (Flutter's segmented
    /// button `tapTargetVerticalPadding`), rather than to its center.
    pub keep_horizontal: bool,
}

impl RenderObject for RenderInputPadding {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.constrain(Size::ZERO);
        };
        let child_size = ctx.layout_child(child, constraints);
        let size = constraints.constrain(Size::new(
            child_size.width.max(self.min_size.width),
            child_size.height.max(self.min_size.height),
        ));
        let offset = Offset::new(
            ((size.width - child_size.width) / 2.0).round(),
            ((size.height - child_size.height) / 2.0).round(),
        );
        ctx.position_child(child, offset);
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if let Some(child) = ctx.child() {
            let child_offset = ctx.child_offset(child);
            ctx.paint_child(child, offset + child_offset);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let size = ctx.size();
        if !(position.dx >= 0.0
            && position.dy >= 0.0
            && position.dx < size.width
            && position.dy < size.height)
        {
            return false;
        }
        let Some(child) = ctx.children().next() else {
            return false;
        };
        if ctx.hit_test_child(child, position - ctx.child_offset(child)) {
            return true;
        }
        // Redirect to the child's center, as Flutter does.
        let child_size = ctx.child_size(child);
        let mut target = child_size.center();
        if self.keep_horizontal {
            let local = position - ctx.child_offset(child);
            if local.dx < 0.0 || local.dx >= child_size.width {
                return false;
            }
            target.dx = local.dx;
        }
        ctx.hit_test_child(child, target)
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_width(c, height))
            .max(self.min_size.width)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_width(c, height))
            .max(self.min_size.width)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_height(c, width))
            .max(self.min_size.height)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_height(c, width))
            .max(self.min_size.height)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let child = ctx
            .child()
            .map_or(Size::ZERO, |c| ctx.child_dry_layout(c, constraints));
        constraints.constrain(Size::new(
            child.width.max(self.min_size.width),
            child.height.max(self.min_size.height),
        ))
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let child = ctx.child()?;
        Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
    }

    fn debug_name(&self) -> &'static str {
        "RenderInputPadding"
    }
}

/// The widget for [`RenderInputPadding`].
#[derive(Clone, Debug)]
pub struct InputPadding {
    /// The smallest size.
    pub min_size: Size,
    /// See [`RenderInputPadding::keep_horizontal`].
    pub keep_horizontal: bool,
    /// The child.
    pub child: Widget,
}

impl InputPadding {
    /// Pads `child` to at least `min_size`.
    pub fn new<M>(min_size: Size, child: impl IntoWidget<M>) -> Self {
        Self {
            min_size,
            keep_horizontal: false,
            child: child.into_widget(),
        }
    }

    /// Sends taps in the extra space straight up or down into the child,
    /// keeping their horizontal position.
    #[must_use]
    pub fn keep_horizontal(mut self, keep: bool) -> Self {
        self.keep_horizontal = keep;
        self
    }
}

impl RenderObjectWidget for InputPadding {
    type Render = RenderInputPadding;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderInputPadding {
        RenderInputPadding {
            min_size: self.min_size,
            keep_horizontal: self.keep_horizontal,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderInputPadding>) {
        let min = self.min_size;
        render.layout_if(|r| r.min_size != min, |r| r.min_size = min);
        let keep = self.keep_horizontal;
        render.paint_if(|r| r.keep_horizontal != keep, |r| r.keep_horizontal = keep);
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}
