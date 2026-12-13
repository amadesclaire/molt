//! Scrolling logic for molt: a port of Flutter's scroll physics, scroll
//! simulations and scroll position, with no widgets and no render tree.
//!
//! - [`ScrollMetrics`] and [`FixedScrollMetrics`]: the range, offset and
//!   viewport of a scrollable.
//! - [`ScrollPhysics`] and its implementations ([`ClampingScrollPhysics`],
//!   [`BouncingScrollPhysics`], [`PageScrollPhysics`], ...): how input and
//!   flings behave, chained through parents as in Flutter.
//! - [`ClampingScrollSimulation`] and [`BouncingScrollSimulation`]: the
//!   Android and iOS flings, on `molt_animation`'s [`Simulation`] trait.
//! - [`ScrollPosition`]: an owned state machine that takes drag, wheel and
//!   programmatic input plus frame ticks, and queues [`ScrollNotification`]s.
//! - Page arithmetic ([`page_from_pixels`], [`PageMetrics`]) and scrollbar
//!   geometry ([`scrollbar_geometry`]) as pure functions.
//!
//! # Time model
//!
//! Nothing here reads a clock. A ballistic or driven activity starts its own
//! clock at zero when it begins; [`ScrollPosition::tick`] advances that clock
//! by the `Duration` it is given (time since the previous tick) and samples
//! the motion. Simulation time is the clock in seconds at microsecond
//! resolution, as in Flutter. Given the same calls, the position produces the
//! same pixels and notifications bit for bit.
//!
//! # Use from a widget layer
//!
//! The owner keeps a [`ScrollPosition`], feeds it viewport and content
//! dimensions during layout, pointer events as they arrive and a tick per
//! frame while [`ScrollPosition::is_animating`], then copies
//! [`ScrollMetrics::pixels`] to the viewport's offset and drains
//! [`ScrollPosition::take_notifications`].
//!
//! [`Simulation`]: molt_animation::Simulation

mod activity;
mod metrics;
mod notification;
mod page;
mod physics;
mod position;
mod scrollbar;
mod simulation;
mod util;

#[cfg(test)]
mod tests;

pub use activity::{
    BallisticActivity, DrivenActivity, LastDragDetails, ScrollActivity, ScrollActivityKind,
    ScrollDragController,
};
pub use metrics::{AxisDirection, FixedScrollMetrics, ScrollMetrics};
pub use notification::{
    DragEndDetails, DragStartDetails, DragUpdateDetails, ScrollDirection, ScrollNotification,
    ScrollNotificationKind,
};
pub use page::{
    PageMetrics, initial_page_offset, page_from_pixels, pixels_after_viewport_resize, pixels_from_page,
};
pub use physics::{
    AlwaysScrollableScrollPhysics, BaseScrollPhysics, BouncingScrollPhysics, ClampingScrollPhysics,
    FixedExtentScrollPhysics, MAX_FLING_VELOCITY, MIN_FLING_VELOCITY, NeverScrollableScrollPhysics,
    PageScrollPhysics, RangeMaintainingScrollPhysics, ScrollDecelerationRate, ScrollPhysics, TOUCH_SLOP,
    default_scroll_spring, default_scroll_tolerance, platform_default_physics,
};
pub use position::{ScrollPosition, ScrollPositionAlignmentPolicy, offset_to_reveal};
pub use scrollbar::{
    MIN_THUMB_EXTENT, ScrollbarConfig, ScrollbarGeometry, scrollbar_geometry, scrollbar_track_to_scroll,
};
pub use simulation::{
    BouncingScrollSimulation, CLAMPING_DEFAULT_FRICTION, CLAMPING_INFLEXION, CLAMPING_PHYSICAL_COEFF,
    ClampingScrollSimulation, clamping_deceleration_rate,
};
pub use util::PRECISION_ERROR_TOLERANCE;
