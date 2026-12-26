//! Gesture detectors: [`RawGestureDetector`], which owns a list of
//! recognizers described by [`RecognizerFactory`]s, and
//! [`GestureDetector`], which picks recognizers from the callbacks it is
//! given, as in Flutter.
//!
//! Both are render-object widgets backed by a
//! [`RenderPointerListener`]. The element owns its recognizers: they are
//! added to the owner's `molt_gestures::GestureSystem` when the render
//! object is created, kept and reconfigured (matched by recognizer type)
//! on every update, and removed when the element is unmounted. A recognizer
//! removed in the middle of a gesture still reports its cancel.

use std::any::TypeId;
use std::fmt;
use std::rc::Rc;

use molt_gestures::{
    DoubleTapGestureRecognizer, DragDownDetails, DragEndDetails, DragStartBehavior, DragStartDetails,
    DragUpdateDetails, GestureButton, GestureEvent, GestureRecognizer, GestureSystem,
    HorizontalDragGestureRecognizer, LongPressDownDetails, LongPressEndDetails, LongPressGestureRecognizer,
    LongPressMoveUpdateDetails, LongPressStartDetails, PanGestureRecognizer, PointerButtons, RecognizerId,
    ScaleEndDetails, ScaleGestureRecognizer, ScaleStartDetails, ScaleUpdateDetails, TapDownDetails,
    TapGestureRecognizer, TapUpDetails, VerticalDragGestureRecognizer,
};

use crate::context::{BuildCx, Callback, EventCx, owner_of_mut};
use crate::input::GestureHandler;
use crate::listener::{HitTestBehavior, RenderPointerListener};
use crate::semantics::SemanticsHandlers;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};
use molt_semantics::{SemanticsAction, SemanticsActions};

/// A gesture callback with details, such as `on_pan_update`.
pub type GestureCallback<T> = Rc<dyn Fn(&mut EventCx<'_>, &T)>;

/// How a [`RecognizerFactory`] configures its recognizer.
type ConfigureFn = dyn Fn(&mut GestureSystem, RecognizerId);

/// Describes one recognizer of a [`RawGestureDetector`]: how to create it,
/// how to configure it on every update, and how to turn its gestures into
/// callbacks. Flutter's `GestureRecognizerFactory` plus the callbacks its
/// initializer installs.
///
/// Recognizers are matched across updates by their type, so a detector
/// holds at most one recognizer per type.
#[derive(Clone)]
pub struct RecognizerFactory {
    pub(crate) key: TypeId,
    pub(crate) create: Rc<dyn Fn() -> Box<dyn GestureRecognizer>>,
    pub(crate) configure: Rc<ConfigureFn>,
    pub(crate) handler: GestureHandler,
}

impl RecognizerFactory {
    /// A factory for recognizers of type `R`. `configure` runs after
    /// creation and on every update of the detector; `handler` gets every
    /// gesture of the recognizer and returns whether it called a callback.
    pub fn new<R: GestureRecognizer>(
        create: impl Fn() -> R + 'static,
        configure: impl Fn(&mut R) + 'static,
        handler: impl Fn(&mut EventCx<'_>, &GestureEvent) -> bool + 'static,
    ) -> Self {
        Self {
            key: TypeId::of::<R>(),
            create: Rc::new(move || Box::new(create())),
            configure: Rc::new(move |system, id| {
                if let Some(recognizer) = system.recognizer_mut::<R>(id) {
                    configure(recognizer);
                }
            }),
            handler: Rc::new(handler),
        }
    }
}

impl fmt::Debug for RecognizerFactory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecognizerFactory")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// A detector with an explicit list of recognizers. Flutter's
/// `RawGestureDetector`.
///
/// When a pointer goes down on it, the recognizers get the pointer in the
/// order of `factories`.
#[derive(Clone, Debug, Default)]
pub struct RawGestureDetector {
    /// The recognizers, in the order they get pointers.
    pub factories: Vec<RecognizerFactory>,
    /// How hit testing treats this widget. Default
    /// [`HitTestBehavior::DeferToChild`].
    pub behavior: HitTestBehavior,
    /// The child.
    pub child: Option<Widget>,
}

impl RawGestureDetector {
    /// A detector with no recognizers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a recognizer.
    pub fn recognizer(mut self, factory: RecognizerFactory) -> Self {
        self.factories.push(factory);
        self
    }

    /// Sets the hit test behavior.
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl RenderObjectWidget for RawGestureDetector {
    type Render = RenderPointerListener;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderPointerListener {
        let element = cx.element();
        owner_of_mut(cx).sync_recognizers(element, &self.factories);
        RenderPointerListener::new(element, self.behavior)
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPointerListener>) {
        let element = cx.element();
        owner_of_mut(cx).sync_recognizers(element, &self.factories);
        render.paint_if(|r| r.behavior != self.behavior, |r| r.behavior = self.behavior);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Every callback a [`GestureDetector`] can have.
#[derive(Clone, Default)]
#[allow(clippy::struct_field_names)] // Flutter's callback names.
struct GestureCallbacks {
    on_tap_down: Option<GestureCallback<TapDownDetails>>,
    on_tap_up: Option<GestureCallback<TapUpDetails>>,
    on_tap: Option<Callback>,
    on_tap_cancel: Option<Callback>,
    on_secondary_tap: Option<Callback>,
    on_secondary_tap_down: Option<GestureCallback<TapDownDetails>>,
    on_secondary_tap_up: Option<GestureCallback<TapUpDetails>>,
    on_secondary_tap_cancel: Option<Callback>,
    on_tertiary_tap_down: Option<GestureCallback<TapDownDetails>>,
    on_tertiary_tap_up: Option<GestureCallback<TapUpDetails>>,
    on_tertiary_tap_cancel: Option<Callback>,
    on_double_tap_down: Option<GestureCallback<TapDownDetails>>,
    on_double_tap: Option<Callback>,
    on_double_tap_cancel: Option<Callback>,
    on_long_press_down: Option<GestureCallback<LongPressDownDetails>>,
    on_long_press_cancel: Option<Callback>,
    on_long_press: Option<Callback>,
    on_long_press_start: Option<GestureCallback<LongPressStartDetails>>,
    on_long_press_move_update: Option<GestureCallback<LongPressMoveUpdateDetails>>,
    on_long_press_up: Option<Callback>,
    on_long_press_end: Option<GestureCallback<LongPressEndDetails>>,
    on_vertical_drag_down: Option<GestureCallback<DragDownDetails>>,
    on_vertical_drag_start: Option<GestureCallback<DragStartDetails>>,
    on_vertical_drag_update: Option<GestureCallback<DragUpdateDetails>>,
    on_vertical_drag_end: Option<GestureCallback<DragEndDetails>>,
    on_vertical_drag_cancel: Option<Callback>,
    on_horizontal_drag_down: Option<GestureCallback<DragDownDetails>>,
    on_horizontal_drag_start: Option<GestureCallback<DragStartDetails>>,
    on_horizontal_drag_update: Option<GestureCallback<DragUpdateDetails>>,
    on_horizontal_drag_end: Option<GestureCallback<DragEndDetails>>,
    on_horizontal_drag_cancel: Option<Callback>,
    on_pan_down: Option<GestureCallback<DragDownDetails>>,
    on_pan_start: Option<GestureCallback<DragStartDetails>>,
    on_pan_update: Option<GestureCallback<DragUpdateDetails>>,
    on_pan_end: Option<GestureCallback<DragEndDetails>>,
    on_pan_cancel: Option<Callback>,
    on_scale_start: Option<GestureCallback<ScaleStartDetails>>,
    on_scale_update: Option<GestureCallback<ScaleUpdateDetails>>,
    on_scale_end: Option<GestureCallback<ScaleEndDetails>>,
}

/// Calls an optional plain callback; returns whether it ran.
fn call(cx: &mut EventCx<'_>, callback: Option<&Callback>) -> bool {
    callback.is_some_and(|f| {
        f(cx);
        true
    })
}

/// Calls an optional callback with details; returns whether it ran.
fn call_with<T>(cx: &mut EventCx<'_>, callback: Option<&GestureCallback<T>>, details: &T) -> bool {
    callback.is_some_and(|f| {
        f(cx, details);
        true
    })
}

/// The five callbacks of one drag recognizer.
struct DragCallbacks<'a> {
    down: Option<&'a GestureCallback<DragDownDetails>>,
    start: Option<&'a GestureCallback<DragStartDetails>>,
    update: Option<&'a GestureCallback<DragUpdateDetails>>,
    end: Option<&'a GestureCallback<DragEndDetails>>,
    cancel: Option<&'a Callback>,
}

impl DragCallbacks<'_> {
    fn any(&self) -> bool {
        self.down.is_some()
            || self.start.is_some()
            || self.update.is_some()
            || self.end.is_some()
            || self.cancel.is_some()
    }

    fn handle(&self, cx: &mut EventCx<'_>, event: &GestureEvent) -> bool {
        match event {
            GestureEvent::DragDown(d) => call_with(cx, self.down, d),
            GestureEvent::DragStart(d) => call_with(cx, self.start, d),
            GestureEvent::DragUpdate(d) => call_with(cx, self.update, d),
            GestureEvent::DragEnd(d) => call_with(cx, self.end, d),
            GestureEvent::DragCancel => call(cx, self.cancel),
            _ => false,
        }
    }
}

impl GestureCallbacks {
    fn vertical(&self) -> DragCallbacks<'_> {
        DragCallbacks {
            down: self.on_vertical_drag_down.as_ref(),
            start: self.on_vertical_drag_start.as_ref(),
            update: self.on_vertical_drag_update.as_ref(),
            end: self.on_vertical_drag_end.as_ref(),
            cancel: self.on_vertical_drag_cancel.as_ref(),
        }
    }

    fn horizontal(&self) -> DragCallbacks<'_> {
        DragCallbacks {
            down: self.on_horizontal_drag_down.as_ref(),
            start: self.on_horizontal_drag_start.as_ref(),
            update: self.on_horizontal_drag_update.as_ref(),
            end: self.on_horizontal_drag_end.as_ref(),
            cancel: self.on_horizontal_drag_cancel.as_ref(),
        }
    }

    fn pan(&self) -> DragCallbacks<'_> {
        DragCallbacks {
            down: self.on_pan_down.as_ref(),
            start: self.on_pan_start.as_ref(),
            update: self.on_pan_update.as_ref(),
            end: self.on_pan_end.as_ref(),
            cancel: self.on_pan_cancel.as_ref(),
        }
    }

    /// The buttons that have at least one tap callback. Flutter's
    /// `TapGestureRecognizer.isPointerAllowed` per button.
    fn tap_buttons(&self) -> PointerButtons {
        let mut buttons = PointerButtons::NONE;
        if self.on_tap_down.is_some()
            || self.on_tap_up.is_some()
            || self.on_tap.is_some()
            || self.on_tap_cancel.is_some()
        {
            buttons = buttons | PointerButtons::PRIMARY;
        }
        if self.on_secondary_tap.is_some()
            || self.on_secondary_tap_down.is_some()
            || self.on_secondary_tap_up.is_some()
            || self.on_secondary_tap_cancel.is_some()
        {
            buttons = buttons | PointerButtons::SECONDARY;
        }
        if self.on_tertiary_tap_down.is_some()
            || self.on_tertiary_tap_up.is_some()
            || self.on_tertiary_tap_cancel.is_some()
        {
            buttons = buttons | PointerButtons::TERTIARY;
        }
        buttons
    }

    fn has_double_tap(&self) -> bool {
        self.on_double_tap_down.is_some()
            || self.on_double_tap.is_some()
            || self.on_double_tap_cancel.is_some()
    }

    fn has_long_press(&self) -> bool {
        self.on_long_press_down.is_some()
            || self.on_long_press_cancel.is_some()
            || self.on_long_press.is_some()
            || self.on_long_press_start.is_some()
            || self.on_long_press_move_update.is_some()
            || self.on_long_press_up.is_some()
            || self.on_long_press_end.is_some()
    }

    fn has_scale(&self) -> bool {
        self.on_scale_start.is_some() || self.on_scale_update.is_some() || self.on_scale_end.is_some()
    }

    fn handle_tap(&self, cx: &mut EventCx<'_>, event: &GestureEvent) -> bool {
        use GestureButton::{Primary, Secondary, Tertiary};
        match *event {
            GestureEvent::TapDown { button, details } => {
                let callback = match button {
                    Primary => self.on_tap_down.as_ref(),
                    Secondary => self.on_secondary_tap_down.as_ref(),
                    Tertiary => self.on_tertiary_tap_down.as_ref(),
                };
                call_with(cx, callback, &details)
            }
            GestureEvent::TapUp { button, details } => {
                let callback = match button {
                    Primary => self.on_tap_up.as_ref(),
                    Secondary => self.on_secondary_tap_up.as_ref(),
                    Tertiary => self.on_tertiary_tap_up.as_ref(),
                };
                call_with(cx, callback, &details)
            }
            GestureEvent::Tap { button } => match button {
                Primary => call(cx, self.on_tap.as_ref()),
                Secondary => call(cx, self.on_secondary_tap.as_ref()),
                Tertiary => false,
            },
            GestureEvent::TapCancel { button } => {
                let callback = match button {
                    Primary => self.on_tap_cancel.as_ref(),
                    Secondary => self.on_secondary_tap_cancel.as_ref(),
                    Tertiary => self.on_tertiary_tap_cancel.as_ref(),
                };
                call(cx, callback)
            }
            _ => false,
        }
    }

    fn handle_double_tap(&self, cx: &mut EventCx<'_>, event: &GestureEvent) -> bool {
        match event {
            GestureEvent::DoubleTapDown(d) => call_with(cx, self.on_double_tap_down.as_ref(), d),
            GestureEvent::DoubleTap => call(cx, self.on_double_tap.as_ref()),
            GestureEvent::DoubleTapCancel => call(cx, self.on_double_tap_cancel.as_ref()),
            _ => false,
        }
    }

    fn handle_long_press(&self, cx: &mut EventCx<'_>, event: &GestureEvent) -> bool {
        if event.button() != Some(GestureButton::Primary) {
            return false;
        }
        match event {
            GestureEvent::LongPressDown { details, .. } => {
                call_with(cx, self.on_long_press_down.as_ref(), details)
            }
            GestureEvent::LongPressCancel { .. } => call(cx, self.on_long_press_cancel.as_ref()),
            GestureEvent::LongPressStart { details, .. } => {
                call_with(cx, self.on_long_press_start.as_ref(), details)
            }
            GestureEvent::LongPress { .. } => call(cx, self.on_long_press.as_ref()),
            GestureEvent::LongPressMoveUpdate { details, .. } => {
                call_with(cx, self.on_long_press_move_update.as_ref(), details)
            }
            GestureEvent::LongPressEnd { details, .. } => {
                call_with(cx, self.on_long_press_end.as_ref(), details)
            }
            GestureEvent::LongPressUp { .. } => call(cx, self.on_long_press_up.as_ref()),
            _ => false,
        }
    }

    fn handle_scale(&self, cx: &mut EventCx<'_>, event: &GestureEvent) -> bool {
        match event {
            GestureEvent::ScaleStart(d) => call_with(cx, self.on_scale_start.as_ref(), d),
            GestureEvent::ScaleUpdate(d) => call_with(cx, self.on_scale_update.as_ref(), d),
            GestureEvent::ScaleEnd(d) => call_with(cx, self.on_scale_end.as_ref(), d),
            _ => false,
        }
    }
}

/// Recognizes gestures from the callbacks it is given. Flutter's
/// `GestureDetector`.
///
/// Each group of callbacks adds one recognizer, in Flutter's order: tap,
/// double tap, long press, vertical drag, horizontal drag, pan, scale. The
/// recognizers compete in the gesture arena with each other and with those
/// of other detectors on the same pointer, so a detector inside another
/// wins a tap, and a vertical drag inside a horizontal one each win their
/// own direction.
///
/// With only `on_tap`, a tap is reported as soon as the pointer comes up.
/// Adding `on_double_tap` delays a single tap until the double tap timeout
/// has passed, as in Flutter.
#[derive(Clone, Default)]
pub struct GestureDetector {
    callbacks: GestureCallbacks,
    /// How hit testing treats this widget. `None` picks Flutter's default:
    /// `DeferToChild` with a child, `Translucent` without one.
    pub behavior: Option<HitTestBehavior>,
    /// When drags report their start: at the end of the slop (default) or
    /// where the pointer went down.
    pub drag_start_behavior: DragStartBehavior,
    /// The child.
    pub child: Option<Widget>,
    /// Whether to leave out the tap and long press semantics actions this
    /// detector otherwise contributes. Default false.
    pub exclude_from_semantics: bool,
}

/// Builder methods for plain callbacks.
macro_rules! plain_callbacks {
    ($($name:ident: $doc:literal,)*) => {
        impl GestureDetector {
            $(
                #[doc = $doc]
                pub fn $name(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
                    self.callbacks.$name = Some(Rc::new(f));
                    self
                }
            )*
        }
    };
}

/// Builder methods for callbacks with details.
macro_rules! detail_callbacks {
    ($($name:ident: $details:ty, $doc:literal,)*) => {
        impl GestureDetector {
            $(
                #[doc = $doc]
                pub fn $name(mut self, f: impl Fn(&mut EventCx<'_>, &$details) + 'static) -> Self {
                    self.callbacks.$name = Some(Rc::new(f));
                    self
                }
            )*
        }
    };
}

plain_callbacks! {
    on_tap: "A primary tap completed.",
    on_tap_cancel: "A primary tap that reported `on_tap_down` will not complete.",
    on_secondary_tap: "A secondary (right) button tap completed.",
    on_secondary_tap_cancel: "A secondary tap will not complete.",
    on_tertiary_tap_cancel: "A tertiary (middle) button tap will not complete.",
    on_double_tap: "Two primary taps in quick succession at about the same place.",
    on_double_tap_cancel: "A possible double tap will not complete.",
    on_long_press_cancel: "A possible long press will not happen.",
    on_long_press: "A long press was recognized (right after `on_long_press_start`).",
    on_long_press_up: "The pointer of a long press came up (right after `on_long_press_end`).",
    on_vertical_drag_cancel: "A vertical drag that reported `down` will not complete.",
    on_horizontal_drag_cancel: "A horizontal drag that reported `down` will not complete.",
    on_pan_cancel: "A pan that reported `down` will not complete.",
}

detail_callbacks! {
    on_tap_down: TapDownDetails, "A pointer that may become a primary tap went down.",
    on_tap_up: TapUpDetails, "A primary tap's pointer came up; `on_tap` follows.",
    on_secondary_tap_down: TapDownDetails, "A pointer that may become a secondary tap went down.",
    on_secondary_tap_up: TapUpDetails, "A secondary tap's pointer came up.",
    on_tertiary_tap_down: TapDownDetails, "A pointer that may become a tertiary tap went down.",
    on_tertiary_tap_up: TapUpDetails, "A tertiary tap's pointer came up.",
    on_double_tap_down: TapDownDetails, "The second tap of a possible double tap went down.",
    on_long_press_down: LongPressDownDetails, "A pointer that may become a long press went down.",
    on_long_press_start: LongPressStartDetails, "A long press was recognized.",
    on_long_press_move_update: LongPressMoveUpdateDetails, "The pointer of a long press moved.",
    on_long_press_end: LongPressEndDetails, "The pointer of a long press came up.",
    on_vertical_drag_down: DragDownDetails, "A pointer that may start a vertical drag went down.",
    on_vertical_drag_start: DragStartDetails, "A vertical drag started.",
    on_vertical_drag_update: DragUpdateDetails, "A vertical drag moved.",
    on_vertical_drag_end: DragEndDetails, "A vertical drag ended.",
    on_horizontal_drag_down: DragDownDetails, "A pointer that may start a horizontal drag went down.",
    on_horizontal_drag_start: DragStartDetails, "A horizontal drag started.",
    on_horizontal_drag_update: DragUpdateDetails, "A horizontal drag moved.",
    on_horizontal_drag_end: DragEndDetails, "A horizontal drag ended.",
    on_pan_down: DragDownDetails, "A pointer that may start a pan went down.",
    on_pan_start: DragStartDetails, "A pan started.",
    on_pan_update: DragUpdateDetails, "A pan moved.",
    on_pan_end: DragEndDetails, "A pan ended.",
    on_scale_start: ScaleStartDetails, "A scale gesture (one or more pointers) started.",
    on_scale_update: ScaleUpdateDetails, "A scale gesture changed.",
    on_scale_end: ScaleEndDetails, "A scale gesture ended.",
}

impl GestureDetector {
    /// A detector with no callbacks and no child.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the hit test behavior.
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = Some(behavior);
        self
    }

    /// Sets when drags report their start.
    pub fn drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.drag_start_behavior = behavior;
        self
    }

    /// Sets `exclude_from_semantics`.
    pub fn exclude_from_semantics(mut self, exclude: bool) -> Self {
        self.exclude_from_semantics = exclude;
        self
    }

    /// The semantics callbacks and actions this detector contributes:
    /// [`SemanticsAction::Tap`] runs `on_tap`, and
    /// [`SemanticsAction::LongPress`] runs `on_long_press` then
    /// `on_long_press_up`, like Flutter's `GestureDetector` semantics
    /// (the callbacks that take details are not called).
    fn semantics(&self) -> (SemanticsHandlers, SemanticsActions) {
        let mut handlers = SemanticsHandlers::default();
        let mut actions = SemanticsActions::EMPTY;
        if self.exclude_from_semantics {
            return (handlers, actions);
        }
        if let Some(on_tap) = &self.callbacks.on_tap {
            handlers.push(SemanticsAction::Tap, Rc::clone(on_tap));
            actions.insert(SemanticsAction::Tap);
        }
        let long_press = self.callbacks.on_long_press.clone();
        let long_press_up = self.callbacks.on_long_press_up.clone();
        if long_press.is_some() || long_press_up.is_some() {
            handlers.push(
                SemanticsAction::LongPress,
                Rc::new(move |cx: &mut EventCx<'_>| {
                    if let Some(f) = &long_press {
                        f(cx);
                    }
                    if let Some(f) = &long_press_up {
                        f(cx);
                    }
                }),
            );
            actions.insert(SemanticsAction::LongPress);
        }
        (handlers, actions)
    }

    /// The behavior in effect.
    pub fn effective_behavior(&self) -> HitTestBehavior {
        self.behavior.unwrap_or(if self.child.is_some() {
            HitTestBehavior::DeferToChild
        } else {
            HitTestBehavior::Translucent
        })
    }

    /// The recognizers this detector's callbacks ask for, in Flutter's
    /// order. Flutter asserts against having both pan and scale callbacks
    /// (scale is a superset of pan); here both recognizers are added.
    pub fn factories(&self) -> Vec<RecognizerFactory> {
        let callbacks = Rc::new(self.callbacks.clone());
        let mut factories = Vec::new();
        let tap_buttons = callbacks.tap_buttons();
        if !tap_buttons.is_empty() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                TapGestureRecognizer::new,
                move |r: &mut TapGestureRecognizer| r.enabled_buttons = tap_buttons,
                move |cx, event| c.handle_tap(cx, event),
            ));
        }
        if callbacks.has_double_tap() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                DoubleTapGestureRecognizer::new,
                |_: &mut DoubleTapGestureRecognizer| {},
                move |cx, event| c.handle_double_tap(cx, event),
            ));
        }
        if callbacks.has_long_press() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                LongPressGestureRecognizer::new,
                |_: &mut LongPressGestureRecognizer| {},
                move |cx, event| c.handle_long_press(cx, event),
            ));
        }
        let start = self.drag_start_behavior;
        if callbacks.vertical().any() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                VerticalDragGestureRecognizer::new,
                move |r: &mut VerticalDragGestureRecognizer| r.drag_start_behavior = start,
                move |cx, event| c.vertical().handle(cx, event),
            ));
        }
        if callbacks.horizontal().any() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                HorizontalDragGestureRecognizer::new,
                move |r: &mut HorizontalDragGestureRecognizer| r.drag_start_behavior = start,
                move |cx, event| c.horizontal().handle(cx, event),
            ));
        }
        if callbacks.pan().any() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                PanGestureRecognizer::new,
                move |r: &mut PanGestureRecognizer| r.drag_start_behavior = start,
                move |cx, event| c.pan().handle(cx, event),
            ));
        }
        if callbacks.has_scale() {
            let c = Rc::clone(&callbacks);
            factories.push(RecognizerFactory::new(
                ScaleGestureRecognizer::new,
                move |r: &mut ScaleGestureRecognizer| r.drag_start_behavior = start,
                move |cx, event| c.handle_scale(cx, event),
            ));
        }
        factories
    }
}

impl fmt::Debug for GestureDetector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GestureDetector")
            .field("behavior", &self.behavior)
            .field("drag_start_behavior", &self.drag_start_behavior)
            .field("exclude_from_semantics", &self.exclude_from_semantics)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl RenderObjectWidget for GestureDetector {
    type Render = RenderPointerListener;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderPointerListener {
        let element = cx.element();
        let (handlers, actions) = self.semantics();
        let owner = owner_of_mut(cx);
        owner.sync_recognizers(element, &self.factories());
        owner.set_semantics_handlers(element, handlers);
        let mut render = RenderPointerListener::new(element, self.effective_behavior());
        render.semantics_actions = actions;
        render
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPointerListener>) {
        let element = cx.element();
        let (handlers, actions) = self.semantics();
        let owner = owner_of_mut(cx);
        owner.sync_recognizers(element, &self.factories());
        owner.set_semantics_handlers(element, handlers);
        let behavior = self.effective_behavior();
        render.paint_if(|r| r.behavior != behavior, |r| r.behavior = behavior);
        if render.get().is_some_and(|r| r.semantics_actions != actions) {
            render.semantics(|r| r.semantics_actions = actions);
        }
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
