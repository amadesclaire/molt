//! [`Draggable`], [`LongPressDraggable`] and [`DragTarget`]: Flutter's
//! `drag_target.dart`.
//!
//! A [`Draggable`] carries a value of type `T`. While the user drags it, its
//! `feedback` widget follows the pointer in the nearest [`Overlay`]
//! (Flutter's `_DragAvatar`), and every [`DragTarget`] under the pointer is
//! told about it. A target whose type is `T` (and whose `on_will_accept`
//! agrees) becomes a candidate; others reject it. When the pointer comes up
//! over a target that accepted it, the target's `on_accept` gets the value
//! and the draggable's `on_drag_completed` runs; otherwise
//! `on_draggable_canceled` runs.
//!
//! How it fits molt:
//!
//! - The drag lives in the [`DraggableState`] (Flutter's avatar object is
//!   owned by the recognizer). The overlay entry reads it through a
//!   [`StateHandle`] when it rebuilds, and every pointer move marks the
//!   entry for a rebuild, so nothing is shared.
//! - Targets are found by hit testing the render tree at the pointer:
//!   every [`DragTarget`] builds a translucent pointer box whose widget
//!   carries the target's (type-erased) hooks. The hooks downcast the
//!   value, so a target only accepts data of its own `T`, as Flutter's
//!   `isExpectedDataType` does.
//! - The overlay entry of a running drag is also recorded in an owner
//!   service, so it is removed even if the draggable goes away mid-drag.
//!
//! Differences from Flutter: one drag at a time per draggable
//! (`max_simultaneous_drags` only distinguishes 0, which disables
//! dragging, from any other value); no haptic feedback; the drag anchor is
//! one of two fixed strategies ([`DragAnchor`]); `on_drag_update` gets the
//! detector's [`DragUpdateDetails`] (a long press drag synthesizes them
//! from its move updates).

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use molt_core::{Axis, Offset};
use molt_gestures::{DragStartBehavior, DragUpdateDetails, Velocity};

use crate::context::{BuildCx, Callback, EventCx, StateHandle, ValueCallback, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::extra::IgnorePointer;
use crate::gesture_detector::GestureDetector;
use crate::listener::{HitTestBehavior, RenderPointerListener};
use crate::overlay::{Overlay, OverlayEntry, OverlayEntryId, OverlayHandle};
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget};
use crate::{Positioned, SizedBox};

/// Where the feedback sits relative to the pointer when a drag starts.
/// Flutter's `childDragAnchorStrategy` and `pointerDragAnchorStrategy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DragAnchor {
    /// The feedback starts where the child is, so it looks as if the child
    /// itself was picked up. Flutter's default.
    #[default]
    Child,
    /// The feedback's top left corner sits at the pointer.
    Pointer,
}

/// What [`Draggable::on_drag_end`] reports. Flutter's `DraggableDetails`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraggableDetails {
    /// Whether a target accepted the data.
    pub was_accepted: bool,
    /// The pointer velocity when the drag ended (zero when canceled).
    pub velocity: Velocity,
    /// The global position of the feedback's top left corner.
    pub offset: Offset,
}

/// A value and where the feedback is, for [`DragTarget`] callbacks.
/// Flutter's `DragTargetDetails`.
#[derive(Clone, Debug, PartialEq)]
pub struct DragTargetDetails<T> {
    /// The dragged value.
    pub data: T,
    /// The global position of the feedback's top left corner.
    pub offset: Offset,
}

/// Called when a canceled drag ends, with its velocity and the feedback's
/// global top left corner. Flutter's `DraggableCanceledCallback`.
pub type DraggableCanceledCallback = Rc<dyn Fn(&mut EventCx<'_>, Velocity, Offset)>;

/// Builds a [`DragTarget`]'s child from the candidates it would accept and
/// the data it rejected. Flutter's `DragTargetBuilder`.
pub type DragTargetBuilder<T> = Rc<dyn Fn(&mut BuildCx<'_>, &[T], &[Rc<dyn Any>]) -> Widget>;

/// Decides whether a target accepts a value entering it.
pub type DragTargetWillAccept<T> = Rc<dyn Fn(&mut EventCx<'_>, &DragTargetDetails<T>) -> bool>;

// ---------------------------------------------------------------------------
// Draggable.

/// A widget that can be dragged to a [`DragTarget`], carrying `data`.
/// Flutter's `Draggable`. See the [module docs](self).
pub struct Draggable<T> {
    /// The value handed to the target that accepts the drop.
    pub data: T,
    /// The widget shown when no drag is running.
    pub child: Widget,
    /// The widget that follows the pointer in the overlay.
    pub feedback: Widget,
    /// Shown in place of `child` while a drag runs. `None` keeps `child`.
    pub child_when_dragging: Option<Widget>,
    /// Restricts the feedback's movement to one axis. `None` moves freely.
    pub axis: Option<Axis>,
    /// Which drag direction starts a drag, so a draggable inside a
    /// scrollable lets drags along the other axis scroll. `None` starts
    /// on any direction.
    pub affinity: Option<Axis>,
    /// Where the feedback starts relative to the pointer.
    pub drag_anchor: DragAnchor,
    /// Added to the pointer position when hit testing targets, Flutter's
    /// `feedbackOffset`.
    pub feedback_offset: Offset,
    /// `Some(0)` disables dragging. Other values allow one drag at a time.
    pub max_simultaneous_drags: Option<usize>,
    /// Start on a long press instead of on movement (see
    /// [`LongPressDraggable`]).
    pub long_press: bool,
    /// How the detector hit tests. Default `DeferToChild`.
    pub hit_test_behavior: HitTestBehavior,
    /// A drag started.
    pub on_drag_started: Option<Callback>,
    /// The pointer moved during a drag.
    pub on_drag_update: Option<ValueCallback<DragUpdateDetails>>,
    /// The drag ended, accepted or not.
    pub on_drag_end: Option<ValueCallback<DraggableDetails>>,
    /// The drag ended over a target that accepted it.
    pub on_drag_completed: Option<Callback>,
    /// The drag ended without being accepted.
    pub on_draggable_canceled: Option<DraggableCanceledCallback>,
}

impl<T: Clone> Clone for Draggable<T> {
    fn clone(&self) -> Self {
        Self {
            data: self.data.clone(),
            child: self.child.clone(),
            feedback: self.feedback.clone(),
            child_when_dragging: self.child_when_dragging.clone(),
            axis: self.axis,
            affinity: self.affinity,
            drag_anchor: self.drag_anchor,
            feedback_offset: self.feedback_offset,
            max_simultaneous_drags: self.max_simultaneous_drags,
            long_press: self.long_press,
            hit_test_behavior: self.hit_test_behavior,
            on_drag_started: self.on_drag_started.clone(),
            on_drag_update: self.on_drag_update.clone(),
            on_drag_end: self.on_drag_end.clone(),
            on_drag_completed: self.on_drag_completed.clone(),
            on_draggable_canceled: self.on_draggable_canceled.clone(),
        }
    }
}

impl<T> fmt::Debug for Draggable<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draggable")
            .field("data", &std::any::type_name::<T>())
            .field("axis", &self.axis)
            .field("affinity", &self.affinity)
            .field("drag_anchor", &self.drag_anchor)
            .field("long_press", &self.long_press)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> Draggable<T> {
    /// A draggable showing `child` and dragging `feedback` with `data`.
    pub fn new<M1, M2>(data: T, child: impl IntoWidget<M1>, feedback: impl IntoWidget<M2>) -> Self {
        Self {
            data,
            child: child.into_widget(),
            feedback: feedback.into_widget(),
            child_when_dragging: None,
            axis: None,
            affinity: None,
            drag_anchor: DragAnchor::Child,
            feedback_offset: Offset::ZERO,
            max_simultaneous_drags: None,
            long_press: false,
            hit_test_behavior: HitTestBehavior::DeferToChild,
            on_drag_started: None,
            on_drag_update: None,
            on_drag_end: None,
            on_drag_completed: None,
            on_draggable_canceled: None,
        }
    }

    /// Sets [`child_when_dragging`](Self::child_when_dragging).
    #[must_use]
    pub fn child_when_dragging<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child_when_dragging = Some(child.into_widget());
        self
    }

    /// Sets [`axis`](Self::axis).
    #[must_use]
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = Some(axis);
        self
    }

    /// Sets [`affinity`](Self::affinity).
    #[must_use]
    pub fn affinity(mut self, axis: Axis) -> Self {
        self.affinity = Some(axis);
        self
    }

    /// Sets [`drag_anchor`](Self::drag_anchor).
    #[must_use]
    pub fn drag_anchor(mut self, anchor: DragAnchor) -> Self {
        self.drag_anchor = anchor;
        self
    }

    /// Sets [`feedback_offset`](Self::feedback_offset).
    #[must_use]
    pub fn feedback_offset(mut self, offset: Offset) -> Self {
        self.feedback_offset = offset;
        self
    }

    /// Sets [`max_simultaneous_drags`](Self::max_simultaneous_drags).
    #[must_use]
    pub fn max_simultaneous_drags(mut self, max: usize) -> Self {
        self.max_simultaneous_drags = Some(max);
        self
    }

    /// Sets [`hit_test_behavior`](Self::hit_test_behavior).
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }

    /// Sets [`on_drag_started`](Self::on_drag_started).
    #[must_use]
    pub fn on_drag_started(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_drag_started = Some(Rc::new(f));
        self
    }

    /// Sets [`on_drag_update`](Self::on_drag_update).
    #[must_use]
    pub fn on_drag_update(mut self, f: impl Fn(&mut EventCx<'_>, DragUpdateDetails) + 'static) -> Self {
        self.on_drag_update = Some(Rc::new(f));
        self
    }

    /// Sets [`on_drag_end`](Self::on_drag_end).
    #[must_use]
    pub fn on_drag_end(mut self, f: impl Fn(&mut EventCx<'_>, DraggableDetails) + 'static) -> Self {
        self.on_drag_end = Some(Rc::new(f));
        self
    }

    /// Sets [`on_drag_completed`](Self::on_drag_completed).
    #[must_use]
    pub fn on_drag_completed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_drag_completed = Some(Rc::new(f));
        self
    }

    /// Sets [`on_draggable_canceled`](Self::on_draggable_canceled).
    #[must_use]
    pub fn on_draggable_canceled(mut self, f: impl Fn(&mut EventCx<'_>, Velocity, Offset) + 'static) -> Self {
        self.on_draggable_canceled = Some(Rc::new(f));
        self
    }
}

/// A [`Draggable`] that starts on a long press, so it can sit in a
/// scrollable without stealing its drags. Flutter's `LongPressDraggable`.
/// Configure the inner draggable through [`draggable`](Self::draggable) or
/// [`map`](Self::map).
pub struct LongPressDraggable<T> {
    /// The draggable, with `long_press` set.
    pub draggable: Draggable<T>,
}

impl<T: Clone> Clone for LongPressDraggable<T> {
    fn clone(&self) -> Self {
        Self {
            draggable: self.draggable.clone(),
        }
    }
}

impl<T> fmt::Debug for LongPressDraggable<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LongPressDraggable")
            .field("draggable", &self.draggable)
            .finish()
    }
}

impl<T: Clone + 'static> LongPressDraggable<T> {
    /// A long press draggable showing `child` and dragging `feedback`.
    pub fn new<M1, M2>(data: T, child: impl IntoWidget<M1>, feedback: impl IntoWidget<M2>) -> Self {
        let mut draggable = Draggable::new(data, child, feedback);
        draggable.long_press = true;
        Self { draggable }
    }

    /// Changes the inner draggable with its builder methods.
    #[must_use]
    pub fn map(mut self, f: impl FnOnce(Draggable<T>) -> Draggable<T>) -> Self {
        self.draggable = f(self.draggable);
        self.draggable.long_press = true;
        self
    }
}

impl<T: Clone + 'static> crate::StatelessWidget for LongPressDraggable<T> {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut draggable = self.draggable.clone();
        draggable.long_press = true;
        draggable.into_widget()
    }
}

/// The running drag of a [`Draggable`].
struct ActiveDrag {
    data: Rc<dyn Any>,
    /// The last pointer position, global.
    pointer: Offset,
    /// Feedback origin minus pointer, fixed at the start.
    anchor: Offset,
    feedback: Widget,
    feedback_offset: Offset,
    axis: Option<Axis>,
    /// The marker elements of the targets entered, deepest first.
    entered: Vec<ElementId>,
    /// The entered target that accepted the data.
    active: Option<ElementId>,
    id: u64,
}

impl ActiveDrag {
    /// The feedback's global top left corner. Flutter's `_lastOffset`.
    fn feedback_origin(&self) -> Offset {
        self.pointer + self.anchor
    }
}

/// The state of a [`Draggable`].
pub struct DraggableState<T> {
    widget: Option<Draggable<T>>,
    drag: Option<ActiveDrag>,
}

impl<T> fmt::Debug for DraggableState<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DraggableState")
            .field("dragging", &self.drag.is_some())
            .finish_non_exhaustive()
    }
}

impl<T> DraggableState<T> {
    /// Whether a drag runs.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The global top left corner of the feedback while a drag runs.
    pub fn feedback_offset(&self) -> Option<Offset> {
        self.drag.as_ref().map(ActiveDrag::feedback_origin)
    }
}

impl<T: Clone + 'static> StatefulWidget for Draggable<T> {
    type State = DraggableState<T>;

    fn create_state(&self) -> DraggableState<T> {
        DraggableState {
            widget: None,
            drag: None,
        }
    }
}

impl<T: Clone + 'static> State<Draggable<T>> for DraggableState<T> {
    fn build(&mut self, widget: &Draggable<T>, cx: &mut BuildCx<'_>) -> Widget {
        self.widget = Some(widget.clone());
        let handle: StateHandle<Self> = cx.handle();
        let shown = match (&self.drag, &widget.child_when_dragging) {
            (Some(_), Some(when)) => when.clone(),
            _ => widget.child.clone(),
        };
        if widget.max_simultaneous_drags == Some(0) {
            return shown;
        }
        let detector = GestureDetector::new()
            .behavior(widget.hit_test_behavior)
            .drag_start_behavior(DragStartBehavior::Down);
        let detector = if widget.long_press {
            detector
                .on_long_press_start(move |cx, d| start_drag(cx, handle, d.global_position))
                .on_long_press_move_update(move |cx, d| {
                    let last = handle.read(cx, |s| s.drag.as_ref().map(|d| d.pointer)).flatten();
                    if let Some(last) = last {
                        let details = DragUpdateDetails {
                            source_time_stamp: None,
                            delta: d.global_position - last,
                            primary_delta: None,
                            global_position: d.global_position,
                            local_position: d.local_position,
                        };
                        update_drag(cx, handle, &details);
                    }
                })
                .on_long_press_end(move |cx, d| end_drag(cx, handle, d.velocity, true))
                .on_long_press_cancel(move |cx| end_drag(cx, handle, Velocity::ZERO, false))
        } else {
            match widget.affinity {
                Some(Axis::Horizontal) => detector
                    .on_horizontal_drag_start(move |cx, d| start_drag(cx, handle, d.global_position))
                    .on_horizontal_drag_update(move |cx, d| update_drag(cx, handle, d))
                    .on_horizontal_drag_end(move |cx, d| end_drag(cx, handle, d.velocity, true))
                    .on_horizontal_drag_cancel(move |cx| end_drag(cx, handle, Velocity::ZERO, false)),
                Some(Axis::Vertical) => detector
                    .on_vertical_drag_start(move |cx, d| start_drag(cx, handle, d.global_position))
                    .on_vertical_drag_update(move |cx, d| update_drag(cx, handle, d))
                    .on_vertical_drag_end(move |cx, d| end_drag(cx, handle, d.velocity, true))
                    .on_vertical_drag_cancel(move |cx| end_drag(cx, handle, Velocity::ZERO, false)),
                None => detector
                    .on_pan_start(move |cx, d| start_drag(cx, handle, d.global_position))
                    .on_pan_update(move |cx, d| update_drag(cx, handle, d))
                    .on_pan_end(move |cx, d| end_drag(cx, handle, d.velocity, true))
                    .on_pan_cancel(move |cx| end_drag(cx, handle, Velocity::ZERO, false)),
            }
        };
        detector.child(shown).into_widget()
    }
}

/// Overlay entries of running drags by draggable element, so an entry is
/// removed even when its draggable is gone before the drag ends.
#[derive(Default)]
struct DragOverlays {
    entries: HashMap<ElementId, (OverlayHandle, OverlayEntryId)>,
    next_drag: u64,
}

fn with_drag_overlays<R>(owner: &mut crate::BuildOwner, f: impl FnOnce(&mut DragOverlays) -> R) -> R {
    if let Some(registry) = owner.service_mut::<DragOverlays>() {
        return f(registry);
    }
    let mut registry = DragOverlays::default();
    let out = f(&mut registry);
    owner.insert_service(registry);
    out
}

fn restrict(axis: Option<Axis>, delta: Offset) -> Offset {
    match axis {
        Some(Axis::Horizontal) => Offset::new(delta.dx, 0.0),
        Some(Axis::Vertical) => Offset::new(0.0, delta.dy),
        None => delta,
    }
}

fn start_drag<T: Clone + 'static>(
    cx: &mut EventCx<'_>,
    handle: StateHandle<DraggableState<T>>,
    global: Offset,
) {
    let element = handle.element();
    let Some(widget) = handle
        .read(cx, |s| (s.drag.is_none()).then(|| s.widget.clone()))
        .flatten()
        .flatten()
    else {
        return;
    };
    let anchor = match widget.drag_anchor {
        DragAnchor::Child => {
            let owner = cx.owner();
            owner
                .render_object_of(element)
                .and_then(|id| owner.render_tree().global_rect(id))
                .map_or(Offset::ZERO, |rect| rect.top_left() - global)
        }
        DragAnchor::Pointer => Offset::ZERO,
    };
    let overlay = Overlay::of_element(cx, element);
    let id = with_drag_overlays(cx.owner_mut(), |r| {
        r.next_drag += 1;
        r.next_drag
    });
    if let Some(overlay) = overlay {
        let entry = OverlayEntry::new(move |cx| feedback_entry(cx, handle, overlay));
        let entry_id = overlay.insert(cx, entry);
        with_drag_overlays(cx.owner_mut(), |r| r.entries.insert(element, (overlay, entry_id)));
    }
    let data: Rc<dyn Any> = Rc::new(widget.data.clone());
    handle.set_state(cx, |s| {
        s.drag = Some(ActiveDrag {
            data,
            pointer: global,
            anchor,
            feedback: widget.feedback.clone(),
            feedback_offset: widget.feedback_offset,
            axis: widget.axis,
            entered: Vec::new(),
            active: None,
            id,
        });
    });
    if let Some(f) = &widget.on_drag_started {
        f(cx);
    }
    update_targets(cx, handle);
}

fn update_drag<T: Clone + 'static>(
    cx: &mut EventCx<'_>,
    handle: StateHandle<DraggableState<T>>,
    details: &DragUpdateDetails,
) {
    let moved = handle.read(cx, |s| s.drag.is_some()).unwrap_or(false);
    if !moved {
        return;
    }
    let element = handle.element();
    owner_of_mut(cx).with_state_mut::<DraggableState<T>, _>(element, |s| {
        if let Some(drag) = &mut s.drag {
            drag.pointer += restrict(drag.axis, details.delta);
        }
    });
    if let Some((overlay, entry)) = with_drag_overlays(cx.owner_mut(), |r| r.entries.get(&element).copied()) {
        overlay.mark_needs_build(cx, entry);
    }
    let callback = handle
        .read(cx, |s| s.widget.as_ref().and_then(|w| w.on_drag_update.clone()))
        .flatten();
    if let Some(f) = callback {
        f(cx, *details);
    }
    update_targets(cx, handle);
}

fn end_drag<T: Clone + 'static>(
    cx: &mut EventCx<'_>,
    handle: StateHandle<DraggableState<T>>,
    velocity: Velocity,
    dropped: bool,
) {
    let element = handle.element();
    if let Some((overlay, entry)) = with_drag_overlays(cx.owner_mut(), |r| r.entries.remove(&element)) {
        overlay.remove(cx, entry);
    }
    let Some(drag) = owner_of_mut(cx)
        .with_state_mut::<DraggableState<T>, _>(element, |s| s.drag.take())
        .flatten()
    else {
        return;
    };
    handle.set_state(cx, |_| {});
    let offset = drag.feedback_origin();
    let mut entered = drag.entered.clone();
    let mut was_accepted = false;
    if dropped && let Some(active) = drag.active {
        if let Some(hooks) = target_hooks(cx.owner(), active) {
            hooks.did_drop(cx, drag.id, &drag.data, offset);
        }
        was_accepted = true;
        entered.retain(|&e| e != active);
    }
    for target in entered {
        if let Some(hooks) = target_hooks(cx.owner(), target) {
            hooks.did_leave(cx, drag.id, &drag.data);
        }
    }
    let widget = handle.read(cx, |s| s.widget.clone()).flatten();
    let Some(widget) = widget else {
        return;
    };
    let velocity = if dropped { velocity } else { Velocity::ZERO };
    if let Some(f) = &widget.on_drag_end {
        f(
            cx,
            DraggableDetails {
                was_accepted,
                velocity,
                offset,
            },
        );
    }
    if was_accepted {
        if let Some(f) = &widget.on_drag_completed {
            f(cx);
        }
    } else if let Some(f) = &widget.on_draggable_canceled {
        f(cx, velocity, offset);
    }
}

/// Flutter's `_DragAvatar.updateDrag`: hit tests for targets at the pointer
/// and enters, leaves and moves them.
fn update_targets<T: Clone + 'static>(cx: &mut EventCx<'_>, handle: StateHandle<DraggableState<T>>) {
    let element = handle.element();
    let Some((point, entered, data, id, offset)) = handle
        .read(cx, |s| {
            s.drag.as_ref().map(|d| {
                (
                    d.pointer + d.feedback_offset,
                    d.entered.clone(),
                    Rc::clone(&d.data),
                    d.id,
                    d.feedback_origin(),
                )
            })
        })
        .flatten()
    else {
        return;
    };
    let targets = targets_at(cx.owner(), point);
    let lists_match = !entered.is_empty()
        && targets.len() >= entered.len()
        && targets.iter().zip(&entered).all(|(a, b)| a == b);
    if lists_match {
        for &target in &entered {
            if let Some(hooks) = target_hooks(cx.owner(), target) {
                hooks.did_move(cx, &data, offset);
            }
        }
        return;
    }
    for &target in &entered {
        if let Some(hooks) = target_hooks(cx.owner(), target) {
            hooks.did_leave(cx, id, &data);
        }
    }
    let mut now_entered = Vec::new();
    let mut active = None;
    for target in targets {
        let Some(hooks) = target_hooks(cx.owner(), target) else {
            continue;
        };
        now_entered.push(target);
        if hooks.did_enter(cx, id, &data, offset) {
            active = Some(target);
            break;
        }
    }
    for &target in &now_entered {
        if let Some(hooks) = target_hooks(cx.owner(), target) {
            hooks.did_move(cx, &data, offset);
        }
    }
    owner_of_mut(cx).with_state_mut::<DraggableState<T>, _>(element, |s| {
        if let Some(drag) = &mut s.drag {
            drag.entered = now_entered;
            drag.active = active;
        }
    });
}

/// The drag target markers hit at `global`, deepest first.
fn targets_at(owner: &crate::BuildOwner, global: Offset) -> Vec<ElementId> {
    let tree = owner.render_tree();
    let mut found = Vec::new();
    for entry in &owner.hit_test(global).entries {
        let Some(listener) = tree.object::<RenderPointerListener>(entry.id) else {
            continue;
        };
        let element = listener.element;
        if owner.widget(element).is_some_and(Widget::is::<DragTargetMarker>) && !found.contains(&element) {
            found.push(element);
        }
    }
    found
}

fn target_hooks(owner: &crate::BuildOwner, marker: ElementId) -> Option<Rc<dyn TargetHooks>> {
    owner
        .widget(marker)?
        .downcast_ref::<DragTargetMarker>()
        .map(|m| Rc::clone(&m.hooks))
}

/// The overlay entry showing a drag's feedback.
fn feedback_entry<T: Clone + 'static>(
    cx: &mut BuildCx<'_>,
    handle: StateHandle<DraggableState<T>>,
    overlay: OverlayHandle,
) -> Widget {
    let info = handle
        .read(cx, |s| {
            s.drag.as_ref().map(|d| (d.feedback.clone(), d.feedback_origin()))
        })
        .flatten();
    let Some((feedback, global)) = info else {
        return SizedBox::shrink().into_widget();
    };
    let owner = owner_of(cx);
    let local = owner
        .render_object_of(overlay.element())
        .and_then(|id| owner.render_tree().global_to_local(id, global))
        .unwrap_or(global);
    Positioned::new(IgnorePointer::new().child(feedback))
        .left(local.dx)
        .top(local.dy)
        .into_widget()
}

// ---------------------------------------------------------------------------
// DragTarget.

/// What a draggable tells the targets it passes over. Implemented by the
/// target with its data type, so the draggable needs not know it.
trait TargetHooks {
    /// The drag entered. Returns whether the target accepts the data.
    fn did_enter(&self, cx: &mut EventCx<'_>, drag: u64, data: &Rc<dyn Any>, offset: Offset) -> bool;
    /// The drag left (or ended elsewhere).
    fn did_leave(&self, cx: &mut EventCx<'_>, drag: u64, data: &Rc<dyn Any>);
    /// The drag moved over the target.
    fn did_move(&self, cx: &mut EventCx<'_>, data: &Rc<dyn Any>, offset: Offset);
    /// The drag was dropped on the target, which accepted it.
    fn did_drop(&self, cx: &mut EventCx<'_>, drag: u64, data: &Rc<dyn Any>, offset: Offset);
}

/// A region that receives data dropped from a [`Draggable`] of the same
/// type `T`. Flutter's `DragTarget`. See the [module docs](self).
pub struct DragTarget<T> {
    /// Builds the child from the candidate data (entered and willing to
    /// accept) and the rejected data over the target.
    pub builder: DragTargetBuilder<T>,
    /// Whether to accept a value entering the target. `None` accepts every
    /// value of type `T`.
    pub on_will_accept: Option<DragTargetWillAccept<T>>,
    /// A value was dropped and accepted.
    pub on_accept: Option<ValueCallback<DragTargetDetails<T>>>,
    /// A value left the target, or its drag ended elsewhere. `None` when
    /// the value is not a `T`.
    pub on_leave: Option<ValueCallback<Option<T>>>,
    /// A value of type `T` moved over the target.
    pub on_move: Option<ValueCallback<DragTargetDetails<T>>>,
    /// How the target hit tests. Default `Translucent`, as Flutter's.
    pub hit_test_behavior: HitTestBehavior,
}

impl<T> Clone for DragTarget<T> {
    fn clone(&self) -> Self {
        Self {
            builder: Rc::clone(&self.builder),
            on_will_accept: self.on_will_accept.clone(),
            on_accept: self.on_accept.clone(),
            on_leave: self.on_leave.clone(),
            on_move: self.on_move.clone(),
            hit_test_behavior: self.hit_test_behavior,
        }
    }
}

impl<T> fmt::Debug for DragTarget<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DragTarget")
            .field("data", &std::any::type_name::<T>())
            .field("hit_test_behavior", &self.hit_test_behavior)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> DragTarget<T> {
    /// A target built by `builder`, accepting every value of type `T`.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>, &[T], &[Rc<dyn Any>]) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
            on_will_accept: None,
            on_accept: None,
            on_leave: None,
            on_move: None,
            hit_test_behavior: HitTestBehavior::Translucent,
        }
    }

    /// Sets [`on_will_accept`](Self::on_will_accept) from a test on the
    /// value alone. Flutter's `onWillAccept`.
    #[must_use]
    pub fn on_will_accept(mut self, f: impl Fn(&mut EventCx<'_>, &T) -> bool + 'static) -> Self {
        self.on_will_accept = Some(Rc::new(move |cx, d: &DragTargetDetails<T>| f(cx, &d.data)));
        self
    }

    /// Sets [`on_will_accept`](Self::on_will_accept). Flutter's
    /// `onWillAcceptWithDetails`.
    #[must_use]
    pub fn on_will_accept_with_details(
        mut self,
        f: impl Fn(&mut EventCx<'_>, &DragTargetDetails<T>) -> bool + 'static,
    ) -> Self {
        self.on_will_accept = Some(Rc::new(f));
        self
    }

    /// Sets [`on_accept`](Self::on_accept) from a callback on the value
    /// alone. Flutter's `onAccept`.
    #[must_use]
    pub fn on_accept(mut self, f: impl Fn(&mut EventCx<'_>, T) + 'static) -> Self {
        self.on_accept = Some(Rc::new(move |cx, d: DragTargetDetails<T>| f(cx, d.data)));
        self
    }

    /// Sets [`on_accept`](Self::on_accept). Flutter's
    /// `onAcceptWithDetails`.
    #[must_use]
    pub fn on_accept_with_details(
        mut self,
        f: impl Fn(&mut EventCx<'_>, DragTargetDetails<T>) + 'static,
    ) -> Self {
        self.on_accept = Some(Rc::new(f));
        self
    }

    /// Sets [`on_leave`](Self::on_leave).
    #[must_use]
    pub fn on_leave(mut self, f: impl Fn(&mut EventCx<'_>, Option<T>) + 'static) -> Self {
        self.on_leave = Some(Rc::new(f));
        self
    }

    /// Sets [`on_move`](Self::on_move).
    #[must_use]
    pub fn on_move(mut self, f: impl Fn(&mut EventCx<'_>, DragTargetDetails<T>) + 'static) -> Self {
        self.on_move = Some(Rc::new(f));
        self
    }

    /// Sets [`hit_test_behavior`](Self::hit_test_behavior).
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }
}

/// The state of a [`DragTarget`]: the drags over it.
pub struct DragTargetState<T> {
    candidates: Vec<(u64, T)>,
    rejected: Vec<(u64, Rc<dyn Any>)>,
}

impl<T> fmt::Debug for DragTargetState<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DragTargetState")
            .field("candidates", &self.candidates.len())
            .field("rejected", &self.rejected.len())
            .finish()
    }
}

impl<T: Clone> DragTargetState<T> {
    /// The data over the target that it would accept.
    pub fn candidates(&self) -> Vec<T> {
        self.candidates.iter().map(|(_, d)| d.clone()).collect()
    }

    /// How many drags over the target it rejected.
    pub fn rejected_count(&self) -> usize {
        self.rejected.len()
    }
}

impl<T: Clone + 'static> StatefulWidget for DragTarget<T> {
    type State = DragTargetState<T>;

    fn create_state(&self) -> DragTargetState<T> {
        DragTargetState {
            candidates: Vec::new(),
            rejected: Vec::new(),
        }
    }
}

impl<T: Clone + 'static> State<DragTarget<T>> for DragTargetState<T> {
    fn build(&mut self, widget: &DragTarget<T>, cx: &mut BuildCx<'_>) -> Widget {
        let candidates = self.candidates();
        let rejected: Vec<Rc<dyn Any>> = self.rejected.iter().map(|(_, d)| Rc::clone(d)).collect();
        let child = (widget.builder)(cx, &candidates, &rejected);
        DragTargetMarker {
            hooks: Rc::new(TargetLink {
                handle: cx.handle(),
                widget: widget.clone(),
            }),
            behavior: widget.hit_test_behavior,
            child,
        }
        .into_widget()
    }
}

struct TargetLink<T> {
    handle: StateHandle<DragTargetState<T>>,
    widget: DragTarget<T>,
}

impl<T: Clone + 'static> TargetHooks for TargetLink<T> {
    fn did_enter(&self, cx: &mut EventCx<'_>, drag: u64, data: &Rc<dyn Any>, offset: Offset) -> bool {
        let accepted = match data.downcast_ref::<T>() {
            Some(value) => self.widget.on_will_accept.as_ref().is_none_or(|f| {
                let details = DragTargetDetails {
                    data: value.clone(),
                    offset,
                };
                f(cx, &details)
            }),
            None => false,
        };
        let value = data.downcast_ref::<T>().cloned();
        let data = Rc::clone(data);
        self.handle.set_state(cx, |s| match value {
            Some(value) if accepted => s.candidates.push((drag, value)),
            _ => s.rejected.push((drag, data)),
        });
        accepted
    }

    fn did_leave(&self, cx: &mut EventCx<'_>, drag: u64, data: &Rc<dyn Any>) {
        if !self.handle.set_state(cx, |s| {
            s.candidates.retain(|(d, _)| *d != drag);
            s.rejected.retain(|(d, _)| *d != drag);
        }) {
            return;
        }
        if let Some(f) = &self.widget.on_leave {
            f(cx, data.downcast_ref::<T>().cloned());
        }
    }

    fn did_move(&self, cx: &mut EventCx<'_>, data: &Rc<dyn Any>, offset: Offset) {
        if let (Some(f), Some(value)) = (&self.widget.on_move, data.downcast_ref::<T>()) {
            f(
                cx,
                DragTargetDetails {
                    data: value.clone(),
                    offset,
                },
            );
        }
    }

    fn did_drop(&self, cx: &mut EventCx<'_>, drag: u64, data: &Rc<dyn Any>, offset: Offset) {
        if !self
            .handle
            .set_state(cx, |s| s.candidates.retain(|(d, _)| *d != drag))
        {
            return;
        }
        if let (Some(f), Some(value)) = (&self.widget.on_accept, data.downcast_ref::<T>()) {
            f(
                cx,
                DragTargetDetails {
                    data: value.clone(),
                    offset,
                },
            );
        }
    }
}

/// The hit test box of a [`DragTarget`]: a pointer box whose widget
/// carries the target's hooks.
struct DragTargetMarker {
    hooks: Rc<dyn TargetHooks>,
    behavior: HitTestBehavior,
    child: Widget,
}

impl RenderObjectWidget for DragTargetMarker {
    type Render = RenderPointerListener;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderPointerListener {
        RenderPointerListener::new(cx.element(), self.behavior)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPointerListener>) {
        render.paint_if(|r| r.behavior != self.behavior, |r| r.behavior = self.behavior);
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}

/// Whether `cx`'s owner has a drag overlay entry for `element`; for tests.
#[cfg(test)]
pub(crate) fn has_drag_overlay(cx: &impl crate::context::OwnerContext, element: ElementId) -> bool {
    owner_of(cx)
        .service::<DragOverlays>()
        .is_some_and(|r| r.entries.contains_key(&element))
}
