//! Layout shared by single-child pass-through objects.

use molt_core::{BoxConstraints, Offset, Size};

use crate::layout::LayoutCtx;

/// Lays out the first child the way Flutter's `RenderProxyBox` does: with
/// the incoming constraints, at offset zero, taking the child's size. Without
/// a child, takes the smallest size the constraints allow.
pub(crate) fn proxy_layout(ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
    match ctx.child() {
        Some(child) => {
            let size = ctx.layout_child(child, constraints);
            ctx.position_child(child, Offset::ZERO);
            size
        }
        None => constraints.smallest(),
    }
}
