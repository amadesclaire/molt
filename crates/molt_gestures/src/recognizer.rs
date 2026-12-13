//! The recognizer protocol, ported from Flutter's `gestures/recognizer.dart`.
//!
//! A recognizer is a plain value implementing [`GestureRecognizer`]. Its
//! owner (normally [`GestureSystem`](crate::GestureSystem)) calls it with
//! pointer events, arena results and the current time. The recognizer talks
//! back through a [`RecognizerCx`]: it joins arenas, resolves them, routes
//! pointers to itself and emits [`GestureEvent`]s.
//!
//! # Arena results and re-entrancy
//!
//! In Flutter, resolving an arena entry calls `acceptGesture` and
//! `rejectGesture` synchronously, on the resolving recognizer too. Here,
//! [`RecognizerCx::resolve`] returns the outcomes and the recognizer passes
//! them to [`dispatch_outcomes`], which calls the recognizer's own
//! `accept_gesture`/`reject_gesture` for outcomes addressed to it and
//! [`RecognizerCx::deliver`] for the others. Delivery to another recognizer
//! happens immediately, depth first, which reproduces Flutter's call order.
//! The one case molt cannot reproduce is an outcome addressed to a recognizer
//! that is already on the call stack (A resolves, B's handler resolves
//! something that notifies A). Such an outcome is delivered as soon as that
//! recognizer's current call returns.

use std::any::Any;
use std::fmt::Debug;
use std::time::Duration;

use molt_core::Affine;
use molt_core::slotmap::{Key, KeyData};

use crate::arena::{ArenaEntry, ArenaMemberId, ArenaOutcome, ArenaOutcomeKind, GestureDisposition};
use crate::constants::DeviceGestureSettings;
use crate::details::GestureEvent;
use crate::events::{PointerButtons, PointerDeviceKind, PointerEvent, PointerId};
use crate::router::{Core, RecognizerId};

/// A gesture recognizer: a state machine fed pointer events, arena results
/// and timeouts. Flutter's `GestureRecognizer` and `GestureArenaMember`.
///
/// Timers are deadlines: [`next_deadline`](Self::next_deadline) reports the
/// absolute time of the earliest pending timer, and the owner calls
/// [`handle_timeout`](Self::handle_timeout) once the clock reaches it.
pub trait GestureRecognizer: Any + Debug {
    /// A pointer went down on this recognizer's target. Flutter's
    /// `addPointer`, called during hit-test dispatch before the event is
    /// routed. The event is already transformed to the target's coordinates.
    fn add_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>);

    /// A trackpad pan/zoom started on this recognizer's target. Flutter's
    /// `addPointerPanZoom`. Most recognizers ignore it.
    fn add_pointer_pan_zoom(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
        let _ = (event, cx);
    }

    /// An event for a pointer this recognizer routes to itself.
    /// Flutter's `handleEvent`.
    fn handle_event(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>);

    /// This recognizer won the arena for `pointer`. Flutter's `acceptGesture`.
    fn accept_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>);

    /// This recognizer lost the arena for `pointer`. Flutter's `rejectGesture`.
    fn reject_gesture(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>);

    /// The clock reached `now`; fire every timer due at or before it.
    fn handle_timeout(&mut self, now: Duration, cx: &mut RecognizerCx<'_>) {
        let _ = (now, cx);
    }

    /// The absolute time of the earliest pending timer.
    fn next_deadline(&self) -> Option<Duration> {
        None
    }

    /// The recognizer is going away: leave every arena and route. Flutter's
    /// `dispose`. Events emitted here are still returned to the owner.
    fn dispose(&mut self, cx: &mut RecognizerCx<'_>);
}

/// What a recognizer can do while it handles a call: use the arena, route
/// pointers to itself and emit gesture events.
pub struct RecognizerCx<'a> {
    pub(crate) core: &'a mut Core,
    pub(crate) id: RecognizerId,
}

impl Debug for RecognizerCx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecognizerCx").field("id", &self.id).finish_non_exhaustive()
    }
}

impl RecognizerCx<'_> {
    /// The id of the recognizer being called.
    pub fn recognizer_id(&self) -> RecognizerId {
        self.id
    }

    /// The arena member id of the recognizer being called.
    pub fn member(&self) -> ArenaMemberId {
        member_for(self.id)
    }

    /// Emits a recognized gesture, tagged with this recognizer's id.
    pub fn emit(&mut self, event: GestureEvent) {
        self.core.output.push((self.id, event));
    }

    /// Joins the arena for `pointer`.
    pub fn add_to_arena(&mut self, pointer: PointerId) -> ArenaEntry {
        let member = self.member();
        self.core.arena.add(pointer, member)
    }

    /// Resolves an arena entry. Pass the result to [`dispatch_outcomes`].
    pub fn resolve(&mut self, entry: ArenaEntry, disposition: GestureDisposition) -> Vec<ArenaOutcome> {
        self.core.arena.resolve_entry(entry, disposition)
    }

    /// Holds the arena for `pointer`, see
    /// [`GestureArenaManager::hold`](crate::GestureArenaManager::hold).
    pub fn hold(&mut self, pointer: PointerId) {
        self.core.arena.hold(pointer);
    }

    /// Releases the arena for `pointer`. Pass the result to [`dispatch_outcomes`].
    pub fn release(&mut self, pointer: PointerId) -> Vec<ArenaOutcome> {
        self.core.arena.release(pointer)
    }

    /// Routes later events of `pointer` to this recognizer, transformed by
    /// `transform`. Flutter's `PointerRouter.addRoute`. Adding an existing
    /// route keeps the first transform.
    pub fn add_route(&mut self, pointer: PointerId, transform: Option<Affine>) {
        let routes = self.core.routes.entry(pointer).or_default();
        if !routes.iter().any(|(id, _)| *id == self.id) {
            routes.push((self.id, transform));
        }
    }

    /// Stops routing `pointer` to this recognizer. Flutter's `removeRoute`.
    pub fn remove_route(&mut self, pointer: PointerId) {
        if let Some(routes) = self.core.routes.get_mut(&pointer) {
            routes.retain(|(id, _)| *id != self.id);
            if routes.is_empty() {
                self.core.routes.remove(&pointer);
            }
        }
    }

    /// Delivers an outcome addressed to another recognizer now.
    pub fn deliver(&mut self, outcome: ArenaOutcome) {
        self.core.deliver(outcome);
    }
}

/// The arena member id of a recognizer.
pub(crate) fn member_for(id: RecognizerId) -> ArenaMemberId {
    ArenaMemberId(id.data().as_ffi())
}

/// The recognizer behind an arena member id.
pub(crate) fn recognizer_for(member: ArenaMemberId) -> RecognizerId {
    RecognizerId::from(KeyData::from_ffi(member.0))
}

/// Delivers arena outcomes in order: outcomes for the calling recognizer go
/// to `recognizer`, the others to their recognizers through `cx`.
pub fn dispatch_outcomes<R: GestureRecognizer + ?Sized>(
    recognizer: &mut R,
    outcomes: Vec<ArenaOutcome>,
    cx: &mut RecognizerCx<'_>,
) {
    let me = cx.member();
    for outcome in outcomes {
        if outcome.member == me {
            match outcome.kind {
                ArenaOutcomeKind::Accepted => recognizer.accept_gesture(outcome.pointer, cx),
                ArenaOutcomeKind::Rejected => recognizer.reject_gesture(outcome.pointer, cx),
            }
        } else {
            cx.deliver(outcome);
        }
    }
}

/// Settings every recognizer has. In Flutter these are constructor
/// arguments of `GestureRecognizer` and `gestureSettings`.
#[derive(Clone, Debug)]
pub struct RecognizerSettings {
    /// Device kinds to track, `None` for all. Flutter's `supportedDevices`.
    pub supported_devices: Option<Vec<PointerDeviceKind>>,
    /// Which button combinations to track. Flutter's `allowedButtonsFilter`.
    pub allowed_buttons_filter: fn(PointerButtons) -> bool,
    /// Device-specific slops. Flutter's `gestureSettings`.
    pub gesture_settings: Option<DeviceGestureSettings>,
}

impl RecognizerSettings {
    /// All devices, the given button filter, default slops.
    pub fn with_filter(allowed_buttons_filter: fn(PointerButtons) -> bool) -> Self {
        Self {
            supported_devices: None,
            allowed_buttons_filter,
            gesture_settings: None,
        }
    }

    /// Flutter's `GestureRecognizer.isPointerAllowed`: the device is
    /// supported and the buttons pass the filter.
    pub fn is_pointer_allowed(&self, event: &PointerEvent) -> bool {
        self.is_device_supported(event.device) && (self.allowed_buttons_filter)(event.buttons)
    }

    /// Flutter's `isPointerPanZoomAllowed`: the device is supported.
    pub fn is_pointer_pan_zoom_allowed(&self, event: &PointerEvent) -> bool {
        self.is_device_supported(event.device)
    }

    fn is_device_supported(&self, kind: PointerDeviceKind) -> bool {
        self.supported_devices.as_ref().is_none_or(|kinds| kinds.contains(&kind))
    }
}

impl Default for RecognizerSettings {
    fn default() -> Self {
        Self::with_filter(accept_all_buttons)
    }
}

/// A button filter that allows everything. Flutter's default filter.
pub fn accept_all_buttons(_buttons: PointerButtons) -> bool {
    true
}

/// A button filter that allows only the primary button. The default of the
/// drag and double tap recognizers.
pub fn accept_primary_button_only(buttons: PointerButtons) -> bool {
    buttons == PointerButtons::PRIMARY
}

/// When a drag reports its start. Flutter's `DragStartBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DragStartBehavior {
    /// Start at the position where the pointer went down. The movement made
    /// before the drag won the arena arrives as a first update.
    Down,
    /// Start at the position where the drag won the arena, dropping the slop.
    #[default]
    Start,
}

/// Flutter's `GestureRecognizerState`, the state of a primary-pointer
/// recognizer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum PrimaryState {
    #[default]
    Ready,
    Possible,
    Defunct,
}

// ---------------------------------------------------------------------------
// OneSequenceGestureRecognizer

/// The bookkeeping of Flutter's `OneSequenceGestureRecognizer`: the arena
/// entry per pointer and the set of routed pointers.
#[derive(Clone, Debug, Default)]
pub(crate) struct OneSequenceState {
    entries: Vec<(PointerId, ArenaEntry)>,
    tracked: Vec<PointerId>,
}

impl OneSequenceState {
    pub(crate) fn is_tracking(&self, pointer: PointerId) -> bool {
        self.tracked.contains(&pointer)
    }
}

/// Flutter's `OneSequenceGestureRecognizer` as a trait over a recognizer
/// that embeds a [`OneSequenceState`].
pub(crate) trait OneSequence: GestureRecognizer + Sized {
    fn one_sequence(&mut self) -> &mut OneSequenceState;

    /// Called when the last tracked pointer stops being tracked.
    fn did_stop_tracking_last_pointer(&mut self, pointer: PointerId, cx: &mut RecognizerCx<'_>);

    /// Resolves every arena entry. Overridable, as in Flutter.
    fn resolve(&mut self, disposition: GestureDisposition, cx: &mut RecognizerCx<'_>) {
        resolve_all(self, disposition, cx);
    }
}

/// `OneSequenceGestureRecognizer.resolve`: resolve and forget every entry.
pub(crate) fn resolve_all<R: OneSequence>(r: &mut R, disposition: GestureDisposition, cx: &mut RecognizerCx<'_>) {
    let entries = std::mem::take(&mut r.one_sequence().entries);
    for (_, entry) in entries {
        let outcomes = cx.resolve(entry, disposition);
        dispatch_outcomes(r, outcomes, cx);
    }
}

/// `resolvePointer`: resolve and forget one entry.
pub(crate) fn resolve_pointer<R: OneSequence>(
    r: &mut R,
    pointer: PointerId,
    disposition: GestureDisposition,
    cx: &mut RecognizerCx<'_>,
) {
    let state = r.one_sequence();
    let Some(index) = state.entries.iter().position(|(p, _)| *p == pointer) else {
        return;
    };
    let (_, entry) = state.entries.remove(index);
    let outcomes = cx.resolve(entry, disposition);
    dispatch_outcomes(r, outcomes, cx);
}

/// `startTrackingPointer`: route the pointer here and join its arena.
pub(crate) fn start_tracking_pointer<R: OneSequence>(
    r: &mut R,
    pointer: PointerId,
    transform: Option<Affine>,
    cx: &mut RecognizerCx<'_>,
) {
    cx.add_route(pointer, transform);
    let entry = cx.add_to_arena(pointer);
    let state = r.one_sequence();
    if !state.tracked.contains(&pointer) {
        state.tracked.push(pointer);
    }
    if let Some(slot) = state.entries.iter_mut().find(|(p, _)| *p == pointer) {
        slot.1 = entry;
    } else {
        state.entries.push((pointer, entry));
    }
}

/// `stopTrackingPointer`: stop routing the pointer, and call
/// `did_stop_tracking_last_pointer` when it was the last one.
pub(crate) fn stop_tracking_pointer<R: OneSequence>(r: &mut R, pointer: PointerId, cx: &mut RecognizerCx<'_>) {
    let state = r.one_sequence();
    let Some(index) = state.tracked.iter().position(|&p| p == pointer) else {
        return;
    };
    state.tracked.remove(index);
    let now_empty = state.tracked.is_empty();
    cx.remove_route(pointer);
    if now_empty {
        r.did_stop_tracking_last_pointer(pointer, cx);
    }
}

/// `stopTrackingIfPointerNoLongerDown`.
pub(crate) fn stop_tracking_if_pointer_no_longer_down<R: OneSequence>(
    r: &mut R,
    event: &PointerEvent,
    cx: &mut RecognizerCx<'_>,
) {
    if event.is_end() {
        stop_tracking_pointer(r, event.pointer, cx);
    }
}

/// `OneSequenceGestureRecognizer.dispose`: reject everything and drop the
/// routes, without calling `did_stop_tracking_last_pointer`.
pub(crate) fn dispose_one_sequence<R: OneSequence>(r: &mut R, cx: &mut RecognizerCx<'_>) {
    r.resolve(GestureDisposition::Rejected, cx);
    let tracked = std::mem::take(&mut r.one_sequence().tracked);
    for pointer in tracked {
        cx.remove_route(pointer);
    }
}

// ---------------------------------------------------------------------------
// PrimaryPointerGestureRecognizer

/// Configuration of Flutter's `PrimaryPointerGestureRecognizer`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PrimaryConfig {
    pub deadline: Option<Duration>,
    pub pre_accept_slop_tolerance: Option<f64>,
    pub post_accept_slop_tolerance: Option<f64>,
}

/// State of Flutter's `PrimaryPointerGestureRecognizer`.
#[derive(Clone, Debug, Default)]
pub(crate) struct PrimaryPointerState {
    pub state: PrimaryState,
    pub primary_pointer: Option<PointerId>,
    pub initial_position: Option<crate::events::OffsetPair>,
    pub gesture_accepted: bool,
    /// When the deadline fires, and the down event it fires with.
    pub timer: Option<(Duration, PointerEvent)>,
}

/// Flutter's `PrimaryPointerGestureRecognizer`: tracks the first pointer,
/// rejects when it moves past the slop, and has one optional deadline.
pub(crate) trait PrimaryPointer: OneSequence {
    fn primary_config(&self) -> PrimaryConfig;
    fn primary(&mut self) -> &mut PrimaryPointerState;
    fn handle_primary_pointer(&mut self, event: &PointerEvent, cx: &mut RecognizerCx<'_>);
    fn did_exceed_deadline(&mut self, down: &PointerEvent, cx: &mut RecognizerCx<'_>);
}

/// `PrimaryPointerGestureRecognizer.addAllowedPointer`.
pub(crate) fn primary_add_allowed_pointer<R: PrimaryPointer>(
    r: &mut R,
    event: &PointerEvent,
    cx: &mut RecognizerCx<'_>,
) {
    start_tracking_pointer(r, event.pointer, event.transform, cx);
    let deadline = r.primary_config().deadline;
    let p = r.primary();
    if p.state == PrimaryState::Ready {
        p.state = PrimaryState::Possible;
        p.primary_pointer = Some(event.pointer);
        p.initial_position = Some(crate::events::OffsetPair::from_event_position(event));
        if let Some(deadline) = deadline {
            p.timer = Some((event.time_stamp + deadline, *event));
        }
    }
}

/// `PrimaryPointerGestureRecognizer.handleEvent`.
pub(crate) fn primary_handle_event<R: PrimaryPointer>(r: &mut R, event: &PointerEvent, cx: &mut RecognizerCx<'_>) {
    let config = r.primary_config();
    let p = r.primary();
    if p.state == PrimaryState::Possible && p.primary_pointer == Some(event.pointer) {
        let distance = p
            .initial_position
            .map_or(0.0, |initial| (event.position - initial.global).distance());
        let pre = !p.gesture_accepted && config.pre_accept_slop_tolerance.is_some_and(|t| distance > t);
        let post = p.gesture_accepted && config.post_accept_slop_tolerance.is_some_and(|t| distance > t);
        if event.kind == crate::events::PointerEventKind::Move && (pre || post) {
            r.resolve(GestureDisposition::Rejected, cx);
            if let Some(primary) = r.primary().primary_pointer {
                stop_tracking_pointer(r, primary, cx);
            }
        } else {
            r.handle_primary_pointer(event, cx);
        }
    }
    stop_tracking_if_pointer_no_longer_down(r, event, cx);
}

/// `PrimaryPointerGestureRecognizer.acceptGesture`.
pub(crate) fn primary_accept_gesture<R: PrimaryPointer>(r: &mut R, pointer: PointerId) {
    let p = r.primary();
    if p.primary_pointer == Some(pointer) {
        p.timer = None;
        p.gesture_accepted = true;
    }
}

/// `PrimaryPointerGestureRecognizer.rejectGesture`.
pub(crate) fn primary_reject_gesture<R: PrimaryPointer>(r: &mut R, pointer: PointerId) {
    let p = r.primary();
    if p.primary_pointer == Some(pointer) && p.state == PrimaryState::Possible {
        p.timer = None;
        p.state = PrimaryState::Defunct;
    }
}

/// `PrimaryPointerGestureRecognizer.didStopTrackingLastPointer`.
pub(crate) fn primary_did_stop_tracking_last_pointer<R: PrimaryPointer>(r: &mut R) {
    let p = r.primary();
    p.timer = None;
    p.state = PrimaryState::Ready;
    p.initial_position = None;
    p.gesture_accepted = false;
}

/// Fires the deadline when it is due.
pub(crate) fn primary_handle_timeout<R: PrimaryPointer>(r: &mut R, now: Duration, cx: &mut RecognizerCx<'_>) {
    let p = r.primary();
    if let Some((at, down)) = p.timer
        && at <= now
    {
        p.timer = None;
        r.did_exceed_deadline(&down, cx);
    }
}
