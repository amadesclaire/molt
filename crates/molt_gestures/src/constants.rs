//! Gesture timing and distance constants, ported from Flutter's
//! `gestures/constants.dart`, plus the per-device slop helpers from
//! `gestures/events.dart` and `gestures/gesture_settings.dart`.
//!
//! Distances are logical pixels, velocities logical pixels per second.

use std::time::Duration;

use crate::events::PointerDeviceKind;

/// How long a tap may last before it counts as a press: the tap recognizer
/// reports tap down after this long even if the arena is undecided.
/// Flutter's `kPressTimeout`.
pub const PRESS_TIMEOUT: Duration = Duration::from_millis(100);

/// Maximum time between a hover and a tap for the tap to count.
/// Flutter's `kHoverTapTimeout`.
pub const HOVER_TAP_TIMEOUT: Duration = Duration::from_millis(150);

/// Maximum distance between a hover and a tap. Flutter's `kHoverTapSlop`.
pub const HOVER_TAP_SLOP: f64 = 20.0;

/// How long a pointer must stay down to start a long press.
/// Flutter's `kLongPressTimeout`.
pub const LONG_PRESS_TIMEOUT: Duration = Duration::from_millis(500);

/// Maximum time from the first tap's up to the second tap's down of a double
/// tap. Flutter's `kDoubleTapTimeout`.
pub const DOUBLE_TAP_TIMEOUT: Duration = Duration::from_millis(300);

/// Minimum time from the first tap's down to the second tap's down of a
/// double tap. Flutter's `kDoubleTapMinTime`.
pub const DOUBLE_TAP_MIN_TIME: Duration = Duration::from_millis(40);

/// How far a pointer may travel before it stops counting as a tap, and the
/// distance a drag must cover before it is accepted. Flutter's `kTouchSlop`.
pub const TOUCH_SLOP: f64 = 18.0;

/// How far a pointer of a double tap may travel while down.
/// Flutter's `kDoubleTapTouchSlop`.
pub const DOUBLE_TAP_TOUCH_SLOP: f64 = TOUCH_SLOP;

/// Maximum distance between the first and second tap of a double tap.
/// Flutter's `kDoubleTapSlop`.
pub const DOUBLE_TAP_SLOP: f64 = 100.0;

/// How long the zoom controls stay visible. Flutter's `kZoomControlsTimeout`.
pub const ZOOM_CONTROLS_TIMEOUT: Duration = Duration::from_secs(3);

/// The touch slop for paging. Flutter's `kPagingTouchSlop`.
pub const PAGING_TOUCH_SLOP: f64 = TOUCH_SLOP * 2.0;

/// How far a pointer must travel before a pan is accepted. Flutter's `kPanSlop`.
pub const PAN_SLOP: f64 = TOUCH_SLOP * 2.0;

/// How much the span between pointers must change before a scale is
/// accepted. Flutter's `kScaleSlop`.
pub const SCALE_SLOP: f64 = TOUCH_SLOP;

/// Touch slop for window edges. Flutter's `kWindowTouchSlop`.
pub const WINDOW_TOUCH_SLOP: f64 = 16.0;

/// Minimum distance a fling must cover. Flutter's `kMinFlingDistance`.
pub const MIN_FLING_DISTANCE: f64 = TOUCH_SLOP;

/// Minimum velocity of a fling. Flutter's `kMinFlingVelocity`.
pub const MIN_FLING_VELOCITY: f64 = 50.0;

/// Fling velocities are clamped to this. Flutter's `kMaxFlingVelocity`.
pub const MAX_FLING_VELOCITY: f64 = 8000.0;

/// Maximum time between the down events of a jump tap.
/// Flutter's `kJumpTapTimeout`.
pub const JUMP_TAP_TIMEOUT: Duration = Duration::from_millis(500);

/// The hit slop of precise pointers (mice). Flutter's `kPrecisePointerHitSlop`.
pub const PRECISE_POINTER_HIT_SLOP: f64 = 1.0;

/// The pan slop of precise pointers. Flutter's `kPrecisePointerPanSlop`.
pub const PRECISE_POINTER_PAN_SLOP: f64 = PRECISE_POINTER_HIT_SLOP * 2.0;

/// The scale slop of precise pointers. Flutter's `kPrecisePointerScaleSlop`.
pub const PRECISE_POINTER_SCALE_SLOP: f64 = PRECISE_POINTER_HIT_SLOP;

/// Per-device gesture settings reported by the platform, Flutter's
/// `DeviceGestureSettings`. In Flutter these come from `MediaQuery`. Here the
/// owner of a recognizer sets them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeviceGestureSettings {
    /// The touch slop of the device, or `None` for the default [`TOUCH_SLOP`].
    pub touch_slop: Option<f64>,
}

impl DeviceGestureSettings {
    /// The pan slop: twice the touch slop, when the touch slop is known.
    pub fn pan_slop(self) -> Option<f64> {
        self.touch_slop.map(|slop| slop * 2.0)
    }
}

/// The distance a pointer of `kind` may travel before it stops counting as a
/// tap. Flutter's `computeHitSlop`.
pub fn compute_hit_slop(kind: PointerDeviceKind, settings: Option<DeviceGestureSettings>) -> f64 {
    match kind {
        PointerDeviceKind::Mouse => PRECISE_POINTER_HIT_SLOP,
        PointerDeviceKind::Stylus
        | PointerDeviceKind::InvertedStylus
        | PointerDeviceKind::Unknown
        | PointerDeviceKind::Touch
        | PointerDeviceKind::Trackpad => settings.and_then(|s| s.touch_slop).unwrap_or(TOUCH_SLOP),
    }
}

/// The distance a pointer of `kind` must travel before a pan is accepted.
/// Flutter's `computePanSlop`.
pub fn compute_pan_slop(kind: PointerDeviceKind, settings: Option<DeviceGestureSettings>) -> f64 {
    match kind {
        PointerDeviceKind::Mouse => PRECISE_POINTER_PAN_SLOP,
        PointerDeviceKind::Stylus
        | PointerDeviceKind::InvertedStylus
        | PointerDeviceKind::Unknown
        | PointerDeviceKind::Touch
        | PointerDeviceKind::Trackpad => settings
            .and_then(DeviceGestureSettings::pan_slop)
            .unwrap_or(PAN_SLOP),
    }
}

/// How much the span between pointers of `kind` must change before a scale
/// is accepted. Flutter's `computeScaleSlop`.
pub fn compute_scale_slop(kind: PointerDeviceKind) -> f64 {
    match kind {
        PointerDeviceKind::Mouse => PRECISE_POINTER_SCALE_SLOP,
        PointerDeviceKind::Stylus
        | PointerDeviceKind::InvertedStylus
        | PointerDeviceKind::Unknown
        | PointerDeviceKind::Touch
        | PointerDeviceKind::Trackpad => SCALE_SLOP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slops_depend_on_device_kind() {
        assert_eq!(compute_hit_slop(PointerDeviceKind::Touch, None), 18.0);
        assert_eq!(compute_hit_slop(PointerDeviceKind::Mouse, None), 1.0);
        assert_eq!(compute_pan_slop(PointerDeviceKind::Touch, None), 36.0);
        assert_eq!(compute_pan_slop(PointerDeviceKind::Mouse, None), 2.0);
        assert_eq!(compute_scale_slop(PointerDeviceKind::Stylus), 18.0);
        assert_eq!(compute_scale_slop(PointerDeviceKind::Mouse), 1.0);
    }

    #[test]
    fn device_settings_override_touch_slops_only() {
        let settings = Some(DeviceGestureSettings {
            touch_slop: Some(10.0),
        });
        assert_eq!(compute_hit_slop(PointerDeviceKind::Touch, settings), 10.0);
        assert_eq!(compute_pan_slop(PointerDeviceKind::Trackpad, settings), 20.0);
        assert_eq!(compute_hit_slop(PointerDeviceKind::Mouse, settings), 1.0);
        assert_eq!(compute_pan_slop(PointerDeviceKind::Mouse, settings), 2.0);
    }
}
