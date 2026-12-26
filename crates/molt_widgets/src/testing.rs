//! A headless harness for widget tests, like Flutter's `WidgetTester`.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use molt_core::{BoxConstraints, Offset, Rect, Size};
use molt_gestures::constants::{LONG_PRESS_TIMEOUT, PRESS_TIMEOUT};
use molt_gestures::{
    PointerButtons, PointerDeviceKind, PointerEvent, PointerEventKind, PointerId, TestPointer,
};
use molt_paint::DisplayList;
use molt_render::RenderId;
use molt_text::FontCollection;

use crate::context::StateHandle;
use crate::element::ElementId;
use crate::error::FrameError;
use crate::key::Key;
use crate::keyboard::{KeyEvent, LogicalKey};
use crate::media_query::{MediaQuery, MediaQueryData};
use crate::owner::{BuildOwner, FrameOutput};
use crate::scrollable::Scrollable;
use crate::widget::IntoWidget;
use molt_semantics::{ActionArgs, NodeId, SemanticsAction, SemanticsOwner};

/// The frame step [`WidgetTester::pump_and_settle`] uses: one frame at
/// 60 Hz, rounded down to whole milliseconds as in Flutter's tests.
pub const SETTLE_STEP: Duration = Duration::from_millis(16);

/// The most frames [`WidgetTester::pump_and_settle`] pumps before giving up:
/// ten minutes of [`SETTLE_STEP`] frames, Flutter's default timeout.
pub const SETTLE_MAX_FRAMES: usize = 37_500;

/// The slop box `drag_from` moves to the edge of first: Flutter's
/// `kDragSlopDefault`.
pub const DRAG_SLOP: f64 = 20.0;

/// The moves of Flutter's `dragFrom` for `offset`: first to the edge of a
/// `slop_x` by `slop_y` box around the start, then the rest.
fn drag_steps(offset: Offset, slop_x: f64, slop_y: f64) -> Vec<Offset> {
    let (dx, dy) = (offset.dx, offset.dy);
    let separate_x = dx.abs() > slop_x && slop_x > 0.0;
    let separate_y = dy.abs() > slop_y && slop_y > 0.0;
    if !(separate_x || separate_y) {
        return vec![offset];
    }
    let (x_sign, y_sign) = (dx.signum(), dy.signum());
    let offset_slope = dy / dx;
    let inverse_offset_slope = dx / dy;
    let slop_slope = slop_y / slop_x;
    let absolute_offset_slope = offset_slope.abs();
    let signed_slop_x = slop_x * x_sign;
    let signed_slop_y = slop_y * y_sign;
    if absolute_offset_slope == slop_slope {
        // Through the corner of the box.
        return vec![
            Offset::new(signed_slop_x, signed_slop_y),
            Offset::new(dx - signed_slop_x, dy - signed_slop_y),
        ];
    }
    if absolute_offset_slope < slop_slope {
        // Through the vertical edge.
        let diff_y = offset_slope.abs() * slop_x * y_sign;
        let mut steps = vec![Offset::new(signed_slop_x, diff_y)];
        if dy.abs() <= slop_y {
            steps.push(Offset::new(dx - signed_slop_x, dy - diff_y));
        } else {
            let rest_y = signed_slop_y - diff_y;
            let rest_x = inverse_offset_slope * rest_y;
            steps.push(Offset::new(rest_x, rest_y));
            steps.push(Offset::new(dx - rest_x - signed_slop_x, dy - signed_slop_y));
        }
        steps
    } else {
        // Through the horizontal edge.
        let diff_x = inverse_offset_slope.abs() * slop_y * x_sign;
        let mut steps = vec![Offset::new(diff_x, signed_slop_y)];
        if dx.abs() <= slop_x {
            steps.push(Offset::new(dx - diff_x, dy - signed_slop_y));
        } else {
            let rest_x = signed_slop_x - diff_x;
            let rest_y = offset_slope * rest_x;
            steps.push(Offset::new(rest_x, rest_y));
            steps.push(Offset::new(dx - signed_slop_x, dy - rest_y - signed_slop_y));
        }
        steps
    }
}

/// A pointer that is down, from [`WidgetTester::start_gesture`]. Flutter's
/// `TestGesture`. Each method sends one event at the tester's current time
/// and returns how many callbacks ran.
#[derive(Clone, Copy, Debug)]
pub struct TestGesture {
    pointer: TestPointer,
    /// Callbacks run by the down event.
    pub ran: usize,
}

impl TestGesture {
    /// The pointer's id.
    pub fn pointer(&self) -> PointerId {
        self.pointer.pointer
    }

    /// Where the pointer is.
    pub fn location(&self) -> Offset {
        self.pointer.location()
    }

    /// Moves the pointer to `position`.
    pub fn move_to(&mut self, tester: &mut WidgetTester, position: Offset) -> usize {
        let event = self.pointer.move_to(position, tester.clock);
        tester.send_pointer_event(event)
    }

    /// Moves the pointer by `delta`.
    pub fn move_by(&mut self, tester: &mut WidgetTester, delta: Offset) -> usize {
        let event = self.pointer.move_by(delta, tester.clock);
        tester.send_pointer_event(event)
    }

    /// Lifts the pointer.
    pub fn up(&mut self, tester: &mut WidgetTester) -> usize {
        let event = self.pointer.up(tester.clock);
        tester.send_pointer_event(event)
    }

    /// Cancels the pointer.
    pub fn cancel(&mut self, tester: &mut WidgetTester) -> usize {
        let event = self.pointer.cancel(tester.clock);
        tester.send_pointer_event(event)
    }
}

/// Why [`WidgetTester::pump_and_settle`] failed.
#[derive(Clone, Debug, PartialEq)]
pub enum SettleError {
    /// A frame failed.
    Frame(FrameError),
    /// Tickers were still active after this many frames.
    Timeout {
        /// Frames pumped before giving up.
        frames: usize,
    },
}

impl fmt::Display for SettleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(e) => write!(f, "frame failed while settling: {e}"),
            Self::Timeout { frames } => {
                write!(f, "tickers still active after {frames} frames")
            }
        }
    }
}

impl std::error::Error for SettleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Frame(e) => Some(e),
            Self::Timeout { .. } => None,
        }
    }
}

impl From<FrameError> for SettleError {
    fn from(e: FrameError) -> Self {
        Self::Frame(e)
    }
}

/// Pumps widgets through build, layout and paint without a window or GPU.
///
/// The tester keeps a fake clock for animations. [`pump`](Self::pump) runs
/// [`BuildOwner::begin_frame`] at the current time and then a frame;
/// [`pump_duration`](Self::pump_duration) moves the clock first. The
/// render tree holds the bundled test fonts
/// ([`FontCollection::with_test_fonts`]) as its font service, so text
/// widgets lay out with real metrics.
#[derive(Debug)]
pub struct WidgetTester {
    owner: BuildOwner,
    constraints: BoxConstraints,
    last: Option<FrameOutput>,
    clock: Duration,
    next_pointer: u64,
    /// The connected mouse: its pointer id and last position.
    mouse: Option<(PointerId, Offset)>,
    /// The semantics tree, flushed by [`semantics`](Self::semantics).
    semantics: SemanticsOwner,
}

impl Default for WidgetTester {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetTester {
    /// A tester with a tight 800 x 600 surface, Flutter's default test size.
    pub fn new() -> Self {
        Self::with_size(Size::new(800.0, 600.0))
    }

    /// A tester with a tight surface of `size`.
    pub fn with_size(size: Size) -> Self {
        Self::with_constraints(BoxConstraints::tight(size))
    }

    /// A tester that lays the root out with `constraints`.
    pub fn with_constraints(constraints: BoxConstraints) -> Self {
        let mut owner = BuildOwner::new();
        owner.insert_service(FontCollection::with_test_fonts());
        owner.async_work.hold_results = true;
        Self {
            owner,
            constraints,
            last: None,
            clock: Duration::ZERO,
            next_pointer: 0,
            mouse: None,
            semantics: SemanticsOwner::new(),
        }
    }

    /// Changes the root constraints for the following frames.
    pub fn set_constraints(&mut self, constraints: BoxConstraints) {
        self.constraints = constraints;
    }

    /// Runs a frame that sets `widget` as the root: ticks active tickers at
    /// the current fake time, mounts or updates the root, lays out and
    /// paints.
    ///
    /// # Errors
    ///
    /// The first error of the build or the frame. The tester stays usable.
    pub fn pump_widget<M>(&mut self, widget: impl IntoWidget<M>) -> Result<FrameOutput, FrameError> {
        // Flutter's order: the frame's tickers run first, then the build
        // that mounts the new widget. A ticker started by that build gets
        // its first tick at the next frame.
        self.owner.advance_time(self.clock);
        self.owner.begin_frame(self.clock);
        let built = self.owner.set_root(widget);
        let frame = self.frame();
        built?;
        frame
    }

    /// Runs a frame at the current fake time: ticks active tickers
    /// ([`BuildOwner::begin_frame`]), rebuilds dirty elements, lays out and
    /// paints. Like Flutter's `pump()` with no duration.
    ///
    /// # Errors
    ///
    /// The first error of the frame. The tester stays usable.
    pub fn pump(&mut self) -> Result<FrameOutput, FrameError> {
        self.owner.advance_time(self.clock);
        self.owner.begin_frame(self.clock);
        self.frame()
    }

    /// Build, layout and paint, without ticking.
    fn frame(&mut self) -> Result<FrameOutput, FrameError> {
        let frame = self.owner.pump(self.constraints);
        if let Ok(output) = &frame {
            self.last = Some(output.clone());
        }
        frame
    }

    /// Moves the fake clock forward by `duration`, then runs a frame. Like
    /// Flutter's `pump(duration)`.
    ///
    /// # Errors
    ///
    /// The first error of the frame. The tester stays usable.
    pub fn pump_duration(&mut self, duration: Duration) -> Result<FrameOutput, FrameError> {
        self.clock += duration;
        self.pump()
    }

    /// Pumps [`SETTLE_STEP`] frames until no ticker is active and nothing
    /// needs a rebuild, at least one frame. Returns the number of frames
    /// pumped. Like Flutter's `pumpAndSettle`.
    ///
    /// # Errors
    ///
    /// [`SettleError::Frame`] for the first failed frame, and
    /// [`SettleError::Timeout`] when tickers are still active after
    /// [`SETTLE_MAX_FRAMES`] frames (a repeating animation never settles).
    pub fn pump_and_settle(&mut self) -> Result<usize, SettleError> {
        self.pump_and_settle_with(SETTLE_STEP, SETTLE_MAX_FRAMES)
    }

    /// [`pump_and_settle`](Self::pump_and_settle) with a custom frame step
    /// and frame limit.
    ///
    /// # Errors
    ///
    /// As for `pump_and_settle`, with `max_frames` as the limit.
    pub fn pump_and_settle_with(&mut self, step: Duration, max_frames: usize) -> Result<usize, SettleError> {
        let mut frames = 0;
        loop {
            if frames >= max_frames {
                return Err(SettleError::Timeout { frames });
            }
            self.pump_duration(step)?;
            frames += 1;
            if !self.owner.has_active_tickers() && !self.owner.needs_build() {
                return Ok(frames);
            }
        }
    }

    /// Waits for every job of [`BuildOwner::spawn_async`] to finish (up to
    /// 10 seconds each), runs their completions, then pumps, repeating
    /// while completions start more jobs. Returns how many completions ran.
    /// Image decodes off the UI thread, for one, land with this.
    ///
    /// They land only with this: the tester's other pumps never take
    /// results from the worker, however fast it is, just as real async work
    /// in a Flutter widget test completes only inside `runAsync`.
    ///
    /// # Errors
    ///
    /// The first error of a frame.
    pub fn run_async(&mut self) -> Result<usize, FrameError> {
        let mut ran = 0;
        for _ in 0..64 {
            let now = self.owner.poll_async(Some(Duration::from_secs(10)));
            ran += now;
            self.pump()?;
            if now == 0 || !self.owner.has_pending_async_work() {
                break;
            }
        }
        Ok(ran)
    }

    /// The fake clock: the timestamp the next [`pump`](Self::pump) passes to
    /// [`BuildOwner::begin_frame`].
    pub fn now(&self) -> Duration {
        self.clock
    }

    /// Every element whose widget is a `W`, in depth-first pre-order.
    pub fn find_by_type<W: 'static>(&self) -> Vec<ElementId> {
        self.find(|owner, e| owner.widget(e).is_some_and(crate::Widget::is::<W>))
    }

    /// Every element whose widget carries `key`, in depth-first pre-order.
    pub fn find_by_key(&self, key: &Key) -> Vec<ElementId> {
        self.find(|owner, e| owner.widget(e).and_then(|w| w.key()) == Some(key))
    }

    fn find(&self, matches: impl Fn(&BuildOwner, ElementId) -> bool) -> Vec<ElementId> {
        let Some(root) = self.owner.root() else {
            return Vec::new();
        };
        self.owner
            .descendants(root)
            .into_iter()
            .filter(|&e| matches(&self.owner, e))
            .collect()
    }

    /// The render object of `element` (its own, or the nearest below it).
    pub fn render_id(&self, element: ElementId) -> Option<RenderId> {
        self.owner.render_object_of(element)
    }

    /// The laid out size of `element`'s render object.
    pub fn size(&self, element: ElementId) -> Option<Size> {
        self.owner.render_tree().size(self.render_id(element)?)
    }

    /// The rectangle of `element`'s render object in root coordinates, as
    /// the sum of the offsets up the render tree. Paint transforms are not
    /// applied.
    pub fn rect(&self, element: ElementId) -> Option<Rect> {
        let tree = self.owner.render_tree();
        let id = self.render_id(element)?;
        let size = tree.size(id)?;
        let mut origin = Offset::ZERO;
        let mut current = Some(id);
        while let Some(node) = current {
            origin += tree.offset(node)?;
            current = tree.parent(node);
        }
        Some(Rect::from_origin_size(origin, size))
    }

    /// The rectangle of `element`'s render object in root coordinates,
    /// through paint transforms (so it is right inside scrolled viewports,
    /// where [`rect`](Self::rect) is not).
    ///
    /// Uses [`RenderTree::global_rect`](molt_render::RenderTree::global_rect),
    /// so every render object's paint transform counts, composited
    /// followers included.
    pub fn global_rect(&self, element: ElementId) -> Option<Rect> {
        self.owner.render_tree().global_rect(self.render_id(element)?)
    }

    /// Runs `f` on the state of `element` if it is an `S`.
    pub fn state<S: 'static, R>(&self, element: ElementId, f: impl FnOnce(&S) -> R) -> Option<R> {
        StateHandle::<S>::new(element).read(&self.owner, f)
    }

    /// Every element whose widget is a [`Text`](crate::Text) showing
    /// exactly `text` (plain text, or the concatenated text of a span
    /// tree), in depth-first pre-order.
    pub fn find_text(&self, text: &str) -> Vec<ElementId> {
        self.find(|owner, e| {
            owner
                .widget(e)
                .and_then(|w| w.downcast_ref::<crate::Text>())
                .is_some_and(|t| match &t.content {
                    crate::TextContent::Plain(s) => s == text,
                    crate::TextContent::Rich(span) => span.to_plain_text() == text,
                })
        })
    }

    // -----------------------------------------------------------------------
    // Pointer input. Events are stamped with the fake clock; no time passes
    // between the events of one helper unless it says so, as in Flutter.

    /// A fresh pointer id: every down needs one.
    fn next_pointer(&mut self) -> u64 {
        self.next_pointer += 1;
        self.next_pointer
    }

    /// Sends one pointer event to the owner. Returns how many callbacks
    /// ran.
    pub fn send_pointer_event(&mut self, event: PointerEvent) -> usize {
        self.owner.handle_pointer_event(event)
    }

    /// Puts a new touch pointer down at `position` and returns a handle to
    /// move it and lift it. Flutter's `startGesture`.
    pub fn start_gesture(&mut self, position: Offset) -> TestGesture {
        self.start_gesture_with(position, PointerDeviceKind::Touch, PointerButtons::PRIMARY)
    }

    /// [`start_gesture`](Self::start_gesture) for another device or other
    /// buttons (a right click is `Mouse` with `SECONDARY`).
    pub fn start_gesture_with(
        &mut self,
        position: Offset,
        device: PointerDeviceKind,
        buttons: PointerButtons,
    ) -> TestGesture {
        let id = self.next_pointer();
        let mut pointer = TestPointer::new(id).with_device(device).with_buttons(buttons);
        let event = pointer.down(position, self.clock);
        let ran = self.send_pointer_event(event);
        TestGesture { pointer, ran }
    }

    /// Taps at `position` (root coordinates): a down and an up at the same
    /// time and place. Returns how many callbacks ran. Call
    /// [`pump`](Self::pump) to see the effect. A detector that also waits
    /// for a double tap reports the tap only after
    /// [`pump_duration`](Self::pump_duration) passes the double tap
    /// timeout.
    pub fn tap_at(&mut self, position: Offset) -> usize {
        let mut gesture = self.start_gesture(position);
        gesture.ran + gesture.up(self)
    }

    /// Taps at the center of `element`'s render object.
    pub fn tap(&mut self, element: ElementId) -> usize {
        match self.center(element) {
            Some(center) => self.tap_at(center),
            None => 0,
        }
    }

    /// The center of `element`'s render object in root coordinates,
    /// through paint transforms.
    pub fn center(&self, element: ElementId) -> Option<Offset> {
        self.global_rect(element).map(molt_core::Rect::center)
    }

    /// Presses at `position` long enough for a long press (Flutter's long
    /// press timeout plus its press timeout), pumping a frame at the end of
    /// the wait, then lifts the pointer.
    ///
    /// # Errors
    ///
    /// The error of the frame pumped while holding.
    pub fn long_press_at(&mut self, position: Offset) -> Result<(), FrameError> {
        let mut gesture = self.start_gesture(position);
        let held = self.pump_duration(LONG_PRESS_TIMEOUT + PRESS_TIMEOUT);
        gesture.up(self);
        held.map(|_| ())
    }

    /// Drags from `start` by `offset` like Flutter's `dragFrom`: down, a
    /// move to the edge of the 20 px slop box (so recognizers decide on the
    /// drag direction), the rest of the way in one or two more moves, up.
    /// No time passes. Returns how many callbacks ran.
    pub fn drag_from(&mut self, start: Offset, offset: Offset) -> usize {
        let mut gesture = self.start_gesture(start);
        let mut ran = gesture.ran;
        for step in drag_steps(offset, DRAG_SLOP, DRAG_SLOP) {
            ran += gesture.move_by(self, step);
        }
        ran + gesture.up(self)
    }

    /// [`drag_from`](Self::drag_from) the center of `element`.
    pub fn drag(&mut self, element: ElementId, offset: Offset) -> usize {
        match self.center(element) {
            Some(center) => self.drag_from(center, offset),
            None => 0,
        }
    }

    /// Flings from `start` by `offset` at `speed` logical pixels per
    /// second, like Flutter's `flingFrom`: 50 moves spaced in time so the
    /// pointer travels at `speed`, then up. The fake clock moves to the
    /// time of the up event; no frame is pumped. Returns how many
    /// callbacks ran.
    pub fn fling_from(&mut self, start: Offset, offset: Offset, speed: f64) -> usize {
        const MOVES: u32 = 50;
        let step_secs = if speed > 0.0 {
            offset.distance() / (f64::from(MOVES) * speed)
        } else {
            0.0
        };
        let step = Duration::from_secs_f64(step_secs.max(0.0));
        let base = self.clock;
        let id = self.next_pointer();
        let mut pointer = TestPointer::new(id);
        let mut ran = self.send_pointer_event(pointer.down(start, base));
        let mut time = base;
        for i in 0..=MOVES {
            let t = f64::from(i) / f64::from(MOVES);
            let location = start + offset * t;
            ran += self.send_pointer_event(pointer.move_to(location, time));
            time += step;
        }
        ran += self.send_pointer_event(pointer.up(time));
        self.clock = time;
        ran
    }

    /// Sends a key event through [`BuildOwner::handle_key_event`]. Returns
    /// whether a handler handled it. Focus changes it causes are applied;
    /// rebuilds wait for the next pump. Flutter's `sendKeyEvent` family.
    pub fn send_key_event(&mut self, event: KeyEvent) -> bool {
        self.owner.handle_key_event(event)
    }

    /// Presses and releases `key`. Returns whether the down event was
    /// handled. Flutter's `sendKeyEvent`.
    pub fn send_key_down_up(&mut self, key: LogicalKey) -> bool {
        let handled = self.send_key_event(KeyEvent::down(key.clone()));
        self.send_key_event(KeyEvent::up(key));
        handled
    }

    /// Presses `key` while holding `modifier` (a modifier key such as
    /// [`LogicalKey::ShiftLeft`]), then releases both.
    pub fn send_key_down_up_with(&mut self, modifier: LogicalKey, key: LogicalKey) -> bool {
        self.send_key_event(KeyEvent::down(modifier.clone()));
        let handled = self.send_key_down_up(key);
        self.send_key_event(KeyEvent::up(modifier));
        handled
    }

    /// Moves the mouse to `position` without a button down, connecting it
    /// first if needed (an added event). Reports hover, enter and exit.
    /// Returns how many callbacks ran.
    pub fn hover_at(&mut self, position: Offset) -> usize {
        let mut ran = 0;
        let (id, last) = if let Some(mouse) = self.mouse {
            mouse
        } else {
            let id = PointerId(self.next_pointer());
            let added = PointerEvent::new(PointerEventKind::Added, id, position, self.clock)
                .with_device(PointerDeviceKind::Mouse);
            ran += self.send_pointer_event(added);
            (id, position)
        };
        self.mouse = Some((id, position));
        let hover = PointerEvent::new(PointerEventKind::Hover, id, position, self.clock)
            .with_device(PointerDeviceKind::Mouse)
            .with_delta(position - last);
        ran + self.send_pointer_event(hover)
    }

    /// Disconnects the mouse (a removed event): every region it was over
    /// gets an exit. Returns how many callbacks ran.
    pub fn mouse_exit(&mut self) -> usize {
        let Some((id, position)) = self.mouse.take() else {
            return 0;
        };
        let removed = PointerEvent::new(PointerEventKind::Removed, id, position, self.clock)
            .with_device(PointerDeviceKind::Mouse);
        self.send_pointer_event(removed)
    }

    /// Sends a mouse wheel scroll of `delta` (positive scrolls down or
    /// right) at `position`. Returns how many callbacks ran. Call
    /// [`pump`](Self::pump) to see the effect.
    pub fn scroll_wheel_at(&mut self, position: Offset, delta: Offset) -> usize {
        let id = match self.mouse {
            Some((id, _)) => id,
            None => PointerId(self.next_pointer()),
        };
        let event = PointerEvent::new(
            PointerEventKind::Scroll { scroll_delta: delta },
            id,
            position,
            self.clock,
        )
        .with_device(PointerDeviceKind::Mouse);
        self.send_pointer_event(event)
    }

    // -----------------------------------------------------------------------
    // Views, media and semantics.

    /// Makes the surface a tight `size` for the following frames.
    pub fn set_view_size(&mut self, size: Size) {
        self.set_constraints(BoxConstraints::tight(size));
    }

    /// [`MediaQueryData`] for the current surface: its biggest size at
    /// device pixel ratio 1.
    pub fn media_query_data(&self) -> MediaQueryData {
        MediaQueryData::from_view(self.constraints.biggest(), 1.0)
    }

    /// [`pump_widget`](Self::pump_widget) with `widget` inside a
    /// [`MediaQuery`] carrying `data`, as an app's root would install.
    ///
    /// # Errors
    ///
    /// As for `pump_widget`.
    pub fn pump_widget_with_media<M>(
        &mut self,
        data: MediaQueryData,
        widget: impl IntoWidget<M>,
    ) -> Result<FrameOutput, FrameError> {
        self.pump_widget(MediaQuery::new(data, widget))
    }

    /// The semantics tree after the last frame: flushes the render tree's
    /// semantics into the tester's [`SemanticsOwner`] and returns it.
    pub fn semantics(&mut self) -> &SemanticsOwner {
        let _ = self.owner.flush_semantics(&mut self.semantics);
        &self.semantics
    }

    /// Performs `action` on the semantics node `node`, as a screen reader
    /// would: resolves it with [`SemanticsOwner::perform_action`] and runs
    /// it with [`BuildOwner::perform_semantics_action`]. Returns whether a
    /// callback ran or a scrollable moved. Pump to see the effect.
    pub fn perform_semantics_action(&mut self, node: NodeId, action: SemanticsAction) -> bool {
        let _ = self.owner.flush_semantics(&mut self.semantics);
        match self.semantics.perform_action(node, action, ActionArgs::None) {
            Some(dispatch) => self.owner.perform_semantics_action(&dispatch),
            None => false,
        }
    }

    /// [`perform_semantics_action`](Self::perform_semantics_action) with
    /// arguments: the selection of [`SemanticsAction::SetSelection`], the
    /// text of [`SemanticsAction::SetText`] and so on.
    pub fn perform_semantics_action_with_args(
        &mut self,
        node: NodeId,
        action: SemanticsAction,
        args: ActionArgs,
    ) -> bool {
        let _ = self.owner.flush_semantics(&mut self.semantics);
        match self.semantics.perform_action(node, action, args) {
            Some(dispatch) => self.owner.perform_semantics_action(&dispatch),
            None => false,
        }
    }

    /// Scrolls the scrollable `scrollable` by `delta` pixels at a time
    /// until `finder` finds an element whose render object is inside the
    /// scrollable's viewport, then brings it fully into view with
    /// [`Scrollable::ensure_visible`] and settles. Returns that element, or
    /// `None` after `max_scrolls` steps. Flutter's `scrollUntilVisible`,
    /// moving by jumps instead of drags.
    ///
    /// # Errors
    ///
    /// The first failed frame.
    pub fn scroll_until_visible(
        &mut self,
        finder: impl Fn(&Self) -> Vec<ElementId>,
        delta: f64,
        scrollable: ElementId,
        max_scrolls: usize,
    ) -> Result<Option<ElementId>, SettleError> {
        let handle = crate::scrollable::ScrollableHandle::new(scrollable);
        for _ in 0..=max_scrolls {
            let viewport = self.global_rect(scrollable);
            let found = finder(self).into_iter().find(|&e| {
                matches!(
                    (self.global_rect(e), viewport),
                    (Some(r), Some(v)) if r.left < v.right && r.right > v.left && r.top < v.bottom && r.bottom > v.top
                )
            });
            if let Some(element) = found {
                Scrollable::ensure_visible(self, element, 0.0, Duration::ZERO);
                self.pump_and_settle()?;
                return Ok(Some(element));
            }
            let Some(pixels) = handle.pixels(self) else {
                return Ok(None);
            };
            handle.jump_to(self, pixels + delta);
            self.pump()?;
        }
        Ok(None)
    }

    /// Creates a focus node that lives until it is removed, for tests that
    /// hand a node to a [`Focus`](crate::Focus) from outside the tree.
    /// [`BuildCx::create_focus_node`](crate::BuildCx::create_focus_node)
    /// for tests.
    pub fn create_focus_node(&mut self, debug_label: Option<&str>) -> crate::FocusHandle {
        self.owner.create_focus_node(debug_label, false)
    }

    /// Creates a focus scope node, like
    /// [`create_focus_node`](Self::create_focus_node).
    pub fn create_focus_scope_node(&mut self, debug_label: Option<&str>) -> crate::FocusHandle {
        self.owner.create_focus_node(debug_label, true)
    }

    /// The display list of the last successful frame.
    pub fn display_list(&self) -> Option<Arc<DisplayList>> {
        self.last.as_ref().map(|f| Arc::clone(&f.display_list))
    }

    /// The owner.
    pub fn owner(&self) -> &BuildOwner {
        &self.owner
    }

    /// The owner, mutably.
    pub fn owner_mut(&mut self) -> &mut BuildOwner {
        &mut self.owner
    }
}
