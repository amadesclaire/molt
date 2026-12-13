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
//!   hit node up to the root of the test.
//! - Parent data lets a parent store typed per-child data, such as a flex
//!   factor, in the child's slot.

mod hit_test;
mod layout;
mod object;
pub mod objects;
mod paint;
mod tree;

#[cfg(test)]
mod test_support;

pub use hit_test::{HitTestCtx, HitTestEntry, HitTestResult};
pub use layout::{LayoutCtx, LayoutError};
pub use molt_core::tree::TreeError;
pub use object::RenderObject;
pub use objects::{RenderColoredBox, RenderConstrainedBox, RenderPadding, RenderRepaintBoundary};
pub use paint::{PaintCtx, PaintError};
pub use tree::{RemovedNode, RenderId, RenderTree};
