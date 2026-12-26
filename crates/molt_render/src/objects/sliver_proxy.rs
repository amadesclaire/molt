//! Single-sliver-child proxies: [`RenderSliverOpacity`],
//! [`RenderSliverIgnorePointer`] and [`RenderSliverOffstage`], ported from
//! Flutter's `rendering/proxy_sliver.dart` and `sliver.dart`.
//!
//! Each lays its sliver child out with its own constraints, places it at
//! its own origin and reports the child's geometry (Flutter's
//! `RenderProxySliver`), then changes one aspect: paint, hit testing or
//! visibility.

use molt_core::{BoxConstraints, Offset, Size};
use molt_semantics::SemanticsConfiguration;

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::sliver_adapter::sliver_box_misuse;
use crate::paint::PaintCtx;
use crate::semantics::SemanticsCtx;
use crate::sliver::{SliverConstraints, SliverGeometry};
use crate::tree::RenderId;

/// Flutter's `RenderProxySliver.performLayout`: the child gets the same
/// constraints and sits at the origin; its geometry is the proxy's.
fn proxy_sliver_layout(ctx: &mut LayoutCtx<'_>, constraints: SliverConstraints) -> SliverGeometry {
    let Some(child) = ctx.child() else {
        return SliverGeometry::ZERO;
    };
    let geometry = ctx.layout_sliver_child(child, constraints);
    ctx.position_child(child, Offset::ZERO);
    geometry
}

/// Paints the child if it is visible.
fn paint_visible_child(ctx: &mut PaintCtx<'_>, offset: Offset) {
    if let Some(child) = ctx.child()
        && ctx.child_sliver_geometry(child).is_some_and(|g| g.visible)
    {
        let child_offset = ctx.child_offset(child);
        ctx.paint_child(child, offset + child_offset);
    }
}

/// The child's semantic child count.
fn proxy_semantic_child_count(ctx: &SemanticsCtx<'_>) -> Option<usize> {
    ctx.child().and_then(|c| ctx.tree().semantic_child_count(c))
}

/// Paints its sliver child partially transparent, like Flutter's
/// `RenderSliverOpacity`.
///
/// The child is painted into a layer composited with `opacity` (group
/// opacity). 0 paints nothing and 1 paints the child directly. Values
/// outside `0.0..=1.0` are clamped, NaN is 0. Hit testing ignores the
/// opacity, as in Flutter. A fully transparent child is left out of the
/// semantics tree unless `always_include_semantics` is set. Change the
/// opacity with [`RenderTree::update_paint_only`](crate::RenderTree::update_paint_only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderSliverOpacity {
    /// How opaque the child is, from 0 (invisible) to 1 (unchanged).
    pub opacity: f64,
    /// Whether the child's semantics are kept at opacity 0.
    pub always_include_semantics: bool,
}

impl RenderSliverOpacity {
    /// Creates a sliver opacity.
    pub const fn new(opacity: f64) -> Self {
        Self {
            opacity,
            always_include_semantics: false,
        }
    }

    /// The opacity clamped to `0.0..=1.0`, with NaN read as 0.
    fn effective_opacity(self) -> f64 {
        if self.opacity.is_nan() {
            0.0
        } else {
            self.opacity.clamp(0.0, 1.0)
        }
    }
}

impl RenderObject for RenderSliverOpacity {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        proxy_sliver_layout(ctx, constraints)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let opacity = self.effective_opacity();
        if opacity == 0.0 {
            return;
        }
        if opacity == 1.0 {
            paint_visible_child(ctx, offset);
            return;
        }
        // The display list stores opacity as `f32`; the value is in 0..=1.
        #[allow(clippy::cast_possible_truncation)]
        let alpha = opacity as f32;
        // No bounds: a sliver's child may paint outside its paint extent.
        ctx.canvas().save_layer(None, alpha);
        paint_visible_child(ctx, offset);
        ctx.canvas().restore();
    }

    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        if self.effective_opacity() == 0.0 && !self.always_include_semantics {
            return;
        }
        for child in ctx.children() {
            visit(child);
        }
    }

    fn semantic_child_count(&self, ctx: &SemanticsCtx<'_>) -> Option<usize> {
        proxy_semantic_child_count(ctx)
    }
}

/// Makes its sliver child invisible to hit testing while `ignoring`, like
/// Flutter's `RenderSliverIgnorePointer`. While ignoring, the subtree also
/// offers no actions (other than focus changes) to assistive technology.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderSliverIgnorePointer {
    /// Whether hit tests skip this subtree.
    pub ignoring: bool,
}

impl RenderSliverIgnorePointer {
    /// Creates a sliver ignore-pointer.
    pub const fn new(ignoring: bool) -> Self {
        Self { ignoring }
    }
}

impl RenderObject for RenderSliverIgnorePointer {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        proxy_sliver_layout(ctx, constraints)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        paint_visible_child(ctx, offset);
    }

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_blocking_user_actions = self.ignoring;
    }

    fn hit_test_sliver(
        &self,
        ctx: &mut HitTestCtx<'_>,
        main_axis_position: f64,
        cross_axis_position: f64,
    ) -> bool {
        if self.ignoring {
            return false;
        }
        default_hit_test_sliver(ctx, main_axis_position, cross_axis_position)
    }

    fn semantic_child_count(&self, ctx: &SemanticsCtx<'_>) -> Option<usize> {
        proxy_semantic_child_count(ctx)
    }
}

/// Lays its sliver child out but hides it while `offstage`, like Flutter's
/// `RenderSliverOffstage`: it then takes no room (zero geometry, not
/// visible), and is not painted, hit tested or visited for semantics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderSliverOffstage {
    /// Whether the child is hidden.
    pub offstage: bool,
}

impl RenderSliverOffstage {
    /// Creates a sliver offstage.
    pub const fn new(offstage: bool) -> Self {
        Self { offstage }
    }
}

impl RenderObject for RenderSliverOffstage {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        sliver_box_misuse(ctx, constraints)
    }

    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        constraints: SliverConstraints,
    ) -> SliverGeometry {
        let geometry = proxy_sliver_layout(ctx, constraints);
        if !self.offstage || geometry.scroll_offset_correction.is_some() {
            return geometry;
        }
        SliverGeometry::ZERO
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if !self.offstage {
            paint_visible_child(ctx, offset);
        }
    }

    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        if self.offstage {
            return;
        }
        for child in ctx.children() {
            visit(child);
        }
    }

    fn hit_test_sliver(
        &self,
        ctx: &mut HitTestCtx<'_>,
        main_axis_position: f64,
        cross_axis_position: f64,
    ) -> bool {
        if self.offstage {
            return false;
        }
        default_hit_test_sliver(ctx, main_axis_position, cross_axis_position)
    }

    fn semantic_child_count(&self, ctx: &SemanticsCtx<'_>) -> Option<usize> {
        proxy_semantic_child_count(ctx)
    }
}

/// The default [`RenderObject::hit_test_sliver`], for overrides that only
/// add a precondition.
fn default_hit_test_sliver(ctx: &mut HitTestCtx<'_>, main: f64, cross: f64) -> bool {
    let (Some(constraints), Some(geometry)) = (ctx.sliver_constraints(), ctx.sliver_geometry()) else {
        return false;
    };
    if main < 0.0 || main >= geometry.hit_test_extent || cross < 0.0 || cross >= constraints.cross_axis_extent
    {
        return false;
    }
    let position = constraints.physical_position(geometry.paint_extent, main, cross);
    let hit = ctx.hit_test_children(position);
    if hit {
        ctx.add_self(position);
    }
    hit
}
