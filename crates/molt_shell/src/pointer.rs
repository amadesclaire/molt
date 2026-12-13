//! Pointer plumbing: turns the shell's raw pointer events into
//! `molt_gestures` [`PointerEvent`]s. Flutter's `PointerEventConverter`
//! plus the bits of the engine's pointer data packet logic the shell
//! needs.
//!
//! - Every contact (a finger touching, a mouse button going down while
//!   none was down) gets a fresh [`PointerId`], as in Flutter, so gesture
//!   recognizers never see one id reused across contacts.
//! - A mouse that moves with no button down hovers. Before its first
//!   event it is added, and leaving the surface removes it.
//! - A change of the mouse's button set while a button stays down is a
//!   move with the new buttons.

use std::collections::HashMap;
use std::time::Duration;

use molt_core::Offset;
use molt_gestures::{PointerButtons, PointerDeviceKind, PointerEvent, PointerEventKind, PointerId};

/// The pointer id the window binding reports the mouse as. Touch id `n`
/// is reported as pointer `n + 1`, so fingers never collide with it.
pub const MOUSE_POINTER: u64 = 0;

/// How far, in logical pixels, a pointer may move and still count as a
/// tap. Flutter's `kTouchSlop`, re-exported from `molt_gestures`.
pub const TAP_SLOP: f64 = molt_gestures::constants::TOUCH_SLOP;

/// What the converter knows about one platform pointer.
#[derive(Clone, Copy, Debug)]
struct Device {
    kind: PointerDeviceKind,
    /// The id of the current contact, or of the hover between contacts.
    id: PointerId,
    position: Offset,
    buttons: PointerButtons,
    /// Whether an added event was sent (mice and styluses that hover).
    added: bool,
    /// The pan-zoom in progress: its total pan so far.
    pan: Option<Offset>,
}

/// Converts platform pointer reports into pointer events.
#[derive(Clone, Debug, Default)]
pub(crate) struct PointerConverter {
    devices: HashMap<u64, Device>,
    next_id: u64,
}

impl PointerConverter {
    fn fresh_id(&mut self) -> PointerId {
        self.next_id += 1;
        PointerId(self.next_id)
    }

    fn device(&mut self, raw: u64, kind: PointerDeviceKind, position: Offset) -> &mut Device {
        let next_id = &mut self.next_id;
        let device = self.devices.entry(raw).or_insert_with(|| {
            *next_id += 1;
            Device {
                kind,
                id: PointerId(*next_id),
                position,
                buttons: PointerButtons::NONE,
                added: false,
                pan: None,
            }
        });
        device.kind = kind;
        device
    }

    /// The mouse (or another hovering device) reports its button set at
    /// `position`. Produces down, move or up as the set changes, with an
    /// added event first if needed.
    pub(crate) fn buttons(
        &mut self,
        raw: u64,
        kind: PointerDeviceKind,
        position: Offset,
        buttons: PointerButtons,
        now: Duration,
    ) -> Vec<PointerEvent> {
        let mut out = self.ensure_added(raw, kind, position, now);
        let was_down = self.devices.get(&raw).is_some_and(|d| !d.buttons.is_empty());
        let is_down = !buttons.is_empty();
        let new_id = (!was_down && is_down).then(|| self.fresh_id());
        let device = self.device(raw, kind, position);
        let delta = position - device.position;
        if delta != Offset::ZERO && was_down {
            // Catch up with the movement before the button change.
            out.push(
                PointerEvent::new(PointerEventKind::Move, device.id, position, now)
                    .with_device(kind)
                    .with_buttons(device.buttons)
                    .with_delta(delta),
            );
        } else if delta != Offset::ZERO && hovers(kind) {
            out.push(
                PointerEvent::new(PointerEventKind::Hover, device.id, position, now)
                    .with_device(kind)
                    .with_delta(delta),
            );
        }
        device.position = position;
        let event = match (was_down, is_down) {
            (false, true) => {
                if let Some(id) = new_id {
                    device.id = id;
                }
                Some(PointerEventKind::Down)
            }
            (true, false) => Some(PointerEventKind::Up),
            (true, true) if device.buttons != buttons => Some(PointerEventKind::Move),
            _ => None,
        };
        device.buttons = buttons;
        if let Some(event_kind) = event {
            out.push(
                PointerEvent::new(event_kind, device.id, position, now)
                    .with_device(kind)
                    .with_buttons(buttons),
            );
        }
        out
    }

    /// A contact began (a finger touched, the primary mouse button went
    /// down).
    pub(crate) fn down(
        &mut self,
        raw: u64,
        kind: PointerDeviceKind,
        position: Offset,
        now: Duration,
    ) -> Vec<PointerEvent> {
        self.buttons(raw, kind, position, PointerButtons::PRIMARY, now)
    }

    /// The pointer moved: a move while down, a hover otherwise (for
    /// devices that hover).
    pub(crate) fn moved(
        &mut self,
        raw: u64,
        kind: PointerDeviceKind,
        position: Offset,
        now: Duration,
    ) -> Vec<PointerEvent> {
        let mut out = self.ensure_added(raw, kind, position, now);
        if !self.devices.contains_key(&raw) && !hovers(kind) {
            // A touch that moves without having touched: nothing to say.
            return out;
        }
        let device = self.device(raw, kind, position);
        let delta = position - device.position;
        device.position = position;
        if !device.buttons.is_empty() {
            out.push(
                PointerEvent::new(PointerEventKind::Move, device.id, position, now)
                    .with_device(kind)
                    .with_buttons(device.buttons)
                    .with_delta(delta),
            );
        } else if hovers(kind) {
            out.push(
                PointerEvent::new(PointerEventKind::Hover, device.id, position, now)
                    .with_device(kind)
                    .with_delta(delta),
            );
        }
        out
    }

    /// A contact ended.
    pub(crate) fn up(
        &mut self,
        raw: u64,
        kind: PointerDeviceKind,
        position: Offset,
        now: Duration,
    ) -> Vec<PointerEvent> {
        if self.devices.get(&raw).is_none_or(|d| d.buttons.is_empty()) {
            return Vec::new();
        }
        let mut out = self.buttons(raw, kind, position, PointerButtons::NONE, now);
        if !hovers(kind) {
            // Touches are gone once they lift.
            self.devices.remove(&raw);
        }
        out.retain(|e| e.kind != PointerEventKind::Hover);
        out
    }

    /// The platform cancelled a contact.
    pub(crate) fn cancel(&mut self, raw: u64, position: Offset, now: Duration) -> Vec<PointerEvent> {
        let Some(device) = self.devices.get_mut(&raw) else {
            return Vec::new();
        };
        if device.buttons.is_empty() {
            return Vec::new();
        }
        device.buttons = PointerButtons::NONE;
        device.position = position;
        let event =
            PointerEvent::new(PointerEventKind::Cancel, device.id, position, now).with_device(device.kind);
        if !hovers(device.kind) {
            self.devices.remove(&raw);
        }
        vec![event]
    }

    /// A hovering device left the surface: removed, unless a contact is
    /// in progress (then it is removed when the contact ends elsewhere).
    pub(crate) fn left(&mut self, raw: u64, now: Duration) -> Vec<PointerEvent> {
        let Some(device) = self.devices.get_mut(&raw) else {
            return Vec::new();
        };
        if !device.added || !device.buttons.is_empty() {
            return Vec::new();
        }
        device.added = false;
        vec![
            PointerEvent::new(PointerEventKind::Removed, device.id, device.position, now)
                .with_device(device.kind),
        ]
    }

    /// A scroll wheel scrolled by `delta` at `position`.
    pub(crate) fn scroll(
        &mut self,
        raw: u64,
        position: Offset,
        delta: Offset,
        now: Duration,
    ) -> Vec<PointerEvent> {
        let kind = PointerDeviceKind::Mouse;
        let mut out = self.moved(raw, kind, position, now);
        let device = self.device(raw, kind, position);
        out.push(
            PointerEvent::new(
                PointerEventKind::Scroll { scroll_delta: delta },
                device.id,
                position,
                now,
            )
            .with_device(kind)
            .with_buttons(device.buttons),
        );
        out
    }

    /// A trackpad pan/zoom began at `position`.
    pub(crate) fn pan_zoom_start(&mut self, raw: u64, position: Offset, now: Duration) -> Vec<PointerEvent> {
        let kind = PointerDeviceKind::Trackpad;
        let id = self.fresh_id();
        let device = self.device(raw, kind, position);
        device.id = id;
        device.position = position;
        device.pan = Some(Offset::ZERO);
        vec![PointerEvent::new(PointerEventKind::PanZoomStart, id, position, now).with_device(kind)]
    }

    /// The trackpad gesture changed: total `pan`, `scale` and `rotation`
    /// since its start.
    pub(crate) fn pan_zoom_update(
        &mut self,
        raw: u64,
        pan: Offset,
        scale: f64,
        rotation: f64,
        now: Duration,
    ) -> Vec<PointerEvent> {
        let Some(device) = self.devices.get_mut(&raw) else {
            return Vec::new();
        };
        let Some(previous) = device.pan else {
            return Vec::new();
        };
        device.pan = Some(pan);
        let pan_delta = pan - previous;
        let kind = PointerEventKind::PanZoomUpdate {
            pan,
            pan_delta,
            local_pan: pan,
            local_pan_delta: pan_delta,
            scale,
            rotation,
        };
        vec![
            PointerEvent::new(kind, device.id, device.position, now).with_device(PointerDeviceKind::Trackpad),
        ]
    }

    /// The trackpad gesture ended.
    pub(crate) fn pan_zoom_end(&mut self, raw: u64, now: Duration) -> Vec<PointerEvent> {
        let Some(device) = self.devices.get_mut(&raw) else {
            return Vec::new();
        };
        if device.pan.take().is_none() {
            return Vec::new();
        }
        vec![
            PointerEvent::new(PointerEventKind::PanZoomEnd, device.id, device.position, now)
                .with_device(PointerDeviceKind::Trackpad),
        ]
    }

    /// Cancels every contact in progress, for example when the window
    /// loses focus.
    pub(crate) fn cancel_all(&mut self, now: Duration) -> Vec<PointerEvent> {
        let mut raws: Vec<u64> = self
            .devices
            .iter()
            .filter(|(_, d)| !d.buttons.is_empty())
            .map(|(&raw, _)| raw)
            .collect();
        raws.sort_unstable();
        let mut out = Vec::new();
        for raw in raws {
            let position = self.devices.get(&raw).map_or(Offset::ZERO, |d| d.position);
            out.extend(self.cancel(raw, position, now));
        }
        out
    }

    /// An added event for a hovering device seen for the first time (or
    /// again after leaving).
    fn ensure_added(
        &mut self,
        raw: u64,
        kind: PointerDeviceKind,
        position: Offset,
        now: Duration,
    ) -> Vec<PointerEvent> {
        if !hovers(kind) {
            return Vec::new();
        }
        let device = self.device(raw, kind, position);
        if device.added {
            return Vec::new();
        }
        device.added = true;
        device.position = position;
        vec![PointerEvent::new(PointerEventKind::Added, device.id, position, now).with_device(kind)]
    }
}

/// Whether the device kind reports position without contact.
fn hovers(kind: PointerDeviceKind) -> bool {
    matches!(
        kind,
        PointerDeviceKind::Mouse | PointerDeviceKind::Stylus | PointerDeviceKind::InvertedStylus
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Duration = Duration::ZERO;

    fn kinds(events: &[PointerEvent]) -> Vec<PointerEventKind> {
        events.iter().map(|e| e.kind).collect()
    }

    #[test]
    fn each_touch_contact_gets_a_fresh_id() {
        let mut c = PointerConverter::default();
        let a = c.down(1, PointerDeviceKind::Touch, Offset::ZERO, T);
        let up = c.up(1, PointerDeviceKind::Touch, Offset::ZERO, T);
        let b = c.down(1, PointerDeviceKind::Touch, Offset::ZERO, T);
        assert_eq!(kinds(&a), [PointerEventKind::Down]);
        assert_eq!(kinds(&up), [PointerEventKind::Up]);
        assert_eq!(a[0].pointer, up[0].pointer);
        assert_ne!(a[0].pointer, b[0].pointer);
        // A touch that moves without touching says nothing.
        assert!(c.moved(9, PointerDeviceKind::Touch, Offset::ZERO, T).is_empty());
    }

    #[test]
    fn the_mouse_is_added_hovers_and_gets_fresh_ids_per_press() {
        let mut c = PointerConverter::default();
        let m = PointerDeviceKind::Mouse;
        let first = c.moved(0, m, Offset::new(5.0, 5.0), T);
        assert_eq!(kinds(&first), [PointerEventKind::Added, PointerEventKind::Hover]);
        let down = c.down(0, m, Offset::new(5.0, 5.0), T);
        assert_eq!(kinds(&down), [PointerEventKind::Down]);
        assert_ne!(down[0].pointer, first[1].pointer);
        let drag = c.moved(0, m, Offset::new(9.0, 5.0), T);
        assert_eq!(kinds(&drag), [PointerEventKind::Move]);
        assert_eq!(drag[0].delta, Offset::new(4.0, 0.0));
        let right = c.buttons(
            0,
            m,
            Offset::new(9.0, 5.0),
            PointerButtons::PRIMARY | PointerButtons::SECONDARY,
            T,
        );
        assert_eq!(kinds(&right), [PointerEventKind::Move]);
        let up = c.buttons(0, m, Offset::new(9.0, 5.0), PointerButtons::NONE, T);
        assert_eq!(kinds(&up), [PointerEventKind::Up]);
        assert_eq!(kinds(&c.left(0, T)), [PointerEventKind::Removed]);
        assert!(c.left(0, T).is_empty());
        let back = c.moved(0, m, Offset::ZERO, T);
        assert_eq!(back[0].kind, PointerEventKind::Added);
    }

    #[test]
    fn cancel_all_cancels_contacts_only() {
        let mut c = PointerConverter::default();
        c.moved(0, PointerDeviceKind::Mouse, Offset::ZERO, T);
        c.down(3, PointerDeviceKind::Touch, Offset::ZERO, T);
        let cancelled = c.cancel_all(T);
        assert_eq!(kinds(&cancelled), [PointerEventKind::Cancel]);
        assert!(c.up(3, PointerDeviceKind::Touch, Offset::ZERO, T).is_empty());
    }

    #[test]
    fn pan_zoom_reports_deltas() {
        let mut c = PointerConverter::default();
        let start = c.pan_zoom_start(7, Offset::new(1.0, 1.0), T);
        assert_eq!(kinds(&start), [PointerEventKind::PanZoomStart]);
        let update = c.pan_zoom_update(7, Offset::new(3.0, 0.0), 1.5, 0.0, T);
        let PointerEventKind::PanZoomUpdate { pan_delta, scale, .. } = update[0].kind else {
            panic!("not an update");
        };
        assert_eq!((pan_delta, scale), (Offset::new(3.0, 0.0), 1.5));
        assert_eq!(kinds(&c.pan_zoom_end(7, T)), [PointerEventKind::PanZoomEnd]);
        assert!(c.pan_zoom_end(7, T).is_empty());
    }
}
