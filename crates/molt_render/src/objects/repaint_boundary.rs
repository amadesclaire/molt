//! [`RenderRepaintBoundary`].

use molt_core::{BoxConstraints, Size};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;

/// Isolates the painting of its child, like Flutter's
/// `RenderRepaintBoundary`.
///
/// Layout, paint and hit testing pass straight through to the child. The
/// difference is that it records its own display list, which its parent
/// embeds and reuses until something inside the boundary needs paint, and
/// changes inside it do not re-run `paint` on anything outside it beyond
/// the non-boundary nodes on the way up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderRepaintBoundary;

impl RenderRepaintBoundary {
    /// Creates a repaint boundary.
    pub const fn new() -> Self {
        Self
    }
}

impl RenderObject for RenderRepaintBoundary {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    fn is_repaint_boundary(&self) -> bool {
        true
    }
}
