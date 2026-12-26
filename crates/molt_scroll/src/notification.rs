//! Scroll notifications, ported from Flutter's `scroll_notification.dart`
//! and `ScrollMetricsNotification`, as plain data.

use std::time::Duration;

use crate::metrics::FixedScrollMetrics;

/// Which way the user is scrolling the content. Flutter's `ScrollDirection`
/// (from `rendering/viewport_offset.dart`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollDirection {
    /// Not scrolling by user input.
    #[default]
    Idle,
    /// Toward smaller pixels: content moves toward the end of the viewport
    /// (down for a downward list), revealing earlier content.
    Forward,
    /// Toward larger pixels, revealing later content.
    Reverse,
}

/// The start of a drag. Flutter's `DragStartDetails`, reduced to what
/// scrolling reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DragStartDetails {
    /// When the pointer event happened, on the event clock.
    pub source_time_stamp: Option<Duration>,
}

/// One drag move. Flutter's `DragUpdateDetails`, reduced to what scrolling
/// reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragUpdateDetails {
    /// Pointer movement along the scroll axis, in pointer coordinates
    /// (positive down or right).
    pub primary_delta: f64,
    /// When the pointer event happened, on the event clock.
    pub source_time_stamp: Option<Duration>,
}

/// The end of a drag. Flutter's `DragEndDetails`, reduced to what scrolling
/// reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragEndDetails {
    /// Pointer velocity along the scroll axis at release, in pointer
    /// coordinates (positive down or right), logical pixels per second.
    pub primary_velocity: f64,
}

/// Something that happened to a scroll position. Each variant carries the
/// metrics right after the event, as Flutter's notifications do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollNotification {
    /// Scrolling started. Flutter's `ScrollStartNotification`.
    ScrollStart {
        /// Metrics at the start.
        metrics: FixedScrollMetrics,
        /// Set when a drag started the scroll.
        drag_details: Option<DragStartDetails>,
    },
    /// The position moved. Flutter's `ScrollUpdateNotification`.
    ScrollUpdate {
        /// Metrics after the move.
        metrics: FixedScrollMetrics,
        /// Change in pixels.
        scroll_delta: f64,
        /// Set when a drag moved it.
        drag_details: Option<DragUpdateDetails>,
    },
    /// A move was refused at a boundary. Flutter's `OverscrollNotification`.
    Overscroll {
        /// Metrics after the (partial) move.
        metrics: FixedScrollMetrics,
        /// Pixels refused: negative past the start, positive past the end.
        overscroll: f64,
        /// Velocity of the ballistic or driven motion, 0 for drags.
        velocity: f64,
        /// Set when a drag caused it.
        drag_details: Option<DragUpdateDetails>,
    },
    /// Scrolling stopped. Flutter's `ScrollEndNotification`.
    ScrollEnd {
        /// Metrics at the end.
        metrics: FixedScrollMetrics,
        /// Set when the drag ended with a release (not a cancel) and no
        /// ballistic motion followed.
        drag_details: Option<DragEndDetails>,
    },
    /// The user scroll direction changed. Flutter's `UserScrollNotification`.
    UserScroll {
        /// Metrics at the change.
        metrics: FixedScrollMetrics,
        /// The new direction.
        direction: ScrollDirection,
    },
    /// The range or viewport changed what is before, inside or after the
    /// viewport. Flutter's `ScrollMetricsNotification`.
    ScrollMetricsChanged {
        /// The new metrics.
        metrics: FixedScrollMetrics,
    },
}

/// The variant of a [`ScrollNotification`] without its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollNotificationKind {
    /// [`ScrollNotification::ScrollStart`].
    ScrollStart,
    /// [`ScrollNotification::ScrollUpdate`].
    ScrollUpdate,
    /// [`ScrollNotification::Overscroll`].
    Overscroll,
    /// [`ScrollNotification::ScrollEnd`].
    ScrollEnd,
    /// [`ScrollNotification::UserScroll`].
    UserScroll,
    /// [`ScrollNotification::ScrollMetricsChanged`].
    ScrollMetricsChanged,
}

impl ScrollNotification {
    /// The metrics carried by the notification.
    pub const fn metrics(&self) -> &FixedScrollMetrics {
        match self {
            Self::ScrollStart { metrics, .. }
            | Self::ScrollUpdate { metrics, .. }
            | Self::Overscroll { metrics, .. }
            | Self::ScrollEnd { metrics, .. }
            | Self::UserScroll { metrics, .. }
            | Self::ScrollMetricsChanged { metrics } => metrics,
        }
    }

    /// The variant without its data.
    pub const fn kind(&self) -> ScrollNotificationKind {
        match self {
            Self::ScrollStart { .. } => ScrollNotificationKind::ScrollStart,
            Self::ScrollUpdate { .. } => ScrollNotificationKind::ScrollUpdate,
            Self::Overscroll { .. } => ScrollNotificationKind::Overscroll,
            Self::ScrollEnd { .. } => ScrollNotificationKind::ScrollEnd,
            Self::UserScroll { .. } => ScrollNotificationKind::UserScroll,
            Self::ScrollMetricsChanged { .. } => ScrollNotificationKind::ScrollMetricsChanged,
        }
    }
}
