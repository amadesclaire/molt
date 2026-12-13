//! The [`RenderObject`] trait.

use std::any::Any;
use std::fmt::Debug;

use molt_core::{BoxConstraints, Size};

use crate::layout::LayoutCtx;

/// A node of the render tree: something that can be laid out.
///
/// This is Flutter's `RenderBox`, reduced to the box layout protocol.
/// Constraints go down, sizes come up, and the parent positions each child.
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
}
