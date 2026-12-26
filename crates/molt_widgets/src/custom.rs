//! Widgets whose render objects `molt_render` does not have yet, with those
//! render objects: [`CustomPaint`], [`Baseline`], [`UnconstrainedBox`],
//! [`CustomSingleChildLayout`], [`CustomMultiChildLayout`] with
//! [`LayoutId`], and [`PhysicalModel`]. Plus [`Visibility`], composed from
//! existing widgets.
//!
//! The render objects live here for now and follow `molt_render`'s
//! conventions, so they can move there unchanged.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use molt_core::{Alignment, Axis, BorderRadius, BoxConstraints, Clip, Color, Offset, Rect, Size};
use molt_paint::{BoxShape, Canvas, Paint, Path};
use molt_render::{
    BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, TextBaseline,
};

use crate::basic::{Opacity, SizedBox};
use crate::context::BuildCx;
use crate::extra::{IgnorePointer, Offstage};
use crate::widget::{
    Children, IntoWidget, ParentDataWidget, RenderMut, RenderObjectWidget, StatelessWidget, Widget,
};

/// Intrinsic sizes, dry layout and baseline that forward to the single child
/// (or report zero, `constraints.smallest()` and none without one), like
/// Flutter's `RenderProxyBox`.
macro_rules! proxy_intrinsics {
    () => {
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
                Some(child) => ctx.child_dry_layout(child, constraints),
                None => constraints.smallest(),
            }
        }

        fn compute_distance_to_actual_baseline(
            &self,
            ctx: &BaselineCtx<'_>,
            baseline: TextBaseline,
        ) -> Option<f64> {
            let child = ctx.child()?;
            Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
        }
    };
}

/// Lays the single child out with `constraints` at the origin and takes its
/// size, or `constraints.smallest()` without one.
fn proxy_layout(ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
    match ctx.child() {
        Some(child) => {
            let size = ctx.layout_child(child, constraints);
            ctx.position_child(child, Offset::ZERO);
            size
        }
        None => constraints.smallest(),
    }
}

// ---------------------------------------------------------------------------
// CustomPaint.

/// Paints into a canvas for a [`CustomPaint`]. Flutter's `CustomPainter`.
pub trait CustomPainter: fmt::Debug + 'static {
    /// Paints into `canvas`, whose origin is the top left of the box, for a
    /// box of `size`.
    fn paint(&self, canvas: &mut Canvas, size: Size);

    /// Whether this painter paints differently from `old`, the painter it
    /// replaces. When false the render object keeps `old` and does not
    /// repaint.
    fn should_repaint(&self, old: &Self) -> bool;

    /// Whether `position` (local coordinates) hits the painting. `None`
    /// takes the default: a background painter is hit everywhere in the
    /// box, a foreground painter nowhere.
    fn hit_test(&self, _position: Offset) -> Option<bool> {
        None
    }
}

/// Paints with a [`CustomPainter`] behind and/or in front of its child.
/// Flutter's `RenderCustomPaint`.
///
/// Sized by its child, or by `preferred_size` constrained without one.
#[derive(Debug)]
pub struct RenderCustomPaint<P> {
    /// Paints behind the child.
    pub painter: Option<Rc<P>>,
    /// Paints in front of the child.
    pub foreground_painter: Option<Rc<P>>,
    /// The size to take without a child.
    pub preferred_size: Size,
}

impl<P: CustomPainter> RenderCustomPaint<P> {
    fn paint_with(painter: &P, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let size = ctx.size();
        let canvas = ctx.canvas();
        canvas.save();
        canvas.translate(offset.dx, offset.dy);
        painter.paint(canvas, size);
        canvas.restore();
    }
}

impl<P: CustomPainter> RenderObject for RenderCustomPaint<P> {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(_) => proxy_layout(ctx, constraints),
            None => constraints.constrain(self.preferred_size),
        }
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if let Some(painter) = &self.painter {
            Self::paint_with(painter, ctx, offset);
        }
        ctx.paint_children(offset);
        if let Some(painter) = &self.foreground_painter {
            Self::paint_with(painter, ctx, offset);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let foreground = self
            .foreground_painter
            .as_ref()
            .is_some_and(|p| p.hit_test(position).unwrap_or(false));
        let hit = foreground || ctx.hit_test_children(position) || self.hit_test_self(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    fn hit_test_self(&self, position: Offset) -> bool {
        self.painter
            .as_ref()
            .is_some_and(|p| p.hit_test(position).unwrap_or(true))
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child().map_or(self.preferred_size.width, |c| {
            ctx.child_min_intrinsic_width(c, height)
        })
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child().map_or(self.preferred_size.width, |c| {
            ctx.child_max_intrinsic_width(c, height)
        })
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child().map_or(self.preferred_size.height, |c| {
            ctx.child_min_intrinsic_height(c, width)
        })
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child().map_or(self.preferred_size.height, |c| {
            ctx.child_max_intrinsic_height(c, width)
        })
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => ctx.child_dry_layout(child, constraints),
            None => constraints.constrain(self.preferred_size),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let child = ctx.child()?;
        Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
    }
}

/// Paints with a [`CustomPainter`] behind (`painter`) and/or in front of
/// (`foreground_painter`) its child. Flutter's `CustomPaint`.
///
/// A new painter repaints only when its
/// [`should_repaint`](CustomPainter::should_repaint) says so against the
/// current one. Otherwise the render object keeps the current painter
/// (Flutter swaps it in silently; the render tree here offers no change
/// without a dirty flag).
#[derive(Debug)]
pub struct CustomPaint<P> {
    /// Paints behind the child.
    pub painter: Option<Rc<P>>,
    /// Paints in front of the child.
    pub foreground_painter: Option<Rc<P>>,
    /// The size to take without a child.
    pub size: Size,
    /// The child.
    pub child: Option<Widget>,
}

impl<P> Clone for CustomPaint<P> {
    fn clone(&self) -> Self {
        Self {
            painter: self.painter.clone(),
            foreground_painter: self.foreground_painter.clone(),
            size: self.size,
            child: self.child.clone(),
        }
    }
}

impl<P: CustomPainter> CustomPaint<P> {
    /// Paints with `painter` behind the child, zero sized without a child.
    pub fn new(painter: P) -> Self {
        Self {
            painter: Some(Rc::new(painter)),
            foreground_painter: None,
            size: Size::ZERO,
            child: None,
        }
    }

    /// Paints with `painter` in front of the child.
    pub fn foreground(painter: P) -> Self {
        Self {
            painter: None,
            foreground_painter: Some(Rc::new(painter)),
            size: Size::ZERO,
            child: None,
        }
    }

    /// Sets the size taken without a child.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

/// Whether `new` must replace `old`: one is missing and the other is not, or
/// the new painter asks to repaint.
fn painter_changed<P: CustomPainter>(old: Option<&Rc<P>>, new: Option<&Rc<P>>) -> bool {
    match (old, new) {
        (None, None) => false,
        (Some(old), Some(new)) => !Rc::ptr_eq(old, new) && new.should_repaint(old),
        _ => true,
    }
}

impl<P: CustomPainter> RenderObjectWidget for CustomPaint<P> {
    type Render = RenderCustomPaint<P>;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderCustomPaint<P> {
        RenderCustomPaint {
            painter: self.painter.clone(),
            foreground_painter: self.foreground_painter.clone(),
            preferred_size: self.size,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderCustomPaint<P>>) {
        render.layout_if(
            |r| r.preferred_size != self.size,
            |r| r.preferred_size = self.size,
        );
        render.paint_if(
            |r| painter_changed(r.painter.as_ref(), self.painter.as_ref()),
            |r| r.painter.clone_from(&self.painter),
        );
        render.paint_if(
            |r| painter_changed(r.foreground_painter.as_ref(), self.foreground_painter.as_ref()),
            |r| r.foreground_painter.clone_from(&self.foreground_painter),
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// Baseline.

/// Positions its child so the child's baseline sits `baseline` below its
/// own top. Flutter's `RenderBaseline`.
///
/// The child is laid out with loosened constraints. A child without that
/// baseline is treated as having it at its bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderBaseline {
    /// Distance from the top to the child's baseline.
    pub baseline: f64,
    /// Which baseline to align.
    pub baseline_type: TextBaseline,
}

impl RenderObject for RenderBaseline {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let child_size = ctx.layout_child(child, constraints.loosen());
        let child_baseline = ctx
            .child_baseline(child, self.baseline_type)
            .unwrap_or(child_size.height);
        let top = self.baseline - child_baseline;
        ctx.position_child(child, Offset::new(0.0, top));
        constraints.constrain(Size::new(child_size.width, top + child_size.height))
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let child = ctx.child()?;
        Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
    }
}

/// Positions its child by the child's baseline. Flutter's `Baseline`.
#[derive(Clone, Debug)]
pub struct Baseline {
    /// Distance from the top to the child's baseline.
    pub baseline: f64,
    /// Which baseline to align.
    pub baseline_type: TextBaseline,
    /// The child.
    pub child: Option<Widget>,
}

impl Baseline {
    /// A baseline box with no child yet.
    pub fn new(baseline: f64, baseline_type: TextBaseline) -> Self {
        Self {
            baseline,
            baseline_type,
            child: None,
        }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl RenderObjectWidget for Baseline {
    type Render = RenderBaseline;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderBaseline {
        RenderBaseline {
            baseline: self.baseline,
            baseline_type: self.baseline_type,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderBaseline>) {
        render.layout_if(
            |r| r.baseline != self.baseline || r.baseline_type != self.baseline_type,
            |r| {
                r.baseline = self.baseline;
                r.baseline_type = self.baseline_type;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// UnconstrainedBox.

/// Lays its child out without constraints (or only along
/// `constrained_axis`), then sizes itself to the child within its own
/// constraints and aligns the child, clipping any overflow. Flutter's
/// `RenderConstraintsTransformBox` as configured by `UnconstrainedBox`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderUnconstrainedBox {
    /// Where the child goes.
    pub alignment: Alignment,
    /// The axis that keeps the incoming constraints, if any.
    pub constrained_axis: Option<Axis>,
    /// How overflow is clipped.
    pub clip_behavior: Clip,
}

impl RenderUnconstrainedBox {
    fn child_constraints(&self, constraints: BoxConstraints) -> BoxConstraints {
        match self.constrained_axis {
            None => BoxConstraints::UNBOUNDED,
            Some(Axis::Horizontal) => {
                BoxConstraints::new(constraints.min_width, constraints.max_width, 0.0, f64::INFINITY)
            }
            Some(Axis::Vertical) => {
                BoxConstraints::new(0.0, f64::INFINITY, constraints.min_height, constraints.max_height)
            }
        }
    }

    fn overflows(size: Size, child: Size) -> bool {
        child.width > size.width || child.height > size.height
    }
}

impl RenderObject for RenderUnconstrainedBox {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let child_size = ctx.layout_child(child, self.child_constraints(constraints));
        let size = constraints.constrain(child_size);
        let free = Offset::new(size.width - child_size.width, size.height - child_size.height);
        ctx.position_child(child, self.alignment.along_offset(free));
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(child) = ctx.child() else {
            return;
        };
        let size = ctx.size();
        if self.clip_behavior.clips() && Self::overflows(size, ctx.child_size(child)) {
            let canvas = ctx.canvas();
            canvas.save();
            canvas.clip_rect(Rect::from_origin_size(offset, size));
            ctx.paint_children(offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_children(offset);
        }
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => {
                constraints.constrain(ctx.child_dry_layout(child, self.child_constraints(constraints)))
            }
            None => constraints.smallest(),
        }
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

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let child = ctx.child()?;
        Some(ctx.child_baseline(child, baseline)? + ctx.child_offset(child).dy)
    }
}

/// Lets its child take its natural size, then fits itself to it within its
/// own constraints. Flutter's `UnconstrainedBox`.
#[derive(Clone, Debug)]
pub struct UnconstrainedBox {
    /// Where the child goes.
    pub alignment: Alignment,
    /// The axis that keeps the incoming constraints, if any.
    pub constrained_axis: Option<Axis>,
    /// How overflow is clipped.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl UnconstrainedBox {
    /// A centered, unclipped unconstrained box with no child yet.
    pub fn new() -> Self {
        Self {
            alignment: Alignment::CENTER,
            constrained_axis: None,
            clip_behavior: Clip::None,
            child: None,
        }
    }

    /// Keeps the incoming constraints along `axis`.
    pub fn constrained_axis(mut self, axis: Axis) -> Self {
        self.constrained_axis = Some(axis);
        self
    }

    /// Sets the alignment.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl Default for UnconstrainedBox {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderObjectWidget for UnconstrainedBox {
    type Render = RenderUnconstrainedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderUnconstrainedBox {
        RenderUnconstrainedBox {
            alignment: self.alignment,
            constrained_axis: self.constrained_axis,
            clip_behavior: self.clip_behavior,
        }
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderUnconstrainedBox>,
    ) {
        render.layout_if(
            |r| r.alignment != self.alignment || r.constrained_axis != self.constrained_axis,
            |r| {
                r.alignment = self.alignment;
                r.constrained_axis = self.constrained_axis;
            },
        );
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// CustomSingleChildLayout.

/// Decides the size of a [`CustomSingleChildLayout`] and the constraints and
/// position of its child. Flutter's `SingleChildLayoutDelegate`.
pub trait SingleChildLayoutDelegate: fmt::Debug + 'static {
    /// The size of the box for `constraints` (constrained afterwards). The
    /// default is the biggest allowed size.
    fn get_size(&self, constraints: BoxConstraints) -> Size {
        constraints.biggest()
    }

    /// The constraints for the child, given the box's incoming constraints.
    /// The default passes them through.
    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        constraints
    }

    /// Where the child goes, given the box's size and the child's. The
    /// default is the top left corner.
    fn get_position_for_child(&self, _size: Size, _child_size: Size) -> Offset {
        Offset::ZERO
    }

    /// Whether this delegate lays out differently from `old`, the delegate
    /// it replaces.
    fn should_relayout(&self, old: &Self) -> bool;
}

/// Lays out one child through a [`SingleChildLayoutDelegate`]. Flutter's
/// `RenderCustomSingleChildLayoutBox`.
#[derive(Debug)]
pub struct RenderCustomSingleChildLayout<D> {
    /// The delegate.
    pub delegate: Rc<D>,
}

impl<D: SingleChildLayoutDelegate> RenderObject for RenderCustomSingleChildLayout<D> {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let size = constraints.constrain(self.delegate.get_size(constraints));
        if let Some(child) = ctx.child() {
            let child_constraints = self.delegate.get_constraints_for_child(constraints).normalize();
            let child_size = ctx.layout_child(child, child_constraints);
            let position = self.delegate.get_position_for_child(size, child_size);
            ctx.position_child(child, position);
        }
        size
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.constrain(self.delegate.get_size(constraints))
    }
}

/// Lays out its child with a [`SingleChildLayoutDelegate`]. Flutter's
/// `CustomSingleChildLayout`.
#[derive(Debug)]
pub struct CustomSingleChildLayout<D> {
    /// The delegate.
    pub delegate: Rc<D>,
    /// The child.
    pub child: Option<Widget>,
}

impl<D> Clone for CustomSingleChildLayout<D> {
    fn clone(&self) -> Self {
        Self {
            delegate: Rc::clone(&self.delegate),
            child: self.child.clone(),
        }
    }
}

impl<D: SingleChildLayoutDelegate> CustomSingleChildLayout<D> {
    /// A layout through `delegate` with no child yet.
    pub fn new(delegate: D) -> Self {
        Self {
            delegate: Rc::new(delegate),
            child: None,
        }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl<D: SingleChildLayoutDelegate> RenderObjectWidget for CustomSingleChildLayout<D> {
    type Render = RenderCustomSingleChildLayout<D>;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderCustomSingleChildLayout<D> {
        RenderCustomSingleChildLayout {
            delegate: Rc::clone(&self.delegate),
        }
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderCustomSingleChildLayout<D>>,
    ) {
        render.layout_if(
            |r| !Rc::ptr_eq(&r.delegate, &self.delegate) && self.delegate.should_relayout(&r.delegate),
            |r| r.delegate = Rc::clone(&self.delegate),
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// CustomMultiChildLayout.

/// The parent data a [`LayoutId`] stores: the id a
/// [`MultiChildLayoutDelegate`] knows the child by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LayoutIdData(pub String);

/// Names a child of a [`CustomMultiChildLayout`]. Flutter's `LayoutId`.
#[derive(Clone, Debug)]
pub struct LayoutId {
    /// The id.
    pub id: String,
    /// The child.
    pub child: Widget,
}

impl LayoutId {
    /// Names `child` `id`.
    pub fn new<M>(id: impl Into<String>, child: impl IntoWidget<M>) -> Self {
        Self {
            id: id.into(),
            child: child.into_widget(),
        }
    }
}

impl ParentDataWidget for LayoutId {
    type Data = LayoutIdData;

    fn child(&self) -> &Widget {
        &self.child
    }

    fn parent_data(&self) -> LayoutIdData {
        LayoutIdData(self.id.clone())
    }
}

/// Lays out and positions the children of a [`CustomMultiChildLayout`] by
/// their [`LayoutId`]. Flutter's `MultiChildLayoutDelegate`.
pub trait MultiChildLayoutDelegate: fmt::Debug + 'static {
    /// The size of the box for `constraints` (constrained afterwards). The
    /// default is the biggest allowed size.
    fn get_size(&self, constraints: BoxConstraints) -> Size {
        constraints.biggest()
    }

    /// Lays out and positions the children through `cx`, for a box of
    /// `size`. Each child should be laid out once.
    fn perform_layout(&self, cx: &mut MultiChildLayoutCx<'_, '_>, size: Size);

    /// Whether this delegate lays out differently from `old`, the delegate
    /// it replaces.
    fn should_relayout(&self, old: &Self) -> bool;
}

/// What a [`MultiChildLayoutDelegate`] lays children out with.
pub struct MultiChildLayoutCx<'a, 'b> {
    ctx: &'a mut LayoutCtx<'b>,
    ids: HashMap<String, RenderId>,
}

impl MultiChildLayoutCx<'_, '_> {
    /// Whether a child with `id` exists.
    pub fn has_child(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    /// Lays out the child with `id` and returns its size. `Size::ZERO` when
    /// there is no such child.
    pub fn layout_child(&mut self, id: &str, constraints: BoxConstraints) -> Size {
        match self.ids.get(id) {
            Some(&child) => self.ctx.layout_child(child, constraints.normalize()),
            None => Size::ZERO,
        }
    }

    /// Positions the child with `id`. Ignored when there is no such child.
    pub fn position_child(&mut self, id: &str, offset: Offset) {
        if let Some(&child) = self.ids.get(id) {
            self.ctx.position_child(child, offset);
        }
    }
}

impl fmt::Debug for MultiChildLayoutCx<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MultiChildLayoutCx")
            .field("ids", &self.ids.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// Lays out children named by [`LayoutId`] through a
/// [`MultiChildLayoutDelegate`]. Flutter's `RenderCustomMultiChildLayoutBox`.
/// Children without an id are not laid out by the delegate; they get zero
/// constraints-smallest layout so the tree stays consistent.
#[derive(Debug)]
pub struct RenderCustomMultiChildLayout<D> {
    /// The delegate.
    pub delegate: Rc<D>,
}

impl<D: MultiChildLayoutDelegate> RenderObject for RenderCustomMultiChildLayout<D> {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let size = constraints.constrain(self.delegate.get_size(constraints));
        let mut ids = HashMap::new();
        for child in ctx.children() {
            match ctx.child_parent_data::<LayoutIdData>(child) {
                Some(id) => {
                    ids.insert(id.0.clone(), child);
                }
                None => {
                    ctx.layout_child(child, BoxConstraints::tight(Size::ZERO));
                }
            }
        }
        let mut cx = MultiChildLayoutCx { ctx, ids };
        self.delegate.perform_layout(&mut cx, size);
        size
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.constrain(self.delegate.get_size(constraints))
    }
}

/// Lays out its children with a [`MultiChildLayoutDelegate`]; wrap each
/// child in a [`LayoutId`]. Flutter's `CustomMultiChildLayout`.
#[derive(Debug)]
pub struct CustomMultiChildLayout<D> {
    /// The delegate.
    pub delegate: Rc<D>,
    /// The children, each in a [`LayoutId`].
    pub children: Vec<Widget>,
}

impl<D> Clone for CustomMultiChildLayout<D> {
    fn clone(&self) -> Self {
        Self {
            delegate: Rc::clone(&self.delegate),
            children: self.children.clone(),
        }
    }
}

impl<D: MultiChildLayoutDelegate> CustomMultiChildLayout<D> {
    /// A layout through `delegate` of `children`.
    pub fn new(delegate: D, children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            delegate: Rc::new(delegate),
            children: children.into_iter().collect(),
        }
    }
}

impl<D: MultiChildLayoutDelegate> RenderObjectWidget for CustomMultiChildLayout<D> {
    type Render = RenderCustomMultiChildLayout<D>;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderCustomMultiChildLayout<D> {
        RenderCustomMultiChildLayout {
            delegate: Rc::clone(&self.delegate),
        }
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderCustomMultiChildLayout<D>>,
    ) {
        render.layout_if(
            |r| !Rc::ptr_eq(&r.delegate, &self.delegate) && self.delegate.should_relayout(&r.delegate),
            |r| r.delegate = Rc::clone(&self.delegate),
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

// ---------------------------------------------------------------------------
// PhysicalModel.

/// Paints a shape in a color with an elevation shadow, and clips its child
/// to it. Flutter's `RenderPhysicalModel`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderPhysicalModel {
    /// Rectangle or circle.
    pub shape: BoxShape,
    /// Corner radii of a rectangle.
    pub border_radius: BorderRadius,
    /// Height above the parent, which sets the shadow.
    pub elevation: f64,
    /// The fill color.
    pub color: Color,
    /// The shadow color.
    pub shadow_color: Color,
    /// How the child is clipped to the shape.
    pub clip_behavior: Clip,
}

impl RenderPhysicalModel {
    /// The shape for a box at `rect`.
    fn path(&self, rect: Rect) -> Path {
        let mut path = Path::new();
        match self.shape {
            BoxShape::Rectangle => path.add_rrect(self.border_radius.to_rrect(rect)),
            BoxShape::Circle => {
                let side = rect.size().shortest_side();
                path.add_oval(Rect::from_center(rect.center(), side, side))
            }
        };
        path
    }

    fn contains(&self, size: Size, position: Offset) -> bool {
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        match self.shape {
            BoxShape::Rectangle => self.border_radius.to_rrect(rect).contains(position),
            BoxShape::Circle => {
                let radius = size.shortest_side() / 2.0;
                (position - rect.center()).distance() <= radius
            }
        }
    }
}

impl RenderObject for RenderPhysicalModel {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    proxy_intrinsics!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let path = self.path(Rect::from_origin_size(offset, ctx.size()));
        let canvas = ctx.canvas();
        if self.elevation > 0.0 {
            canvas.draw_shadow(&path, self.shadow_color, self.elevation, !self.color.is_opaque());
        }
        canvas.draw_path(&path, &Paint::fill(self.color));
        if self.clip_behavior.clips() {
            canvas.save();
            canvas.clip_path(&path);
            ctx.paint_children(offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_children(offset);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !self.contains(ctx.size(), position) {
            return false;
        }
        let hit = ctx.hit_test_children(position) || self.hit_test_self(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }
}

/// A shape in a color, raised by `elevation` with a shadow, clipping its
/// child. Flutter's `PhysicalModel`.
#[derive(Clone, Debug)]
pub struct PhysicalModel {
    /// Rectangle or circle.
    pub shape: BoxShape,
    /// Corner radii of a rectangle.
    pub border_radius: BorderRadius,
    /// Height above the parent, which sets the shadow.
    pub elevation: f64,
    /// The fill color.
    pub color: Color,
    /// The shadow color.
    pub shadow_color: Color,
    /// How the child is clipped to the shape.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl PhysicalModel {
    /// A square-cornered rectangle in `color` at elevation 0, with a black
    /// shadow and no clip, like Flutter's defaults.
    pub fn new(color: Color) -> Self {
        Self {
            shape: BoxShape::Rectangle,
            border_radius: BorderRadius::ZERO,
            elevation: 0.0,
            color,
            shadow_color: Color::BLACK,
            clip_behavior: Clip::None,
            child: None,
        }
    }

    /// Sets the elevation.
    pub fn elevation(mut self, elevation: f64) -> Self {
        self.elevation = elevation;
        self
    }

    /// Sets the shape.
    pub fn shape(mut self, shape: BoxShape) -> Self {
        self.shape = shape;
        self
    }

    /// Sets the corner radii.
    pub fn border_radius(mut self, border_radius: BorderRadius) -> Self {
        self.border_radius = border_radius;
        self
    }

    /// Sets the clip behavior.
    pub fn clip_behavior(mut self, clip_behavior: Clip) -> Self {
        self.clip_behavior = clip_behavior;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    fn render(&self) -> RenderPhysicalModel {
        RenderPhysicalModel {
            shape: self.shape,
            border_radius: self.border_radius,
            elevation: self.elevation,
            color: self.color,
            shadow_color: self.shadow_color,
            clip_behavior: self.clip_behavior,
        }
    }
}

impl RenderObjectWidget for PhysicalModel {
    type Render = RenderPhysicalModel;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderPhysicalModel {
        self.render()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPhysicalModel>) {
        // Nothing here affects layout, as in Flutter's setters.
        let new = self.render();
        render.paint_if(|r| *r != new, |r| *r = new);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// Visibility.

/// Shows or hides its child. Flutter's `Visibility`, composed the same way:
///
/// - by default a hidden child is replaced by `replacement` (an empty box),
///   so its state is lost;
/// - with `maintain_state`, a hidden child stays in the tree inside an
///   [`Offstage`], taking no space;
/// - with `maintain_size` (which implies `maintain_state`), a hidden child
///   keeps its space, painted at zero [`Opacity`] and ignoring pointers.
#[derive(Clone, Debug)]
pub struct Visibility {
    /// Whether the child is shown.
    pub visible: bool,
    /// Shown instead of a hidden child when its state is not kept.
    pub replacement: Widget,
    /// Keep the hidden child's state.
    pub maintain_state: bool,
    /// Keep the hidden child's space (and state).
    pub maintain_size: bool,
    /// The child.
    pub child: Widget,
}

impl Visibility {
    /// Shows `child` when `visible`.
    pub fn new<M>(visible: bool, child: impl IntoWidget<M>) -> Self {
        Self {
            visible,
            replacement: SizedBox::shrink().into_widget(),
            maintain_state: false,
            maintain_size: false,
            child: child.into_widget(),
        }
    }

    /// Sets the replacement.
    pub fn replacement<M>(mut self, replacement: impl IntoWidget<M>) -> Self {
        self.replacement = replacement.into_widget();
        self
    }

    /// Keeps the hidden child's state.
    pub fn maintain_state(mut self, maintain: bool) -> Self {
        self.maintain_state = maintain;
        self
    }

    /// Keeps the hidden child's space and state.
    pub fn maintain_size(mut self, maintain: bool) -> Self {
        self.maintain_size = maintain;
        self
    }
}

impl StatelessWidget for Visibility {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        if self.maintain_size {
            let mut ignore = IgnorePointer::new();
            ignore.ignoring = !self.visible;
            ignore.child = Some(self.child.clone());
            let mut opacity = Opacity::new(if self.visible { 1.0 } else { 0.0 });
            opacity.child = Some(ignore.into_widget());
            return opacity.into_widget();
        }
        if self.maintain_state {
            return Offstage::new(!self.visible)
                .child(self.child.clone())
                .into_widget();
        }
        if self.visible {
            self.child.clone()
        } else {
            self.replacement.clone()
        }
    }
}
