//! Recognized gestures as values: [`GestureEvent`] and one details struct per
//! Flutter details class (`tap.dart`, `long_press.dart`, `drag_details.dart`,
//! `scale.dart`).
//!
//! Each variant of [`GestureEvent`] corresponds to one Flutter callback. The
//! widget layer maps `(recognizer, event)` pairs to its callbacks one to one,
//! for example `TapUp { button: Secondary, .. }` to `onSecondaryTapUp`.

use std::time::Duration;

use molt_core::Offset;

use crate::events::{PointerButtons, PointerDeviceKind};
use crate::velocity_tracker::Velocity;

/// The button of a tap or long press. Flutter has a separate set of
/// callbacks per button (`onTap`, `onSecondaryTap`, `onTertiaryTapUp`, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GestureButton {
    /// [`PointerButtons::PRIMARY`].
    Primary,
    /// [`PointerButtons::SECONDARY`].
    Secondary,
    /// [`PointerButtons::TERTIARY`].
    Tertiary,
}

impl GestureButton {
    /// The button when `buttons` is exactly one of the three, else `None`.
    pub fn from_buttons(buttons: PointerButtons) -> Option<Self> {
        match buttons {
            PointerButtons::PRIMARY => Some(Self::Primary),
            PointerButtons::SECONDARY => Some(Self::Secondary),
            PointerButtons::TERTIARY => Some(Self::Tertiary),
            _ => None,
        }
    }

    /// The button as a bit set.
    pub fn buttons(self) -> PointerButtons {
        match self {
            Self::Primary => PointerButtons::PRIMARY,
            Self::Secondary => PointerButtons::SECONDARY,
            Self::Tertiary => PointerButtons::TERTIARY,
        }
    }
}

/// Where a tap went down. Flutter's `TapDownDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapDownDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
    /// The device.
    pub kind: Option<PointerDeviceKind>,
}

/// Where a tap went up. Flutter's `TapUpDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TapUpDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
    /// The device.
    pub kind: PointerDeviceKind,
}

/// Where a possible long press went down. Flutter's `LongPressDownDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongPressDownDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
    /// The device.
    pub kind: Option<PointerDeviceKind>,
}

/// Where a long press started. Flutter's `LongPressStartDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongPressStartDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
}

/// A move during a long press. Flutter's `LongPressMoveUpdateDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongPressMoveUpdateDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
    /// Global displacement since the long press went down.
    pub offset_from_origin: Offset,
    /// Local displacement since the long press went down.
    pub local_offset_from_origin: Offset,
}

/// Where and how fast a long press ended. Flutter's `LongPressEndDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LongPressEndDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
    /// The pointer's velocity when it went up.
    pub velocity: Velocity,
}

/// Where a possible drag went down. Flutter's `DragDownDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragDownDetails {
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
}

/// Where a drag started. Flutter's `DragStartDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragStartDetails {
    /// Time stamp of the event that triggered the start.
    pub source_time_stamp: Option<Duration>,
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
    /// The device.
    pub kind: Option<PointerDeviceKind>,
}

/// A drag moved. Flutter's `DragUpdateDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragUpdateDetails {
    /// Time stamp of the event that triggered the update.
    pub source_time_stamp: Option<Duration>,
    /// Movement since the last update, local coordinates, restricted to the
    /// recognizer's axis.
    pub delta: Offset,
    /// The delta along the axis of a one-axis drag, `None` for a pan.
    pub primary_delta: Option<f64>,
    /// Global position.
    pub global_position: Offset,
    /// Position in the receiver's coordinates.
    pub local_position: Offset,
}

/// A drag ended. Flutter's `DragEndDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragEndDetails {
    /// The fling velocity, zero when the drag was not a fling.
    pub velocity: Velocity,
    /// The velocity along the axis of a one-axis drag. `None` for a pan
    /// fling. As in Flutter, a drag that is not a fling reports `Some(0.0)`
    /// whatever its axis.
    pub primary_velocity: Option<f64>,
    /// Global position of the last move.
    pub global_position: Offset,
    /// Local position of the last move.
    pub local_position: Offset,
}

/// A scale started. Flutter's `ScaleStartDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleStartDetails {
    /// The centroid of the pointers, global coordinates.
    pub focal_point: Offset,
    /// The centroid, local coordinates.
    pub local_focal_point: Offset,
    /// Number of pointers.
    pub pointer_count: usize,
    /// Time stamp of the event that triggered the start.
    pub source_time_stamp: Option<Duration>,
}

/// A scale changed. Flutter's `ScaleUpdateDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleUpdateDetails {
    /// The centroid of the pointers, global coordinates.
    pub focal_point: Offset,
    /// The centroid, local coordinates.
    pub local_focal_point: Offset,
    /// Span ratio to the span at the start.
    pub scale: f64,
    /// Horizontal span ratio.
    pub horizontal_scale: f64,
    /// Vertical span ratio.
    pub vertical_scale: f64,
    /// Rotation of the line between the first two pointers, radians clockwise.
    pub rotation: f64,
    /// Number of pointers.
    pub pointer_count: usize,
    /// Movement of the local focal point since the last update.
    pub focal_point_delta: Offset,
    /// Time stamp of the event that triggered the update.
    pub source_time_stamp: Option<Duration>,
}

/// A scale ended. Flutter's `ScaleEndDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleEndDetails {
    /// The velocity of the pointer that left, clamped to the fling range, or
    /// zero when it was not a fling.
    pub velocity: Velocity,
    /// The velocity of the scale factor per second, or -1 when unknown.
    pub scale_velocity: f64,
    /// Number of pointers.
    pub pointer_count: usize,
}

/// A recognized gesture. Each variant is one Flutter callback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GestureEvent {
    /// `onTapDown`, `onSecondaryTapDown`, `onTertiaryTapDown`.
    TapDown {
        /// The button.
        button: GestureButton,
        /// Where.
        details: TapDownDetails,
    },
    /// `onTapUp`, `onSecondaryTapUp`, `onTertiaryTapUp`.
    TapUp {
        /// The button.
        button: GestureButton,
        /// Where.
        details: TapUpDetails,
    },
    /// `onTap`, `onSecondaryTap`. Flutter has no tertiary tap callback, so it
    /// is never emitted for [`GestureButton::Tertiary`].
    Tap {
        /// The button.
        button: GestureButton,
    },
    /// `onTapCancel`, `onSecondaryTapCancel`, `onTertiaryTapCancel`.
    TapCancel {
        /// The button.
        button: GestureButton,
    },
    /// `onDoubleTapDown`: the second tap went down.
    DoubleTapDown(TapDownDetails),
    /// `onDoubleTap`.
    DoubleTap,
    /// `onDoubleTapCancel`.
    DoubleTapCancel,
    /// `onLongPressDown` and the secondary and tertiary variants.
    LongPressDown {
        /// The button.
        button: GestureButton,
        /// Where.
        details: LongPressDownDetails,
    },
    /// `onLongPressCancel` and variants.
    LongPressCancel {
        /// The button.
        button: GestureButton,
    },
    /// `onLongPressStart` and variants. Always followed by [`LongPress`](Self::LongPress).
    LongPressStart {
        /// The button.
        button: GestureButton,
        /// Where.
        details: LongPressStartDetails,
    },
    /// `onLongPress` and variants.
    LongPress {
        /// The button.
        button: GestureButton,
    },
    /// `onLongPressMoveUpdate` and variants.
    LongPressMoveUpdate {
        /// The button.
        button: GestureButton,
        /// Where.
        details: LongPressMoveUpdateDetails,
    },
    /// `onLongPressEnd` and variants. Always followed by [`LongPressUp`](Self::LongPressUp).
    LongPressEnd {
        /// The button.
        button: GestureButton,
        /// Where and how fast.
        details: LongPressEndDetails,
    },
    /// `onLongPressUp` and variants.
    LongPressUp {
        /// The button.
        button: GestureButton,
    },
    /// `onDown` of a drag recognizer.
    DragDown(DragDownDetails),
    /// `onStart` of a drag recognizer.
    DragStart(DragStartDetails),
    /// `onUpdate` of a drag recognizer.
    DragUpdate(DragUpdateDetails),
    /// `onEnd` of a drag recognizer.
    DragEnd(DragEndDetails),
    /// `onCancel` of a drag recognizer.
    DragCancel,
    /// `onStart` of the scale recognizer.
    ScaleStart(ScaleStartDetails),
    /// `onUpdate` of the scale recognizer.
    ScaleUpdate(ScaleUpdateDetails),
    /// `onEnd` of the scale recognizer.
    ScaleEnd(ScaleEndDetails),
}

impl GestureEvent {
    /// The variant name, for logs and test assertions.
    pub fn name(&self) -> &'static str {
        match self {
            Self::TapDown { .. } => "TapDown",
            Self::TapUp { .. } => "TapUp",
            Self::Tap { .. } => "Tap",
            Self::TapCancel { .. } => "TapCancel",
            Self::DoubleTapDown(_) => "DoubleTapDown",
            Self::DoubleTap => "DoubleTap",
            Self::DoubleTapCancel => "DoubleTapCancel",
            Self::LongPressDown { .. } => "LongPressDown",
            Self::LongPressCancel { .. } => "LongPressCancel",
            Self::LongPressStart { .. } => "LongPressStart",
            Self::LongPress { .. } => "LongPress",
            Self::LongPressMoveUpdate { .. } => "LongPressMoveUpdate",
            Self::LongPressEnd { .. } => "LongPressEnd",
            Self::LongPressUp { .. } => "LongPressUp",
            Self::DragDown(_) => "DragDown",
            Self::DragStart(_) => "DragStart",
            Self::DragUpdate(_) => "DragUpdate",
            Self::DragEnd(_) => "DragEnd",
            Self::DragCancel => "DragCancel",
            Self::ScaleStart(_) => "ScaleStart",
            Self::ScaleUpdate(_) => "ScaleUpdate",
            Self::ScaleEnd(_) => "ScaleEnd",
        }
    }

    /// The button of a tap or long press event.
    pub fn button(&self) -> Option<GestureButton> {
        match *self {
            Self::TapDown { button, .. }
            | Self::TapUp { button, .. }
            | Self::Tap { button }
            | Self::TapCancel { button }
            | Self::LongPressDown { button, .. }
            | Self::LongPressCancel { button }
            | Self::LongPressStart { button, .. }
            | Self::LongPress { button }
            | Self::LongPressMoveUpdate { button, .. }
            | Self::LongPressEnd { button, .. }
            | Self::LongPressUp { button } => Some(button),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_round_trip() {
        for b in [
            GestureButton::Primary,
            GestureButton::Secondary,
            GestureButton::Tertiary,
        ] {
            assert_eq!(GestureButton::from_buttons(b.buttons()), Some(b));
        }
        assert_eq!(
            GestureButton::from_buttons(PointerButtons::PRIMARY | PointerButtons::SECONDARY),
            None
        );
        assert_eq!(GestureButton::from_buttons(PointerButtons::NONE), None);
    }

    #[test]
    fn names_and_buttons() {
        let e = GestureEvent::Tap {
            button: GestureButton::Secondary,
        };
        assert_eq!(e.name(), "Tap");
        assert_eq!(e.button(), Some(GestureButton::Secondary));
        assert_eq!(GestureEvent::DragCancel.button(), None);
        assert_eq!(GestureEvent::DoubleTap.name(), "DoubleTap");
    }
}
