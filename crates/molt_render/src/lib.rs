//! The render tree and Flutter's box layout protocol.
//!
//! A [`RenderTree`] is an arena of [`RenderObject`]s addressed by
//! [`RenderId`]. Layout follows Flutter: constraints go down, sizes come up,
//! and each parent positions its children. Layout is incremental. Clean
//! nodes with unchanged constraints are skipped, and
//! [`RenderTree::mark_needs_layout`] only re-runs nodes up to the nearest
//! relayout boundary.
//!
//! Paint and hit testing come in a later milestone.

mod layout;
mod object;
pub mod objects;
mod tree;

#[cfg(test)]
mod test_support;

pub use layout::{LayoutCtx, LayoutError};
pub use molt_core::tree::TreeError;
pub use object::RenderObject;
pub use objects::{RenderConstrainedBox, RenderPadding};
pub use tree::{RemovedNode, RenderId, RenderTree};
