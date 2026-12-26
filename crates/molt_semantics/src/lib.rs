//! The accessibility data model of molt: a port of Flutter's semantics layer
//! (`semantics.dart`, `semantics_event.dart`, and `dart:ui`'s
//! `SemanticsFlag`, `SemanticsAction` and `SemanticsUpdate`).
//!
//! This crate does not know about the render tree. The render layer
//! describes each render object as a [`SemanticsElement`] (bounds,
//! transform, clips and a [`SemanticsConfiguration`]) and streams them in
//! paint order into a [`SemanticsTreeBuilder`]. [`SemanticsOwner::update`]
//! compiles that stream the way Flutter's `flushSemantics` does: configs
//! without a boundary merge into the nearest annotated ancestor,
//! incompatible ones become their own nodes, `explicit_child_nodes`,
//! `MergeSemantics`, `ExcludeSemantics` and `BlockSemantics` are honored,
//! and clipped nodes are marked hidden or dropped. Nodes are matched to the
//! previous frame by [`SourceKey`], so platform ids ([`NodeId`]) stay
//! stable. [`SemanticsOwner::flush`] returns a [`SemanticsUpdate`] with only
//! what changed, as plain data. Actions from the platform are resolved to a
//! source key with [`SemanticsOwner::perform_action`]; no callbacks are
//! stored.
//!
//! ```
//! use molt_core::{Offset, Rect};
//! use molt_semantics::*;
//!
//! let mut b = SemanticsTreeBuilder::new();
//! b.push(SemanticsElement::new(1, Rect::from_ltwh(0.0, 0.0, 800.0, 600.0)));
//! // A button (a boundary with a tap action) whose text child has the label.
//! b.push(
//!     SemanticsElement::new(2, Rect::from_ltwh(0.0, 0.0, 100.0, 40.0))
//!         .with_offset(Offset::new(10.0, 10.0))
//!         .with_config(
//!             SemanticsConfiguration::new()
//!                 .boundary()
//!                 .with_flag(SemanticsFlag::IsButton)
//!                 .with_action(SemanticsAction::Tap),
//!         ),
//! );
//! b.leaf(
//!     SemanticsElement::new(3, Rect::from_ltwh(0.0, 0.0, 100.0, 40.0))
//!         .with_config(SemanticsConfiguration::new().with_label("OK")),
//! );
//! b.pop();
//! b.pop();
//!
//! let mut owner = SemanticsOwner::new();
//! owner.update(&b.finish().unwrap());
//! let update = owner.flush();
//! assert_eq!(update.nodes.len(), 2); // the root and the button
//! let button = owner.find_by_label("OK").unwrap();
//! let dispatch = owner.perform_action(button, SemanticsAction::Tap, ActionArgs::None).unwrap();
//! assert_eq!(dispatch.source, 2);
//! ```

mod builder;
mod compile;
mod config;
mod event;
mod flags;
mod node;
mod owner;
mod sort;
mod types;

pub use builder::{SemanticsBuildError, SemanticsElement, SemanticsInput, SemanticsTreeBuilder, SourceKey};
pub use config::{LRE, PDF, RLE, SemanticsConfiguration, SemanticsProperties, concat_strings};
pub use event::{Assertiveness, SemanticsEvent};
pub use flags::{SemanticsAction, SemanticsActions, SemanticsFlag, SemanticsFlags};
pub use molt_core::TextDirection;
pub use node::{
    ActionDispatch, CustomActionUpdate, NodeId, SemanticsData, SemanticsId, SemanticsNode,
    SemanticsNodeUpdate, SemanticsUpdate,
};
pub use owner::SemanticsOwner;
pub use types::{
    ActionArgs, CustomSemanticsAction, OrdinalSortKey, SemanticsRole, SemanticsTag, TextSelection,
};

#[cfg(test)]
mod tests;
