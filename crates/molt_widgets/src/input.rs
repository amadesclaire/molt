//! Pointer input in the [`BuildOwner`]: hit testing, raw pointer dispatch,
//! the gesture system and the mouse tracker.
//!
//! This is the widget-layer half of Flutter's `GestureBinding`,
//! `RendererBinding.dispatchEvent` and `MouseTracker`:
//!
//! - On a down (and a trackpad pan/zoom start) the render tree is hit
//!   tested and the path is kept for the pointer. Raw [`Listener`]
//!   callbacks along the path run first, deepest first, then the
//!   recognizers along the path go to
//!   [`GestureSystem::pointer_down_transformed`], each with its target's
//!   global-to-local transform.
//! - Move, up and cancel go to the kept path and to
//!   [`GestureSystem::pointer_event`]. Hover and scroll signals are hit
//!   tested afresh.
//! - Every returned `(RecognizerId, GestureEvent)` goes to the handler the
//!   owning detector registered, which calls the matching widget callback
//!   with an [`EventCx`], so `set_state` works.
//! - For mouse events, and after every frame, the mouse tracker compares
//!   the [`MouseRegion`]s under the mouse with the previous set and reports
//!   exits and enters.
//!
//! Callbacks and recognizers belong to elements. They are registered when
//! the element's render object is created or updated, and removed when the
//! element is unmounted. Gestures produced by removing a recognizer (a
//! drag cancel, say) are delivered at the end of the build scope.
//!
//! [`Listener`]: crate::Listener
//! [`MouseRegion`]: crate::MouseRegion

use std::any::TypeId;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{Affine, Offset};
use molt_gestures::{
    GestureEvent, GestureEvents, GestureSystem, PointerDeviceKind, PointerEvent, PointerEventKind, PointerId,
    RecognizerId,
};
use molt_render::{HitTestEntry, RenderTree};

use crate::context::EventCx;
use crate::element::ElementId;
use crate::geometry::hit_entry_transform;
use crate::gesture_detector::RecognizerFactory;
use crate::listener::{MouseCursor, RenderMouseRegion, RenderPointerListener};
use crate::owner::BuildOwner;

/// A callback for a raw pointer event, delivered in the receiver's local
/// coordinates.
pub type PointerEventCallback = Rc<dyn Fn(&mut EventCx<'_>, &PointerEvent)>;

/// Turns a recognized gesture into widget callbacks. Returns whether a
/// callback ran.
pub type GestureHandler = Rc<dyn Fn(&mut EventCx<'_>, &GestureEvent) -> bool>;

/// The raw pointer callbacks of a [`Listener`](crate::Listener).
#[derive(Clone, Default)]
#[allow(clippy::struct_field_names)] // Flutter's callback names.
pub(crate) struct ListenerCallbacks {
    pub(crate) on_pointer_down: Option<PointerEventCallback>,
    pub(crate) on_pointer_move: Option<PointerEventCallback>,
    pub(crate) on_pointer_up: Option<PointerEventCallback>,
    pub(crate) on_pointer_cancel: Option<PointerEventCallback>,
    pub(crate) on_pointer_hover: Option<PointerEventCallback>,
    pub(crate) on_pointer_signal: Option<PointerEventCallback>,
    pub(crate) on_pointer_pan_zoom_start: Option<PointerEventCallback>,
    pub(crate) on_pointer_pan_zoom_update: Option<PointerEventCallback>,
    pub(crate) on_pointer_pan_zoom_end: Option<PointerEventCallback>,
}

impl ListenerCallbacks {
    fn for_kind(&self, kind: PointerEventKind) -> Option<&PointerEventCallback> {
        match kind {
            PointerEventKind::Down => self.on_pointer_down.as_ref(),
            PointerEventKind::Move => self.on_pointer_move.as_ref(),
            PointerEventKind::Up => self.on_pointer_up.as_ref(),
            PointerEventKind::Cancel => self.on_pointer_cancel.as_ref(),
            PointerEventKind::Hover => self.on_pointer_hover.as_ref(),
            PointerEventKind::Scroll { .. } => self.on_pointer_signal.as_ref(),
            PointerEventKind::PanZoomStart => self.on_pointer_pan_zoom_start.as_ref(),
            PointerEventKind::PanZoomUpdate { .. } => self.on_pointer_pan_zoom_update.as_ref(),
            PointerEventKind::PanZoomEnd => self.on_pointer_pan_zoom_end.as_ref(),
            PointerEventKind::Added | PointerEventKind::Removed => None,
        }
    }
}

/// The callbacks and cursor of a [`MouseRegion`](crate::MouseRegion).
#[derive(Clone, Default)]
pub(crate) struct MouseRegionData {
    pub(crate) on_enter: Option<PointerEventCallback>,
    pub(crate) on_exit: Option<PointerEventCallback>,
    pub(crate) on_hover: Option<PointerEventCallback>,
    pub(crate) cursor: MouseCursor,
}

/// What one element registered for input.
#[derive(Default)]
struct ElementInput {
    /// Recognizers in the order they get pointers, keyed by factory type.
    recognizers: Vec<(TypeId, RecognizerId)>,
    listener: Option<ListenerCallbacks>,
    mouse: Option<MouseRegionData>,
}

/// One pointer target on a hit test path.
#[derive(Clone, Copy, Debug)]
struct PathEntry {
    element: ElementId,
    /// Global to the target's local coordinates.
    transform: Affine,
}

/// The mouse tracker's state for the mouse.
struct MouseState {
    /// The latest event of the mouse, replayed after frames.
    last_event: PointerEvent,
    /// The regions under the mouse, deepest first, with their transforms.
    regions: Vec<(ElementId, Affine)>,
}

/// The input state of a [`BuildOwner`].
#[derive(Default)]
pub(crate) struct InputState {
    gestures: GestureSystem,
    handlers: HashMap<RecognizerId, GestureHandler>,
    elements: HashMap<ElementId, ElementInput>,
    /// The hit test path of each pointer that is down.
    paths: HashMap<PointerId, Vec<PathEntry>>,
    mouse: Option<MouseState>,
    /// Gestures produced while recognizers were removed during a build.
    pending: Vec<(GestureHandler, GestureEvent)>,
    /// Whether a receiver took the pointer signal being dispatched, the
    /// simple form of Flutter's `PointerSignalResolver`.
    signal_claimed: bool,
}

impl InputState {
    /// Claims the pointer signal being dispatched. True for the first
    /// caller per signal.
    pub(crate) fn claim_pointer_signal(&mut self) -> bool {
        !std::mem::replace(&mut self.signal_claimed, true)
    }
}

/// Which element a pointer target in the render tree belongs to.
fn target_element(tree: &RenderTree, entry: &HitTestEntry) -> Option<ElementId> {
    if let Some(listener) = tree.object::<RenderPointerListener>(entry.id) {
        return Some(listener.element);
    }
    tree.object::<RenderMouseRegion>(entry.id).map(|r| r.element)
}

impl BuildOwner {
    // -----------------------------------------------------------------------
    // Registration, called by the input widgets.

    /// Registers the raw pointer callbacks of `element`.
    pub(crate) fn set_listener(&mut self, element: ElementId, callbacks: ListenerCallbacks) {
        self.input.elements.entry(element).or_default().listener = Some(callbacks);
    }

    /// Registers the mouse region data of `element`.
    pub(crate) fn set_mouse_region(&mut self, element: ElementId, data: MouseRegionData) {
        self.input.elements.entry(element).or_default().mouse = Some(data);
    }

    /// Makes `element`'s recognizers match `factories`, in order: a
    /// recognizer of the same factory type is kept and reconfigured, new
    /// ones are added, and those no factory asks for any more are removed.
    /// Flutter's `RawGestureDetectorState._syncAll`.
    pub(crate) fn sync_recognizers(&mut self, element: ElementId, factories: &[RecognizerFactory]) {
        let input = &mut self.input;
        let mut old = std::mem::take(&mut input.elements.entry(element).or_default().recognizers);
        let mut new = Vec::with_capacity(factories.len());
        for factory in factories {
            let id = match old.iter().position(|(key, _)| *key == factory.key) {
                Some(index) => old.remove(index).1,
                None => input.gestures.add_recognizer((factory.create)()),
            };
            (factory.configure)(&mut input.gestures, id);
            input.handlers.insert(id, Rc::clone(&factory.handler));
            new.push((factory.key, id));
        }
        input.elements.entry(element).or_default().recognizers = new;
        for (_, id) in old {
            self.remove_recognizer_deferred(id);
        }
    }

    /// The recognizers of `element`, in the order they get pointers.
    pub fn recognizers_of(&self, element: ElementId) -> Vec<RecognizerId> {
        self.input
            .elements
            .get(&element)
            .map(|input| input.recognizers.iter().map(|(_, id)| *id).collect())
            .unwrap_or_default()
    }

    /// Removes a recognizer and queues the gestures that produces.
    fn remove_recognizer_deferred(&mut self, id: RecognizerId) {
        let handler = self.input.handlers.remove(&id);
        let events = self.input.gestures.remove_recognizer(id);
        for (rid, event) in events {
            let handler = if rid == id {
                handler.clone()
            } else {
                self.input.handlers.get(&rid).cloned()
            };
            if let Some(handler) = handler {
                self.input.pending.push((handler, event));
            }
        }
    }

    /// Forgets everything `element` registered. Called when it unmounts.
    pub(crate) fn input_element_unmounted(&mut self, element: ElementId) {
        let Some(input) = self.input.elements.remove(&element) else {
            return;
        };
        for (_, id) in input.recognizers {
            self.remove_recognizer_deferred(id);
        }
    }

    /// Delivers the gestures queued while recognizers were removed.
    pub(crate) fn flush_pending_gestures(&mut self) -> usize {
        let pending = std::mem::take(&mut self.input.pending);
        let mut ran = 0;
        for (handler, event) in pending {
            if handler(&mut EventCx::new(self), &event) {
                ran += 1;
            }
        }
        ran
    }

    // -----------------------------------------------------------------------
    // Dispatch.

    /// Handles one pointer event, Flutter's `GestureBinding.handlePointerEvent`
    /// followed by the mouse tracker update. Returns how many widget
    /// callbacks ran. State changes take effect at the next
    /// [`pump`](Self::pump).
    ///
    /// Event time stamps drive the gesture clock, together with
    /// [`advance_time`](Self::advance_time). Every down needs a fresh
    /// [`PointerId`], as in Flutter.
    pub fn handle_pointer_event(&mut self, event: PointerEvent) -> usize {
        let mut ran = 0;
        let is_mouse = event.device == PointerDeviceKind::Mouse;
        match event.kind {
            PointerEventKind::Down | PointerEventKind::PanZoomStart => {
                let path = self.hit_path(event.position);
                if is_mouse {
                    ran += self.update_mouse(&event, Some(&path));
                }
                ran += self.dispatch_raw(&event, &path);
                let targets: Vec<(RecognizerId, Option<Affine>)> = path
                    .iter()
                    .filter_map(|entry| {
                        let input = self.input.elements.get(&entry.element)?;
                        Some(
                            input
                                .recognizers
                                .iter()
                                .map(|(_, id)| (*id, Some(entry.transform)))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .flatten()
                    .collect();
                self.input.paths.insert(event.pointer, path);
                let out = self.input.gestures.pointer_down_transformed(&event, &targets);
                ran += self.run_gestures(out);
            }
            PointerEventKind::Move
            | PointerEventKind::Up
            | PointerEventKind::Cancel
            | PointerEventKind::PanZoomUpdate { .. }
            | PointerEventKind::PanZoomEnd => {
                if is_mouse && matches!(event.kind, PointerEventKind::Move | PointerEventKind::Up) {
                    ran += self.update_mouse(&event, None);
                }
                let path = if event.is_end() {
                    self.input.paths.remove(&event.pointer)
                } else {
                    self.input.paths.get(&event.pointer).cloned()
                };
                if let Some(path) = path {
                    ran += self.dispatch_raw(&event, &path);
                }
                let out = self.input.gestures.pointer_event(&event);
                ran += self.run_gestures(out);
            }
            PointerEventKind::Hover => {
                let path = self.hit_path(event.position);
                if is_mouse {
                    ran += self.update_mouse(&event, Some(&path));
                }
                ran += self.dispatch_raw(&event, &path);
                let out = self.input.gestures.advance_time(event.time_stamp);
                ran += self.run_gestures(out);
            }
            PointerEventKind::Scroll { .. } => {
                let path = self.hit_path(event.position);
                self.input.signal_claimed = false;
                ran += self.dispatch_raw(&event, &path);
                self.input.signal_claimed = false;
            }
            PointerEventKind::Added => {
                if is_mouse {
                    ran += self.update_mouse(&event, None);
                }
            }
            PointerEventKind::Removed => {
                if is_mouse {
                    ran += self.update_mouse(&event, Some(&[]));
                    self.input.mouse = None;
                }
            }
        }
        self.after_input();
        ran
    }

    /// Moves the gesture clock to `now` and fires every gesture timer due
    /// by then (long press, double tap timeout, tap down delay). Returns
    /// how many widget callbacks ran.
    pub fn advance_time(&mut self, now: Duration) -> usize {
        let out = self.input.gestures.advance_time(now);
        let ran = self.run_gestures(out);
        self.after_input();
        ran
    }

    /// When the next gesture timer is due, so a shell can wake up then and
    /// call [`advance_time`](Self::advance_time).
    pub fn next_gesture_deadline(&self) -> Option<Duration> {
        self.input.gestures.next_deadline()
    }

    /// The gesture system, for inspection.
    pub fn gesture_system(&self) -> &GestureSystem {
        &self.input.gestures
    }

    /// The cursor the mouse should show: that of the deepest
    /// [`MouseRegion`](crate::MouseRegion) under the mouse that does not
    /// defer, else [`MouseCursor::Basic`]. Flutter's
    /// `MouseCursorManager`.
    pub fn mouse_cursor(&self) -> MouseCursor {
        let Some(mouse) = &self.input.mouse else {
            return MouseCursor::Basic;
        };
        mouse
            .regions
            .iter()
            .filter_map(|(element, _)| self.input.elements.get(element)?.mouse.as_ref())
            .map(|data| data.cursor)
            .find(|cursor| *cursor != MouseCursor::Defer)
            .unwrap_or(MouseCursor::Basic)
    }

    /// Whether the mouse is over a region, as last tracked.
    pub fn is_mouse_tracked(&self) -> bool {
        self.input.mouse.is_some()
    }

    /// Re-checks the regions under a still mouse after a frame, so regions
    /// that moved, appeared or disappeared under it get enter and exit.
    /// Flutter's `MouseTracker` post-frame check.
    pub(crate) fn post_frame_mouse_check(&mut self) -> usize {
        let Some(event) = self.input.mouse.as_ref().map(|m| m.last_event) else {
            return 0;
        };
        self.update_mouse(&event, None)
    }

    /// The pointer targets hit at `position`, deepest first.
    fn hit_path(&self, position: Offset) -> Vec<PathEntry> {
        let result = self.hit_test(position);
        result
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let element = target_element(&self.render, entry)?;
                Some(PathEntry {
                    element,
                    transform: hit_entry_transform(&result, index, position),
                })
            })
            .collect()
    }

    /// Calls the raw callbacks of the targets on `path` for `event`.
    fn dispatch_raw(&mut self, event: &PointerEvent, path: &[PathEntry]) -> usize {
        let mut calls: Vec<(ElementId, PointerEventCallback, PointerEvent)> = Vec::new();
        for entry in path {
            let Some(input) = self.input.elements.get(&entry.element) else {
                continue;
            };
            let local = event.transformed(Some(entry.transform));
            if let Some(callback) = input.listener.as_ref().and_then(|l| l.for_kind(event.kind)) {
                calls.push((entry.element, Rc::clone(callback), local));
            }
            if event.kind == PointerEventKind::Hover
                && let Some(callback) = input.mouse.as_ref().and_then(|m| m.on_hover.as_ref())
            {
                calls.push((entry.element, Rc::clone(callback), local));
            }
        }
        let ran = calls.len();
        for (element, callback, local) in calls {
            callback(&mut EventCx::for_element(self, element), &local);
        }
        ran
    }

    /// Calls the handlers of recognized gestures, in order.
    fn run_gestures(&mut self, events: GestureEvents) -> usize {
        let mut ran = 0;
        for (id, event) in events {
            let Some(handler) = self.input.handlers.get(&id).cloned() else {
                continue;
            };
            let owner_element = self
                .input
                .elements
                .iter()
                .find(|(_, input)| input.recognizers.iter().any(|(_, r)| *r == id))
                .map(|(e, _)| *e);
            let mut cx = match owner_element {
                Some(element) => EventCx::for_element(self, element),
                None => EventCx::new(self),
            };
            if handler(&mut cx, &event) {
                ran += 1;
            }
        }
        ran
    }

    /// The mouse tracker: compares the regions under the mouse (from `path`
    /// or a fresh hit test) with the previous ones and reports exits
    /// (deepest first) and enters (outermost first). Flutter's
    /// `MouseTracker._handleDeviceUpdateMouseEvents`.
    fn update_mouse(&mut self, event: &PointerEvent, path: Option<&[PathEntry]>) -> usize {
        let fresh;
        let path = if let Some(path) = path {
            path
        } else {
            fresh = self.hit_path(event.position);
            &fresh
        };
        let next: Vec<(ElementId, Affine)> = path
            .iter()
            .filter(|entry| {
                self.input
                    .elements
                    .get(&entry.element)
                    .is_some_and(|input| input.mouse.is_some())
            })
            .map(|entry| (entry.element, entry.transform))
            .collect();
        let previous = match self.input.mouse.take() {
            Some(state) => state.regions,
            None => Vec::new(),
        };
        self.input.mouse = Some(MouseState {
            last_event: *event,
            regions: next.clone(),
        });
        let mut calls: Vec<(ElementId, PointerEventCallback, PointerEvent)> = Vec::new();
        for (element, transform) in &previous {
            if next.iter().any(|(e, _)| e == element) {
                continue;
            }
            if let Some(callback) = self
                .input
                .elements
                .get(element)
                .and_then(|input| input.mouse.as_ref()?.on_exit.clone())
            {
                calls.push((*element, callback, event.transformed(Some(*transform))));
            }
        }
        for (element, transform) in next.iter().rev() {
            if previous.iter().any(|(e, _)| e == element) {
                continue;
            }
            if let Some(callback) = self
                .input
                .elements
                .get(element)
                .and_then(|input| input.mouse.as_ref()?.on_enter.clone())
            {
                calls.push((*element, callback, event.transformed(Some(*transform))));
            }
        }
        let ran = calls.len();
        for (element, callback, local) in calls {
            callback(&mut EventCx::for_element(self, element), &local);
        }
        ran
    }
}
