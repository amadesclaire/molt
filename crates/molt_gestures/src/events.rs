//! Pointer events, ported from Flutter's `gestures/events.dart`.
//!
//! Flutter has one class per event type. molt has one [`PointerEvent`] struct
//! with a [`PointerEventKind`] tag, which keeps event handling a plain `match`.

use std::ops::{Add, BitOr, Sub};
use std::time::Duration;

use molt_core::{Affine, Offset};

/// Identifies one pointer contact from down to up, Flutter's
/// `PointerEvent.pointer`.
///
/// As in Flutter, a new id must be used for every down event. The platform
/// layer allocates them (Flutter's engine counts up), so a device id such as
/// "mouse 0" must not be passed through unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PointerId(pub u64);

/// The kind of device that produced a pointer event. Flutter's
/// `PointerDeviceKind`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerDeviceKind {
    /// A finger on a touch screen.
    #[default]
    Touch,
    /// A mouse.
    Mouse,
    /// A stylus.
    Stylus,
    /// A stylus used upside down, usually as an eraser.
    InvertedStylus,
    /// A touchpad gesture (pan and zoom), reported through the pan-zoom events.
    Trackpad,
    /// Unknown device.
    Unknown,
}

/// The set of buttons pressed during an event, Flutter's `buttons` bit field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PointerButtons(pub u32);

impl PointerButtons {
    /// No button.
    pub const NONE: Self = Self(0);
    /// The primary button: touch contact, stylus contact, left mouse button.
    /// Flutter's `kPrimaryButton`.
    pub const PRIMARY: Self = Self(0x01);
    /// The secondary button: right mouse button, primary stylus button.
    /// Flutter's `kSecondaryButton`.
    pub const SECONDARY: Self = Self(0x02);
    /// The tertiary button: middle mouse button, secondary stylus button.
    /// Flutter's `kTertiaryButton`.
    pub const TERTIARY: Self = Self(0x04);
    /// Alias of [`TERTIARY`](Self::TERTIARY). Flutter's `kMiddleMouseButton`.
    pub const MIDDLE: Self = Self::TERTIARY;
    /// The back mouse button. Flutter's `kBackMouseButton`.
    pub const BACK: Self = Self(0x08);
    /// The forward mouse button. Flutter's `kForwardMouseButton`.
    pub const FORWARD: Self = Self(0x10);

    /// Whether every button in `other` is pressed in `self`.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether no button is pressed.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitOr for PointerButtons {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// What happened to the pointer. One variant per Flutter event class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEventKind {
    /// The device started reporting (`PointerAddedEvent`).
    Added,
    /// The device stopped reporting (`PointerRemovedEvent`).
    Removed,
    /// Moved without contact (`PointerHoverEvent`).
    Hover,
    /// Made contact (`PointerDownEvent`).
    Down,
    /// Moved while in contact (`PointerMoveEvent`).
    Move,
    /// Lost contact (`PointerUpEvent`).
    Up,
    /// The input is no longer directed at this app (`PointerCancelEvent`).
    Cancel,
    /// A scroll wheel or similar (`PointerScrollEvent`).
    Scroll {
        /// Amount to scroll, in logical pixels.
        scroll_delta: Offset,
    },
    /// A trackpad pan/zoom started (`PointerPanZoomStartEvent`).
    PanZoomStart,
    /// A trackpad pan/zoom changed (`PointerPanZoomUpdateEvent`).
    PanZoomUpdate {
        /// Total pan since the start, global coordinates.
        pan: Offset,
        /// Pan since the last update, global coordinates.
        pan_delta: Offset,
        /// [`pan`](PointerEventKind::PanZoomUpdate::pan) in local coordinates.
        local_pan: Offset,
        /// [`pan_delta`](PointerEventKind::PanZoomUpdate::pan_delta) in local coordinates.
        local_pan_delta: Offset,
        /// Total scale since the start.
        scale: f64,
        /// Total rotation since the start, radians clockwise.
        rotation: f64,
    },
    /// A trackpad pan/zoom ended (`PointerPanZoomEndEvent`).
    PanZoomEnd,
}

/// One pointer event. Flutter's `PointerEvent` family.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    /// What happened.
    pub kind: PointerEventKind,
    /// The pointer contact this event belongs to.
    pub pointer: PointerId,
    /// The kind of device.
    pub device: PointerDeviceKind,
    /// Position in global coordinates.
    pub position: Offset,
    /// Position in the coordinates of the receiver, see [`transformed`](Self::transformed).
    pub local_position: Offset,
    /// Movement since the last event of this pointer, global coordinates.
    pub delta: Offset,
    /// [`delta`](Self::delta) in local coordinates.
    pub local_delta: Offset,
    /// Buttons pressed during this event.
    pub buttons: PointerButtons,
    /// When the event happened, on the platform's monotonic clock.
    pub time_stamp: Duration,
    /// Pressure, 0 to 1 for most devices. 1 for devices without pressure.
    pub pressure: f64,
    /// Whether the platform synthesized this event (for example a move that
    /// fills a gap before a down). Synthesized events do not feed velocity
    /// trackers.
    pub synthesized: bool,
    /// The global-to-local transform used to compute the local fields, if any.
    pub transform: Option<Affine>,
}

impl PointerEvent {
    /// An event with local coordinates equal to global ones, a touch device,
    /// zero delta, and the primary button pressed for `Down` and `Move`
    /// (Flutter's defaults for touch).
    pub fn new(kind: PointerEventKind, pointer: PointerId, position: Offset, time_stamp: Duration) -> Self {
        let buttons = match kind {
            PointerEventKind::Down | PointerEventKind::Move => PointerButtons::PRIMARY,
            _ => PointerButtons::NONE,
        };
        Self {
            kind,
            pointer,
            device: PointerDeviceKind::Touch,
            position,
            local_position: position,
            delta: Offset::ZERO,
            local_delta: Offset::ZERO,
            buttons,
            time_stamp,
            pressure: 1.0,
            synthesized: false,
            transform: None,
        }
    }

    /// A down event.
    pub fn down(pointer: PointerId, position: Offset, time_stamp: Duration) -> Self {
        Self::new(PointerEventKind::Down, pointer, position, time_stamp)
    }

    /// A move event to `position` that moved by `delta`.
    pub fn moved(pointer: PointerId, position: Offset, delta: Offset, time_stamp: Duration) -> Self {
        Self::new(PointerEventKind::Move, pointer, position, time_stamp).with_delta(delta)
    }

    /// An up event.
    pub fn up(pointer: PointerId, position: Offset, time_stamp: Duration) -> Self {
        Self::new(PointerEventKind::Up, pointer, position, time_stamp)
    }

    /// A cancel event.
    pub fn cancel(pointer: PointerId, position: Offset, time_stamp: Duration) -> Self {
        Self::new(PointerEventKind::Cancel, pointer, position, time_stamp)
    }

    /// The same event from another device.
    pub fn with_device(mut self, device: PointerDeviceKind) -> Self {
        self.device = device;
        self
    }

    /// The same event with other buttons.
    pub fn with_buttons(mut self, buttons: PointerButtons) -> Self {
        self.buttons = buttons;
        self
    }

    /// The same event with another delta (global and local).
    pub fn with_delta(mut self, delta: Offset) -> Self {
        self.delta = delta;
        self.local_delta = delta;
        self
    }

    /// The same event, marked as synthesized.
    pub fn with_synthesized(mut self, synthesized: bool) -> Self {
        self.synthesized = synthesized;
        self
    }

    /// The event as seen by a receiver whose global-to-local transform is
    /// `transform`. Flutter's `PointerEvent.transformed`.
    ///
    /// `None`, or the transform the event already carries, returns the event
    /// unchanged. Otherwise the local fields are recomputed from the global
    /// ones, so transforms do not compose: as in Flutter, each receiver passes
    /// its full global-to-local transform.
    pub fn transformed(&self, transform: Option<Affine>) -> Self {
        let Some(t) = transform else {
            return *self;
        };
        if self.transform == Some(t) {
            return *self;
        }
        let mut out = *self;
        out.transform = Some(t);
        out.local_position = t.transform_point(self.position);
        out.local_delta =
            transform_delta_via_positions(Some(t), self.position, self.delta, Some(out.local_position));
        if let PointerEventKind::PanZoomUpdate {
            pan,
            pan_delta,
            scale,
            rotation,
            ..
        } = self.kind
        {
            let end = self.position + pan;
            out.kind = PointerEventKind::PanZoomUpdate {
                pan,
                pan_delta,
                local_pan: transform_delta_via_positions(Some(t), end, pan, None),
                local_pan_delta: transform_delta_via_positions(Some(t), end, pan_delta, None),
                scale,
                rotation,
            };
        }
        out
    }

    /// Whether this is an up, cancel or pan-zoom end: the pointer is gone.
    pub fn is_end(&self) -> bool {
        matches!(
            self.kind,
            PointerEventKind::Up | PointerEventKind::Cancel | PointerEventKind::PanZoomEnd
        )
    }
}

/// Maps `position` through `transform`. Flutter's `PointerEvent.transformPosition`.
pub fn transform_position(transform: Option<Affine>, position: Offset) -> Offset {
    transform.map_or(position, |t| t.transform_point(position))
}

/// Maps a delta through `transform` by transforming its end points.
/// Flutter's `PointerEvent.transformDeltaViaPositions`.
///
/// `untransformed_end_position` is where the delta ends before the transform.
/// `transformed_end_position` can be passed when already known.
pub fn transform_delta_via_positions(
    transform: Option<Affine>,
    untransformed_end_position: Offset,
    untransformed_delta: Offset,
    transformed_end_position: Option<Offset>,
) -> Offset {
    let Some(t) = transform else {
        return untransformed_delta;
    };
    let end = transformed_end_position.unwrap_or_else(|| t.transform_point(untransformed_end_position));
    let start = t.transform_point(untransformed_end_position - untransformed_delta);
    end - start
}

/// A position or delta in both local and global coordinates. Flutter's `OffsetPair`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OffsetPair {
    /// Local coordinates.
    pub local: Offset,
    /// Global coordinates.
    pub global: Offset,
}

impl OffsetPair {
    /// Both offsets zero.
    pub const ZERO: Self = Self {
        local: Offset::ZERO,
        global: Offset::ZERO,
    };

    /// Creates a pair.
    pub const fn new(local: Offset, global: Offset) -> Self {
        Self { local, global }
    }

    /// The event's local and global position.
    pub fn from_event_position(event: &PointerEvent) -> Self {
        Self::new(event.local_position, event.position)
    }

    /// The event's local and global delta.
    pub fn from_event_delta(event: &PointerEvent) -> Self {
        Self::new(event.local_delta, event.delta)
    }
}

impl Add for OffsetPair {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.local + rhs.local, self.global + rhs.global)
    }
}

impl Sub for OffsetPair {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.local - rhs.local, self.global - rhs.global)
    }
}

/// Builds consistent event sequences for one pointer, like `flutter_test`'s
/// `TestPointer`: it remembers the last position so move events carry the
/// right delta.
#[derive(Clone, Copy, Debug)]
pub struct TestPointer {
    /// The pointer id used for every event.
    pub pointer: PointerId,
    /// The device kind used for every event.
    pub device: PointerDeviceKind,
    /// The buttons reported while down.
    pub buttons: PointerButtons,
    location: Offset,
}

impl TestPointer {
    /// A touch pointer with the primary button.
    pub fn new(pointer: u64) -> Self {
        Self {
            pointer: PointerId(pointer),
            device: PointerDeviceKind::Touch,
            buttons: PointerButtons::PRIMARY,
            location: Offset::ZERO,
        }
    }

    /// The same pointer for another device.
    pub fn with_device(mut self, device: PointerDeviceKind) -> Self {
        self.device = device;
        self
    }

    /// The same pointer with other buttons.
    pub fn with_buttons(mut self, buttons: PointerButtons) -> Self {
        self.buttons = buttons;
        self
    }

    /// The last position.
    pub fn location(&self) -> Offset {
        self.location
    }

    /// A down event at `position`.
    pub fn down(&mut self, position: Offset, time_stamp: Duration) -> PointerEvent {
        self.location = position;
        PointerEvent::down(self.pointer, position, time_stamp)
            .with_device(self.device)
            .with_buttons(self.buttons)
    }

    /// A move event to `position`, with the delta from the last position.
    pub fn move_to(&mut self, position: Offset, time_stamp: Duration) -> PointerEvent {
        let delta = position - self.location;
        self.location = position;
        PointerEvent::moved(self.pointer, position, delta, time_stamp)
            .with_device(self.device)
            .with_buttons(self.buttons)
    }

    /// A move event by `delta` from the last position.
    pub fn move_by(&mut self, delta: Offset, time_stamp: Duration) -> PointerEvent {
        let target = self.location + delta;
        self.move_to(target, time_stamp)
    }

    /// An up event at the last position.
    pub fn up(&mut self, time_stamp: Duration) -> PointerEvent {
        PointerEvent::up(self.pointer, self.location, time_stamp).with_device(self.device)
    }

    /// A cancel event at the last position.
    pub fn cancel(&mut self, time_stamp: Duration) -> PointerEvent {
        PointerEvent::cancel(self.pointer, self.location, time_stamp).with_device(self.device)
    }

    /// A pan-zoom start at `position` (trackpad).
    pub fn pan_zoom_start(&mut self, position: Offset, time_stamp: Duration) -> PointerEvent {
        self.location = position;
        PointerEvent::new(PointerEventKind::PanZoomStart, self.pointer, position, time_stamp)
            .with_device(PointerDeviceKind::Trackpad)
    }

    /// A pan-zoom update with the given total pan, pan since the last update,
    /// scale and rotation.
    pub fn pan_zoom_update(
        &mut self,
        pan: Offset,
        pan_delta: Offset,
        scale: f64,
        rotation: f64,
        time_stamp: Duration,
    ) -> PointerEvent {
        let kind = PointerEventKind::PanZoomUpdate {
            pan,
            pan_delta,
            local_pan: pan,
            local_pan_delta: pan_delta,
            scale,
            rotation,
        };
        PointerEvent::new(kind, self.pointer, self.location, time_stamp)
            .with_device(PointerDeviceKind::Trackpad)
    }

    /// A pan-zoom end.
    pub fn pan_zoom_end(&mut self, time_stamp: Duration) -> PointerEvent {
        PointerEvent::new(
            PointerEventKind::PanZoomEnd,
            self.pointer,
            self.location,
            time_stamp,
        )
        .with_device(PointerDeviceKind::Trackpad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn transformed_computes_local_fields_from_global() {
        let event = PointerEvent::moved(
            PointerId(1),
            Offset::new(30.0, 40.0),
            Offset::new(10.0, 0.0),
            ms(5),
        );
        let t = Affine::translate(Offset::new(-10.0, -20.0)).then(Affine::scale(2.0, 2.0));
        let local = event.transformed(Some(t));
        assert_eq!(local.position, Offset::new(30.0, 40.0));
        assert_eq!(local.local_position, Offset::new(40.0, 40.0));
        assert_eq!(local.local_delta, Offset::new(20.0, 0.0));
        assert_eq!(local.delta, Offset::new(10.0, 0.0));
        assert_eq!(local.transform, Some(t));
        // Transforms do not compose: transforming again with another matrix
        // starts from the global position.
        let again = local.transformed(Some(Affine::IDENTITY));
        assert_eq!(again.local_position, Offset::new(30.0, 40.0));
        assert_eq!(event.transformed(None), event);
    }

    #[test]
    fn transform_delta_via_positions_handles_none() {
        let d = Offset::new(3.0, 4.0);
        assert_eq!(transform_delta_via_positions(None, Offset::ZERO, d, None), d);
        let t = Affine::scale(0.5, 2.0);
        assert_eq!(
            transform_delta_via_positions(Some(t), Offset::new(10.0, 10.0), d, None),
            Offset::new(1.5, 8.0)
        );
        assert_eq!(transform_position(None, d), d);
    }

    #[test]
    fn pan_zoom_update_transforms_pan() {
        let mut p = TestPointer::new(1);
        let _ = p.pan_zoom_start(Offset::new(5.0, 5.0), ms(0));
        let e = p.pan_zoom_update(Offset::new(10.0, 0.0), Offset::new(2.0, 0.0), 1.5, 0.1, ms(10));
        let local = e.transformed(Some(Affine::scale(2.0, 2.0)));
        match local.kind {
            PointerEventKind::PanZoomUpdate {
                local_pan,
                local_pan_delta,
                scale,
                ..
            } => {
                assert_eq!(local_pan, Offset::new(20.0, 0.0));
                assert_eq!(local_pan_delta, Offset::new(4.0, 0.0));
                assert_eq!(scale, 1.5);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn test_pointer_tracks_deltas() {
        let mut p = TestPointer::new(7).with_device(PointerDeviceKind::Mouse);
        let down = p.down(Offset::new(1.0, 1.0), ms(0));
        assert_eq!(down.buttons, PointerButtons::PRIMARY);
        assert_eq!(down.device, PointerDeviceKind::Mouse);
        let mv = p.move_to(Offset::new(4.0, 5.0), ms(10));
        assert_eq!(mv.delta, Offset::new(3.0, 4.0));
        let mv = p.move_by(Offset::new(1.0, 0.0), ms(20));
        assert_eq!(mv.position, Offset::new(5.0, 5.0));
        let up = p.up(ms(30));
        assert_eq!(up.position, Offset::new(5.0, 5.0));
        assert_eq!(up.buttons, PointerButtons::NONE);
        assert!(up.is_end());
        assert!(!mv.is_end());
    }

    #[test]
    fn buttons_bit_ops() {
        let b = PointerButtons::PRIMARY | PointerButtons::SECONDARY;
        assert!(b.contains(PointerButtons::PRIMARY));
        assert!(!b.contains(PointerButtons::TERTIARY));
        assert!(PointerButtons::NONE.is_empty());
        assert_eq!(PointerButtons::MIDDLE, PointerButtons::TERTIARY);
    }

    #[test]
    fn offset_pair_arithmetic() {
        let a = OffsetPair::new(Offset::new(1.0, 2.0), Offset::new(3.0, 4.0));
        let b = OffsetPair::new(Offset::new(1.0, 1.0), Offset::new(1.0, 1.0));
        assert_eq!(a + b - b, a);
        assert_eq!(OffsetPair::ZERO + a, a);
        let e = PointerEvent::moved(PointerId(1), Offset::new(2.0, 2.0), Offset::new(1.0, 0.0), ms(0));
        assert_eq!(OffsetPair::from_event_delta(&e).global, Offset::new(1.0, 0.0));
        assert_eq!(OffsetPair::from_event_position(&e).local, Offset::new(2.0, 2.0));
    }
}
