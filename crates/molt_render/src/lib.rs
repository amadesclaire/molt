//! The render tree: Flutter's box layout, paint and hit testing protocols.
//!
//! A [`RenderTree`] is an arena of [`RenderObject`]s addressed by
//! [`RenderId`].
//!
//! - Layout follows Flutter: constraints go down, sizes come up, and each
//!   parent positions its children. Layout is incremental. Clean nodes with
//!   unchanged constraints are skipped, and [`RenderTree::mark_needs_layout`]
//!   only re-runs nodes up to the nearest relayout boundary.
//! - Paint records into a [`molt_paint::Canvas`]. [`RenderTree::paint`]
//!   records from scratch. [`RenderTree::flush_paint`] is retained: repaint
//!   boundaries cache their own display list and are reused until something
//!   inside them changes.
//! - Hit testing walks front to back and returns the path from the deepest
//!   hit node up to the root of the test, with each entry's transform from
//!   the root's coordinates.
//! - Transforms: [`RenderObject::child_paint_transform`] is the one hook
//!   (Flutter's `applyPaintTransform`); [`RenderTree::transform_to_ancestor`]
//!   and [`RenderTree::global_rect`] build on it, and so do the leader and
//!   follower layers ([`RenderLeaderLayer`], [`RenderFollowerLayer`]),
//!   which link positions without compositing layers.
//! - Parent data lets a parent store typed per-child data, such as a flex
//!   factor, in the child's slot.
//! - Slivers speak Flutter's second layout protocol through the same
//!   [`RenderObject`] trait ([`sliver`]), inside viewports such as
//!   [`RenderViewport`]. Lazy slivers ask the widget layer for children
//!   through [`SliverChildRequests`].
//! - Semantics: [`RenderTree::build_semantics`] describes the tree to
//!   `molt_semantics` and [`RenderTree::flush_semantics`] keeps a
//!   [`molt_semantics::SemanticsOwner`] up to date, rebuilding only after
//!   something changed.

mod baseline;
mod child_requests;
mod debug;
mod hit_test;
mod intrinsics;
mod layout;
mod object;
pub mod objects;
mod paint;
mod semantics;
mod services;
pub mod sliver;
mod transform;
mod tree;

#[cfg(test)]
mod semantics_tests;
#[cfg(test)]
mod test_support;

pub use baseline::{BaselineCtx, TextBaseline};
pub use child_requests::{ChildRequest, SliverChildRequests};
pub use hit_test::{HitTestCtx, HitTestEntry, HitTestResult};
pub use intrinsics::IntrinsicCtx;
pub use layout::{LayoutCtx, LayoutError};
pub use molt_core::tree::TreeError;
pub use object::RenderObject;
pub use objects::RenderImage;
pub use objects::{
    DecorationPosition, PathClipper, RenderAbsorbPointer, RenderAspectRatio, RenderClipOval, RenderClipPath,
    RenderClipRRect, RenderClipRect, RenderColoredBox, RenderConstrainedBox, RenderConstrainedOverflowBox,
    RenderDecoratedBox, RenderFittedBox, RenderFractionalTranslation, RenderFractionallySizedBox,
    RenderIgnorePointer, RenderIndexedStack, RenderLimitedBox, RenderOffstage, RenderOpacity, RenderPadding,
    RenderPositionedBox, RenderRepaintBoundary, RenderRotatedBox, RenderSizedOverflowBox, RenderStack,
    RenderTransform, StackParentData,
};
pub use objects::{FlexParentData, RenderFlex, RenderWrap, WrapAlignment, WrapCrossAlignment};
pub use objects::{LayerLink, LayerLinks, MAX_FOLLOWER_NESTING, RenderFollowerLayer, RenderLeaderLayer};
pub use objects::{
    PersistentHeaderMode, RenderSliverIgnorePointer, RenderSliverOffstage, RenderSliverOpacity,
    RenderSliverPersistentHeader,
};
pub use objects::{
    RenderBlockSemantics, RenderExcludeSemantics, RenderIndexedSemantics, RenderMergeSemantics,
    RenderSemanticsAnnotations,
};
pub use objects::{RenderIntrinsicHeight, RenderIntrinsicWidth};
pub use objects::{
    RenderShrinkWrappingViewport, RenderSingleChildViewport, RenderSliverFillRemaining,
    RenderSliverFillViewport, RenderSliverFixedExtentList, RenderSliverGrid, RenderSliverList,
    RenderSliverPadding, RenderSliverToBoxAdapter, RenderViewport, SliverGridDelegate, SliverGridGeometry,
    SliverGridLayout,
};
pub use paint::{PaintCtx, PaintError};
pub use semantics::{SemanticsCtx, SemanticsError};
pub use sliver::{LayoutProtocol, SliverConstraints, SliverGeometry, SliverMultiBoxParentData};
pub use transform::TransformCtx;
pub use tree::{Dirty, RemovedNode, RenderId, RenderTree};
