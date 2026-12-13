//! The [`RenderObject`] trait.

use std::any::Any;
use std::fmt::Debug;

use molt_core::{BoxConstraints, Offset, Size};

use crate::baseline::{BaselineCtx, TextBaseline};
use crate::hit_test::HitTestCtx;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::paint::PaintCtx;
use crate::sliver::{LayoutProtocol, SliverConstraints, SliverGeometry};

/// A node of the render tree: something that can be laid out, painted and
/// hit tested.
///
/// This is Flutter's `RenderBox`. Constraints go down, sizes come up, and
/// the parent positions each child. Only [`perform_layout`](Self::perform_layout)
/// is required. The paint and hit testing defaults suit an invisible
/// container that draws and hit tests its children where its layout put
/// them.
///
/// The trait is open, so applications can write their own render objects.
/// Geometry (size, offset, last constraints) is stored by the
/// [`RenderTree`](crate::RenderTree), not by the object, so the tree can read
/// it without downcasting.
///
/// The `Any` supertrait gives typed access through
/// [`RenderTree::object`](crate::RenderTree::object) and
/// [`RenderTree::update`](crate::RenderTree::update).
///
/// # Two protocols
///
/// The same trait also covers Flutter's `RenderSliver`. A sliver implements
/// [`perform_sliver_layout`](Self::perform_sliver_layout) and
/// [`hit_test_sliver`](Self::hit_test_sliver), and gives `perform_layout` a
/// body that calls [`LayoutCtx::report_wrong_protocol`]. Which protocol a
/// node is laid out with is decided by its parent:
/// [`LayoutCtx::layout_child`] or [`LayoutCtx::layout_sliver_child`]. See
/// [`crate::sliver`] for the coordinate conventions.
pub trait RenderObject: Any + Debug {
    /// Lays out this object and its children, and returns its size.
    ///
    /// `constraints` are always normalized. The returned size must satisfy
    /// them and be finite. A size that breaks either rule is reported as a
    /// [`LayoutError`](crate::LayoutError) and replaced by a valid one.
    ///
    /// Children are laid out through `ctx` with
    /// [`LayoutCtx::layout_child`] and positioned with
    /// [`LayoutCtx::position_child`].
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size;

    /// Lays out this object as a sliver and returns its geometry, like
    /// Flutter's `RenderSliver.performLayout`.
    ///
    /// `constraints` are always normalized. A geometry that breaks the rules
    /// of [`SliverGeometry::is_valid_for`] is reported as a
    /// [`LayoutError`](crate::LayoutError) and replaced by a valid one.
    /// Position children relative to the top-left corner of the region this
    /// sliver paints.
    ///
    /// The default is for box objects, which are not slivers: it records
    /// [`LayoutError::WrongProtocol`](crate::LayoutError::WrongProtocol) and
    /// returns [`SliverGeometry::ZERO`].
    fn perform_sliver_layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        _constraints: SliverConstraints,
    ) -> SliverGeometry {
        ctx.report_wrong_protocol(LayoutProtocol::Box);
        SliverGeometry::ZERO
    }

    /// Paints this object and its children.
    ///
    /// `offset` is this node's origin in the canvas's current coordinate
    /// space, as in Flutter's `paint(context, offset)`. Draw through
    /// [`PaintCtx::canvas`] and paint each child with
    /// `ctx.paint_child(child, offset + ctx.child_offset(child))`.
    ///
    /// Any `save` left open when this returns is restored by the tree, so a
    /// sloppy object cannot leak state into its siblings.
    ///
    /// The default paints the children in order, the first one at the back.
    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        ctx.paint_children(offset);
    }

    /// Whether this object records its own display list, which its parent
    /// embeds and reuses until something inside changes.
    ///
    /// Read every time the parent paints, so an object may change its answer
    /// in an [`update`](crate::RenderTree::update). The default is false.
    fn is_repaint_boundary(&self) -> bool {
        false
    }

    /// Hit tests this object at `position`, in its local coordinates, and
    /// adds itself to the result with [`HitTestCtx::add_self`] if it is hit.
    ///
    /// The default rejects positions outside its size, then tests the
    /// children front to back (last child first) and stops at the first hit,
    /// then asks [`hit_test_self`](Self::hit_test_self). Objects that
    /// transform or clip their children override this to map or reject the
    /// position.
    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let hit = ctx.hit_test_children(position) || self.hit_test_self(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    /// Hit tests this sliver at Flutter's main axis and cross axis
    /// positions, like `RenderSliver.hitTest`. Called instead of
    /// [`hit_test`](Self::hit_test) for nodes last laid out as slivers; the
    /// tree converts the physical position its parent passed with
    /// [`SliverConstraints::sliver_position`].
    ///
    /// The default rejects positions outside `[0, hit_test_extent)` along
    /// the main axis and `[0, cross_axis_extent)` across it, then tests the
    /// children front to back at the physical position (children of a
    /// sliver are positioned physically), then
    /// [`hit_test_self`](Self::hit_test_self). A hit adds this node with the
    /// physical position.
    fn hit_test_sliver(
        &self,
        ctx: &mut HitTestCtx<'_>,
        main_axis_position: f64,
        cross_axis_position: f64,
    ) -> bool {
        let (Some(constraints), Some(geometry)) = (ctx.sliver_constraints(), ctx.sliver_geometry()) else {
            return false;
        };
        if main_axis_position < 0.0
            || main_axis_position >= geometry.hit_test_extent
            || cross_axis_position < 0.0
            || cross_axis_position >= constraints.cross_axis_extent
        {
            return false;
        }
        let position =
            constraints.physical_position(geometry.paint_extent, main_axis_position, cross_axis_position);
        let hit = ctx.hit_test_children(position) || self.hit_test_self(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    /// Whether this object itself, not its children, is hit at `position`.
    /// Only asked for positions inside its size. The default is false
    /// (transparent).
    fn hit_test_self(&self, _position: Offset) -> bool {
        false
    }

    /// The smallest width this object can take at `height` without failing
    /// to paint its content, like Flutter's `computeMinIntrinsicWidth`.
    /// `height` may be infinite. Ask children through `ctx`, which caches
    /// every answer. The default is 0.
    fn compute_min_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        0.0
    }

    /// The width beyond which more width does not reduce this object's
    /// height at `height`, like Flutter's `computeMaxIntrinsicWidth`. The
    /// default is 0.
    fn compute_max_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        0.0
    }

    /// The smallest height this object can take at `width`, like Flutter's
    /// `computeMinIntrinsicHeight`. The default is 0.
    fn compute_min_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        0.0
    }

    /// The height beyond which more height does not help this object at
    /// `width`, like Flutter's `computeMaxIntrinsicHeight`. The default is 0.
    fn compute_max_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        0.0
    }

    /// The size [`perform_layout`](Self::perform_layout) would return for
    /// `constraints`, computed without laying anything out, like Flutter's
    /// `computeDryLayout`. Must agree with `perform_layout`. The default is
    /// `constraints.smallest()`.
    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.smallest()
    }

    /// The distance from this object's top to `baseline`, like Flutter's
    /// `computeDistanceToActualBaseline`. Only asked after layout. Read
    /// children through [`BaselineCtx::child_baseline`], adding their
    /// offset. The default is `None` (no baseline).
    fn compute_distance_to_actual_baseline(
        &self,
        _ctx: &BaselineCtx<'_>,
        _baseline: TextBaseline,
    ) -> Option<f64> {
        None
    }

    /// The name shown for this object by
    /// [`RenderTree::debug_dump`](crate::RenderTree::debug_dump). The default
    /// is the full type name, which the dump shortens to its last path
    /// segment.
    fn debug_name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }
}
