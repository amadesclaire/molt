//! Real or dry child layout behind one interface, like Flutter's
//! `ChildLayoutHelper.layoutChild` and `ChildLayoutHelper.dryLayoutChild`.
//!
//! Multi-child objects compute their size with one function generic over
//! [`ChildLayouter`], so [`perform_layout`](crate::RenderObject::perform_layout)
//! and [`compute_dry_layout`](crate::RenderObject::compute_dry_layout) cannot
//! drift apart. In layout the child is laid out for real, in a dry pass it
//! is asked for its dry size.

use std::any::Any;

use molt_core::{BoxConstraints, Size};

use crate::baseline::TextBaseline;
use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::tree::RenderId;

/// Sizes children for a shared size computation.
pub(crate) trait ChildLayouter {
    /// The children in order.
    fn child_ids(&self) -> Vec<RenderId>;

    /// The parent data of `child`, if it is a `T`.
    fn child_data<T: Any>(&self, child: RenderId) -> Option<&T>;

    /// The size of `child` under `constraints`: laid out for real, or dry.
    fn size_child(&mut self, child: RenderId, constraints: BoxConstraints) -> Size;

    /// The baseline of `child` after [`size_child`](Self::size_child), in
    /// its own coordinates. Flutter's `getDryBaseline` has no molt
    /// counterpart yet, so dry layouters answer `None`.
    fn child_baseline_after_sizing(&mut self, child: RenderId, baseline: TextBaseline) -> Option<f64>;
}

impl ChildLayouter for LayoutCtx<'_> {
    fn child_ids(&self) -> Vec<RenderId> {
        self.children()
    }

    fn child_data<T: Any>(&self, child: RenderId) -> Option<&T> {
        self.child_parent_data(child)
    }

    fn size_child(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        self.layout_child(child, constraints)
    }

    fn child_baseline_after_sizing(&mut self, child: RenderId, baseline: TextBaseline) -> Option<f64> {
        self.child_baseline(child, baseline)
    }
}

impl ChildLayouter for IntrinsicCtx<'_> {
    fn child_ids(&self) -> Vec<RenderId> {
        self.children().collect()
    }

    fn child_data<T: Any>(&self, child: RenderId) -> Option<&T> {
        self.child_parent_data(child)
    }

    fn size_child(&mut self, child: RenderId, constraints: BoxConstraints) -> Size {
        self.child_dry_layout(child, constraints)
    }

    fn child_baseline_after_sizing(&mut self, _child: RenderId, _baseline: TextBaseline) -> Option<f64> {
        None
    }
}
