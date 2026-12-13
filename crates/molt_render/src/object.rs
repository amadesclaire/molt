//! The [`RenderObject`] trait.

use std::any::Any;
use std::fmt::Debug;

use molt_core::{BoxConstraints, Offset, Size};

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::paint::PaintCtx;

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

    /// Whether this object itself, not its children, is hit at `position`.
    /// Only asked for positions inside its size. The default is false
    /// (transparent).
    fn hit_test_self(&self, _position: Offset) -> bool {
        false
    }
}
