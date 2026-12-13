//! The reactive widget layer of molt: Flutter's widget, element and state
//! architecture on top of [`molt_render`].
//!
//! Three trees, as in Flutter:
//!
//! - [`Widget`]s are immutable descriptions, shared behind `Rc` and thrown
//!   away on every rebuild.
//! - Elements are the long-lived instances, stored in an arena
//!   ([`molt_core::tree::Tree`]) owned by the [`BuildOwner`] and addressed
//!   by [`ElementId`]. Stateful elements own their [`State`].
//! - Render objects live in the owner's [`RenderTree`](molt_render::RenderTree).
//!
//! A frame is [`BuildOwner::pump`]: rebuild dirty elements, lay out, paint.
//! [`testing::WidgetTester`] wraps that for tests.
//!
//! State changes go through a typed, copyable [`StateHandle`], usable from
//! event callbacks through an [`EventCx`]. Nothing uses shared mutable
//! cells: during a user call the state is taken out of its element node and
//! put back afterwards.

mod basic;
mod builder;
mod context;
mod element;
mod error;
mod extra;
mod key;
mod listener;
mod owner;
pub mod testing;
mod ticker;
mod widget;

#[cfg(test)]
mod tests;

pub use basic::{
    Align, Center, ClipOval, ClipPath, ClipRRect, ClipRect, ColoredBox, Column, ConstrainedBox, Container,
    DecoratedBox, Expanded, Flex, Flexible, LimitedBox, Opacity, Padding, Positioned, RepaintBoundary, Row,
    SizedBox, Spacer, Stack, Transform,
};
pub use builder::{Builder, StatefulBuilder, StatefulBuilderFn, StatefulBuilderState};
pub use context::{BuildCx, Callback, EventCx, OwnerContext, StateHandle, ValueCallback};
pub use element::ElementId;
pub use error::{BuildError, FrameError};
pub use extra::{
    AbsorbPointer, AspectRatio, FittedBox, FractionalTranslation, FractionallySizedBox, IgnorePointer,
    IndexedStack, IntrinsicHeight, IntrinsicWidth, Offstage, OverflowBox, RotatedBox, SizedOverflowBox, Wrap,
};
pub use key::{GlobalKey, Key, UniqueKey, ValueKey};
pub use listener::{GestureDetector, HitTestBehavior, RenderPointerListener};
pub use owner::{BuildOwner, FrameOutput};
pub use widget::{
    Children, InheritedMarker, InheritedWidget, IntoWidget, ParentDataMarker, ParentDataWidget, RenderMut,
    RenderObjectMarker, RenderObjectWidget, State, StatefulMarker, StatefulWidget, StatelessMarker,
    StatelessWidget, UpdateKind, Widget, WidgetKind, WidgetMarker,
};
