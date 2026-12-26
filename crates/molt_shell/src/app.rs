//! The platform-free app core: input events in, vello scenes out.
//!
//! [`AppRunner`] owns the widget pipeline ([`BuildOwner`]), the scene
//! encoder and a reusable [`vello::Scene`]. A platform binding (the winit
//! window, the headless renderer, a test) feeds it [`AppEvent`]s, asks
//! [`needs_frame`](AppRunner::needs_frame), and calls
//! [`draw_frame`](AppRunner::draw_frame) to get a scene to present. Nothing
//! here knows about windows, surfaces or a GPU.
//!
//! The runner also keeps the app's clock. The binding moves it forward
//! with [`set_time`](AppRunner::set_time) (the window uses a monotonic
//! clock; tests advance it by hand): gesture timers (long press, double
//! tap) fire from it, tickers get it as the frame timestamp, and
//! [`next_wakeup`](AppRunner::next_wakeup) says when the binding must
//! wake up for the next timer.

use std::any::Any;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use molt_core::{Affine, BoxConstraints, Color, EdgeInsets, Offset, Size};
use molt_gestures::{PointerButtons, PointerDeviceKind, PointerEvent};
use molt_paint::DisplayList;
use molt_semantics::{ActionArgs, ActionDispatch, NodeId, SemanticsAction, SemanticsOwner, SemanticsUpdate};
use molt_text::FontCollection;
use molt_widgets::{
    Brightness, BuildOwner, ClipboardService, DefaultTargetPlatform, ElementId, FrameError, IntoWidget,
    KeyEvent, MediaQuery, MediaQueryData, MouseCursor, TargetPlatform, TextInput, TextInputEvent,
    TextInputState, Widget,
};
use vello::Scene;
use vello::peniko;

use crate::ShellError;
use crate::pointer::{MOUSE_POINTER, PointerConverter};
use crate::stats::FrameStats;
use crate::window_handle::{AppLifecycleState, WindowHandle, WindowRequest};

/// The initial surface of an [`AppRunner`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppConfig {
    /// The surface size in logical pixels. The root widget is laid out with
    /// tight constraints of this size.
    pub logical_size: Size,
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
    /// The color the surface is cleared to before the scene is drawn.
    pub background: Color,
}

impl Default for AppConfig {
    /// An 800 x 600 logical surface at scale 1 on white.
    fn default() -> Self {
        Self {
            logical_size: Size::new(800.0, 600.0),
            scale_factor: 1.0,
            background: Color::WHITE,
        }
    }
}

/// What kind of device produced a pointer event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerKind {
    /// A mouse. The window binding reports it as pointer
    /// [`MOUSE_POINTER`](crate::MOUSE_POINTER).
    #[default]
    Mouse,
    /// A finger on a touch screen.
    Touch,
    /// A pen.
    Stylus,
}

/// What the shell tells the app about its view, beyond size and scale:
/// the values of the [`MediaQuery`] and [`DefaultTargetPlatform`] an
/// [`AppRunner`] made with [`AppRunner::new_in_view`] wraps the root in.
///
/// The default is a light theme, text scale 1, no padding and the host
/// platform ([`TargetPlatform::host`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ViewConfig {
    /// The platform's light or dark preference.
    pub platform_brightness: Brightness,
    /// How much to scale text.
    pub text_scale_factor: f64,
    /// Parts of the view covered by system UI.
    pub padding: EdgeInsets,
    /// Whose conventions widgets follow (editing shortcuts and the like).
    pub target_platform: TargetPlatform,
}

impl Default for ViewConfig {
    fn default() -> Self {
        Self {
            platform_brightness: Brightness::Light,
            text_scale_factor: 1.0,
            padding: EdgeInsets::ZERO,
            target_platform: TargetPlatform::host(),
        }
    }
}

impl ViewConfig {
    /// The defaults: light, text scale 1, no padding, the host platform.
    pub fn new() -> Self {
        Self::default()
    }

    /// This config with `brightness`.
    pub fn with_platform_brightness(mut self, brightness: Brightness) -> Self {
        self.platform_brightness = brightness;
        self
    }

    /// This config with `factor` (non-finite or non-positive means 1).
    pub fn with_text_scale_factor(mut self, factor: f64) -> Self {
        self.text_scale_factor = sanitize_scale(factor);
        self
    }

    /// This config with `padding`.
    pub fn with_padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }

    /// This config with `platform`.
    pub fn with_target_platform(mut self, platform: TargetPlatform) -> Self {
        self.target_platform = platform;
        self
    }
}

/// The view wrapper of an [`AppRunner`] made with
/// [`AppRunner::new_in_view`].
#[derive(Clone, Debug)]
struct View {
    config: ViewConfig,
    /// The app's own root widget, wrapped at every [`AppRunner::set_root`]
    /// and view change. The same `Widget` value is passed down each time,
    /// so the app's subtree is not rebuilt when only the view changes.
    root: Widget,
    /// Whether the wrapper must be rebuilt before the next frame.
    dirty: bool,
}

impl PointerKind {
    fn device(self) -> PointerDeviceKind {
        match self {
            Self::Mouse => PointerDeviceKind::Mouse,
            Self::Touch => PointerDeviceKind::Touch,
            Self::Stylus => PointerDeviceKind::Stylus,
        }
    }
}

/// An input or lifecycle event for an [`AppRunner`]. All positions and
/// sizes are in logical pixels.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AppEvent {
    /// The surface changed size or scale factor.
    Resized {
        /// The new size in logical pixels.
        logical_size: Size,
        /// The new number of physical pixels per logical pixel.
        scale_factor: f64,
    },
    /// A pointer touched the surface or the primary mouse button went
    /// down. Each such contact gets a fresh pointer id in the widgets.
    PointerDown {
        /// Identifies the pointer across down, move and up.
        pointer: u64,
        /// Where, in logical pixels from the top left of the surface.
        position: Offset,
        /// The device.
        kind: PointerKind,
    },
    /// A pointer moved: a drag while down, a hover otherwise (mice and
    /// pens only).
    PointerMove {
        /// Identifies the pointer.
        pointer: u64,
        /// The new position.
        position: Offset,
        /// The device.
        kind: PointerKind,
    },
    /// A pointer left the surface or the mouse buttons went up.
    PointerUp {
        /// Identifies the pointer.
        pointer: u64,
        /// Where it came up.
        position: Offset,
        /// The device.
        kind: PointerKind,
    },
    /// The platform stopped tracking a pointer that was down.
    PointerCancel {
        /// Identifies the pointer.
        pointer: u64,
        /// The last known position.
        position: Offset,
        /// The device.
        kind: PointerKind,
    },
    /// The set of pressed mouse buttons changed. Going from none to some
    /// is a down, from some to none an up, otherwise a move with the new
    /// buttons.
    MouseButtons {
        /// Identifies the mouse.
        pointer: u64,
        /// Where the mouse is.
        position: Offset,
        /// The buttons now pressed.
        buttons: PointerButtons,
    },
    /// A hovering pointer (a mouse) left the surface.
    PointerLeft {
        /// Identifies the pointer.
        pointer: u64,
    },
    /// A scroll wheel scrolled, at the mouse
    /// ([`MOUSE_POINTER`](crate::MOUSE_POINTER)). Delivered to
    /// [`Listener::on_pointer_signal`](molt_widgets::Listener::on_pointer_signal).
    Scroll {
        /// The pointer position.
        position: Offset,
        /// The scroll amount in logical pixels, with Flutter's sign
        /// convention: positive `dy` scrolls down (content moves up).
        delta: Offset,
    },
    /// A trackpad pan or pinch started.
    PanZoomStart {
        /// Identifies the trackpad gesture source.
        pointer: u64,
        /// The pointer position.
        position: Offset,
    },
    /// A trackpad pan or pinch changed.
    PanZoomUpdate {
        /// Identifies the trackpad gesture source.
        pointer: u64,
        /// Total pan since the start, logical pixels.
        pan: Offset,
        /// Total scale since the start.
        scale: f64,
        /// Total rotation since the start, radians clockwise.
        rotation: f64,
    },
    /// A trackpad pan or pinch ended.
    PanZoomEnd {
        /// Identifies the trackpad gesture source.
        pointer: u64,
    },
    /// A key went down, up or repeated. Sent to the focused widget.
    Key(KeyEvent),
    /// The surface gained (true) or lost (false) keyboard focus.
    FocusChanged(bool),
    /// The user asked to close the window.
    CloseRequested,
    /// The platform needs the surface drawn again, for example after it
    /// was exposed or reconfigured. The next frame is reported as changed
    /// even if nothing in the app changed.
    RedrawRequested,
    /// An input method event, delivered to the attached
    /// [`TextInput`] client with [`BuildOwner::handle_text_input_event`].
    Ime(TextInputEvent),
    /// The app moved to another lifecycle state: the platform resumed or
    /// suspended it, or the window was hidden or shown. Recorded on the
    /// [`WindowHandle`](crate::WindowHandle).
    Lifecycle(AppLifecycleState),
    /// The platform's light or dark preference changed. Updates the
    /// [`MediaQuery`] of a runner made with [`AppRunner::new_in_view`];
    /// ignored otherwise.
    PlatformBrightness(Brightness),
}

/// One drawn frame, borrowed from the [`AppRunner`] that drew it.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    /// The scene to render, already scaled to physical pixels.
    pub scene: &'a Scene,
    /// The surface width in physical pixels.
    pub physical_width: u32,
    /// The surface height in physical pixels.
    pub physical_height: u32,
    /// The color to clear the surface to before rendering the scene.
    pub base_color: peniko::Color,
    /// True when the scene, size, scale and background are the same as in
    /// the previous frame and no redraw was requested, so a binding that
    /// already presented that frame can skip presenting this one.
    pub unchanged: bool,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("physical_width", &self.physical_width)
            .field("physical_height", &self.physical_height)
            .field("base_color", &self.base_color)
            .field("unchanged", &self.unchanged)
            .finish_non_exhaustive()
    }
}

/// What the previous frame was drawn from.
#[derive(Clone, Debug)]
struct DrawnFrame {
    display_list: Arc<DisplayList>,
    logical_size: Size,
    scale_factor: f64,
    background: Color,
}

/// Whether a frame is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    /// Nothing changed since the last frame.
    Idle,
    /// Something may have changed.
    Frame,
    /// The platform needs the next frame presented even if nothing changed.
    ForcedFrame,
}

/// The app core: a widget tree, its input handling and frame production,
/// with no platform types.
pub struct AppRunner {
    owner: BuildOwner,
    encoder: molt_vello::SceneEncoder,
    scene: Scene,
    logical_size: Size,
    scale_factor: f64,
    background: Color,
    pointers: PointerConverter,
    now: Duration,
    pending: Pending,
    last: Option<DrawnFrame>,
    frame_count: u64,
    close_requested: bool,
    focused: bool,
    /// The semantics tree, while accessibility is on. `None` costs nothing.
    semantics: Option<SemanticsOwner>,
    /// Semantics actions resolved but not yet taken by the app.
    semantics_actions: Vec<ActionDispatch>,
    stats: FrameStats,
    /// The `MediaQuery` / `DefaultTargetPlatform` wrapper, when on.
    view: Option<View>,
}

impl fmt::Debug for AppRunner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppRunner")
            .field("owner", &self.owner)
            .field("logical_size", &self.logical_size)
            .field("scale_factor", &self.scale_factor)
            .field("background", &self.background)
            .field("pending", &self.pending)
            .field("frame_count", &self.frame_count)
            .finish_non_exhaustive()
    }
}

impl AppRunner {
    /// Mounts `root` and prepares a surface described by `config`. Nothing
    /// is laid out or drawn until [`draw_frame`](Self::draw_frame).
    ///
    /// # Errors
    ///
    /// [`ShellError::Build`] if the first build reports an error.
    ///
    /// The root is mounted as given: nothing provides a [`MediaQuery`].
    /// [`new_in_view`](Self::new_in_view) wraps it in one built from the
    /// surface, as the window does.
    pub fn new<M>(root: impl IntoWidget<M>, config: AppConfig) -> Result<Self, ShellError> {
        Self::create(root.into_widget(), config, None)
    }

    /// Mounts `root` inside a [`MediaQuery`] built from the surface (logical
    /// size, scale factor as the device pixel ratio) and `view` (brightness,
    /// text scale, padding), inside a [`DefaultTargetPlatform`] of
    /// `view.target_platform`. Flutter's `runApp` gets the same from its
    /// `View` and `WidgetsApp`. The wrapper follows
    /// [`AppEvent::Resized`] and [`AppEvent::PlatformBrightness`]; widgets
    /// that read the `MediaQuery` rebuild, the rest of the app does not.
    ///
    /// The root element of the owner is then the wrapper:
    /// [`app_root`](Self::app_root) is the element of `root`.
    ///
    /// # Errors
    ///
    /// [`ShellError::Build`] if the first build reports an error.
    pub fn new_in_view<M>(
        root: impl IntoWidget<M>,
        config: AppConfig,
        view: ViewConfig,
    ) -> Result<Self, ShellError> {
        Self::create(root.into_widget(), config, Some(view))
    }

    fn create(root: Widget, config: AppConfig, view: Option<ViewConfig>) -> Result<Self, ShellError> {
        let mut owner = BuildOwner::new();
        // `molt_text` has no system fonts: text needs a font collection,
        // and the bundled test fonts are the ones there are.
        if owner.service::<FontCollection>().is_none() {
            owner.insert_service(FontCollection::with_test_fonts());
        }
        let logical_size = sanitize_size(config.logical_size);
        let scale_factor = sanitize_scale(config.scale_factor);
        owner.insert_service(ClipboardService::in_memory());
        owner.insert_service(TextInput::new());
        owner.insert_service(WindowHandle::new("", logical_size, scale_factor));
        let view = if let Some(config) = view {
            let view = View {
                config,
                root,
                dirty: false,
            };
            owner.set_root(wrap_in_view(&view, logical_size, scale_factor))?;
            Some(view)
        } else {
            owner.set_root(root)?;
            None
        };
        Ok(Self {
            owner,
            encoder: molt_vello::SceneEncoder::new(),
            scene: Scene::new(),
            logical_size,
            scale_factor,
            background: config.background,
            pointers: PointerConverter::default(),
            now: Duration::ZERO,
            pending: Pending::Frame,
            last: None,
            frame_count: 0,
            close_requested: false,
            focused: true,
            semantics: None,
            semantics_actions: Vec::new(),
            view,
            stats: FrameStats::default(),
        })
    }

    /// Replaces the root widget. Like Flutter's `runApp` called again: the
    /// root element is updated in place when the widget types and keys
    /// match, so state below survives, otherwise the tree is replaced.
    ///
    /// # Errors
    ///
    /// [`ShellError::Build`] if the build reports an error. The tree stays
    /// consistent and the app keeps running.
    ///
    /// In a runner made with [`new_in_view`](Self::new_in_view) the new
    /// root goes inside the same view wrapper.
    pub fn set_root<M>(&mut self, root: impl IntoWidget<M>) -> Result<(), ShellError> {
        self.request_frame();
        let root = root.into_widget();
        let (logical_size, scale_factor) = (self.logical_size, self.scale_factor);
        match &mut self.view {
            Some(view) => {
                view.root = root;
                view.dirty = false;
                let wrapped = wrap_in_view(view, logical_size, scale_factor);
                self.owner.set_root(wrapped)?;
            }
            None => self.owner.set_root(root)?,
        }
        Ok(())
    }

    /// The element of the app's own root widget: the owner's root element,
    /// or in a runner made with [`new_in_view`](Self::new_in_view) the
    /// element below the view wrapper.
    pub fn app_root(&self) -> Option<ElementId> {
        let root = self.owner.root()?;
        if self.view.is_none() {
            return Some(root);
        }
        // MediaQuery, then DefaultTargetPlatform, then the app.
        let platform = self.owner.children(root).first().copied()?;
        self.owner.children(platform).first().copied()
    }

    /// The view settings of a runner made with
    /// [`new_in_view`](Self::new_in_view), `None` otherwise.
    pub fn view_config(&self) -> Option<ViewConfig> {
        self.view.as_ref().map(|v| v.config)
    }

    /// Changes the view settings of a runner made with
    /// [`new_in_view`](Self::new_in_view). The wrapper is rebuilt at the
    /// next frame; does nothing for a runner without one.
    pub fn set_view_config(&mut self, config: ViewConfig) {
        if let Some(view) = &mut self.view
            && view.config != config
        {
            view.config = config;
            view.dirty = true;
            self.request_frame();
        }
    }

    /// The [`MediaQueryData`] the app's root sees, in a runner made with
    /// [`new_in_view`](Self::new_in_view): up to date with the last
    /// resize and view change, even before the next frame applies it.
    pub fn media_query_data(&self) -> Option<MediaQueryData> {
        self.view
            .as_ref()
            .map(|v| media_data(&v.config, self.logical_size, self.scale_factor))
    }

    /// Marks the view wrapper for a rebuild at the next frame, after the
    /// size or scale changed.
    fn view_changed(&mut self) {
        if let Some(view) = &mut self.view {
            view.dirty = true;
        }
    }

    /// Inserts a render-tree service, such as the font collection text
    /// layout needs. Returns the previous value of that type.
    pub fn insert_service<T: Any>(&mut self, value: T) -> Option<T> {
        self.request_frame();
        self.owner.render_tree_mut().insert_service(value)
    }

    /// The widget pipeline.
    pub fn owner(&self) -> &BuildOwner {
        &self.owner
    }

    /// The widget pipeline, mutably. The next [`needs_frame`](Self::needs_frame)
    /// returns true, since the caller may have changed anything.
    pub fn owner_mut(&mut self) -> &mut BuildOwner {
        self.request_frame();
        &mut self.owner
    }

    /// The surface size in logical pixels.
    pub fn logical_size(&self) -> Size {
        self.logical_size
    }

    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    /// The surface size in physical pixels: the logical size times the
    /// scale factor, rounded to whole pixels.
    pub fn physical_size(&self) -> (u32, u32) {
        (
            to_physical(self.logical_size.width * self.scale_factor),
            to_physical(self.logical_size.height * self.scale_factor),
        )
    }

    /// The background color.
    pub fn background(&self) -> Color {
        self.background
    }

    /// Changes the background color.
    pub fn set_background(&mut self, color: Color) {
        if color != self.background {
            self.background = color;
            self.request_frame();
        }
    }

    /// Number of frames drawn so far, not counting frames reported as
    /// [`unchanged`](Frame::unchanged).
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    /// Whether a [`AppEvent::CloseRequested`] arrived.
    pub fn close_requested(&self) -> bool {
        self.close_requested
    }

    /// Whether the surface has keyboard focus, as last reported by
    /// [`AppEvent::FocusChanged`]. True until told otherwise.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether [`draw_frame`](Self::draw_frame) should be called: nothing
    /// has been drawn yet, a resize, root change or owner access may have
    /// changed what is on screen, a widget needs to rebuild (an event
    /// callback set state), a ticker is running (an animation wants the next
    /// frame), or a transient or post-frame callback is scheduled.
    pub fn needs_frame(&self) -> bool {
        self.has_pending_changes() || self.owner.needs_frame()
    }

    /// Whether something changed that the next frame must show: the part
    /// of [`needs_frame`](Self::needs_frame) that is not running tickers.
    /// A binding can pace frames that only tickers ask for (see
    /// [`has_active_tickers`](Self::has_active_tickers)) and draw right
    /// away when this is true.
    pub fn has_pending_changes(&self) -> bool {
        self.pending != Pending::Idle || self.owner.needs_build()
    }

    /// Whether a ticker runs (an animation, a blinking caret), so frames
    /// keep coming until it stops.
    pub fn has_active_tickers(&self) -> bool {
        self.owner.has_active_tickers()
    }

    /// The app clock: the time of the last [`set_time`](Self::set_time).
    pub fn now(&self) -> Duration {
        self.now
    }

    /// Moves the app clock to `now` (it never goes back) and fires the
    /// gesture timers that are due, such as a long press. Returns how many
    /// callbacks ran.
    pub fn set_time(&mut self, now: Duration) -> usize {
        if now > self.now {
            self.now = now;
        }
        self.owner.advance_time(self.now)
    }

    /// Moves the app clock forward by `by`. See [`set_time`](Self::set_time).
    pub fn advance_time(&mut self, by: Duration) -> usize {
        self.set_time(self.now.saturating_add(by))
    }

    /// When the next gesture timer is due, on the app clock. A binding
    /// should wake up then and call [`set_time`](Self::set_time).
    pub fn next_wakeup(&self) -> Option<Duration> {
        self.owner.next_gesture_deadline()
    }

    /// The mouse cursor the widgets under the mouse ask for.
    pub fn mouse_cursor(&self) -> MouseCursor {
        self.owner.mouse_cursor()
    }

    /// Asks for a frame, unless a forced one is already pending.
    fn request_frame(&mut self) {
        if self.pending == Pending::Idle {
            self.pending = Pending::Frame;
        }
    }

    /// Handles one event. Returns true if the event did something: a
    /// pointer event reached at least one callback, a key event was
    /// handled, the surface changed, or a redraw or close was requested.
    ///
    /// Pointer and key events run widget callbacks right away. Whatever
    /// they change shows up in [`needs_frame`](Self::needs_frame); an event
    /// that changes nothing asks for no frame.
    pub fn handle_event(&mut self, event: AppEvent) -> bool {
        let now = self.now;
        match event {
            AppEvent::Resized {
                logical_size,
                scale_factor,
            } => {
                let logical_size = sanitize_size(logical_size);
                let scale_factor = sanitize_scale(scale_factor);
                if logical_size == self.logical_size && scale_factor == self.scale_factor {
                    return false;
                }
                self.logical_size = logical_size;
                self.scale_factor = scale_factor;
                if let Some(handle) = self.owner.service_mut::<WindowHandle>() {
                    handle.set_metrics(logical_size, scale_factor);
                }
                self.view_changed();
                self.request_frame();
                true
            }
            AppEvent::PlatformBrightness(brightness) => match self.view_config() {
                Some(config) if config.platform_brightness != brightness => {
                    self.set_view_config(config.with_platform_brightness(brightness));
                    true
                }
                _ => false,
            },
            AppEvent::Key(event) => self.owner.handle_key_event(event),
            AppEvent::FocusChanged(focused) => {
                self.focused = focused;
                if let Some(handle) = self.owner.service_mut::<WindowHandle>() {
                    handle.set_focused(focused);
                    match (handle.lifecycle(), focused) {
                        (AppLifecycleState::Resumed, false) => {
                            handle.set_lifecycle(AppLifecycleState::Inactive);
                        }
                        (AppLifecycleState::Inactive, true) => {
                            handle.set_lifecycle(AppLifecycleState::Resumed);
                        }
                        _ => {}
                    }
                }
                let ran = if focused {
                    false
                } else {
                    let events = self.pointers.cancel_all(now);
                    self.dispatch(events)
                };
                self.owner.set_app_focused(focused);
                ran
            }
            AppEvent::CloseRequested => {
                self.close_requested = true;
                true
            }
            AppEvent::RedrawRequested => {
                self.pending = Pending::ForcedFrame;
                true
            }
            AppEvent::Ime(event) => self.owner.handle_text_input_event(event),
            AppEvent::Lifecycle(state) => {
                let focused = self.focused;
                let Some(handle) = self.owner.service_mut::<WindowHandle>() else {
                    return false;
                };
                // Visible again: resumed or inactive, by focus.
                let state = match state {
                    AppLifecycleState::Resumed if !focused => AppLifecycleState::Inactive,
                    other => other,
                };
                if handle.lifecycle() == state {
                    return false;
                }
                handle.set_lifecycle(state);
                if state != AppLifecycleState::Paused && state != AppLifecycleState::Hidden {
                    self.pending = Pending::ForcedFrame;
                }
                true
            }
            pointer => {
                let events = self.pointer_events(&pointer, now);
                self.dispatch(events)
            }
        }
    }

    /// The pointer events for a pointer report.
    fn pointer_events(&mut self, event: &AppEvent, now: Duration) -> Vec<PointerEvent> {
        match *event {
            AppEvent::PointerDown {
                pointer,
                position,
                kind,
            } => self.pointers.down(pointer, kind.device(), position, now),
            AppEvent::PointerMove {
                pointer,
                position,
                kind,
            } => self.pointers.moved(pointer, kind.device(), position, now),
            AppEvent::PointerUp {
                pointer,
                position,
                kind,
            } => self.pointers.up(pointer, kind.device(), position, now),
            AppEvent::PointerCancel {
                pointer, position, ..
            } => self.pointers.cancel(pointer, position, now),
            AppEvent::MouseButtons {
                pointer,
                position,
                buttons,
            } => self
                .pointers
                .buttons(pointer, PointerDeviceKind::Mouse, position, buttons, now),
            AppEvent::PointerLeft { pointer } => self.pointers.left(pointer, now),
            AppEvent::Scroll { position, delta } => self.pointers.scroll(MOUSE_POINTER, position, delta, now),
            AppEvent::PanZoomStart { pointer, position } => {
                self.pointers.pan_zoom_start(pointer, position, now)
            }
            AppEvent::PanZoomUpdate {
                pointer,
                pan,
                scale,
                rotation,
            } => self.pointers.pan_zoom_update(pointer, pan, scale, rotation, now),
            AppEvent::PanZoomEnd { pointer } => self.pointers.pan_zoom_end(pointer, now),
            _ => Vec::new(),
        }
    }

    /// Sends pointer events to the widgets. Returns whether any callback
    /// ran.
    fn dispatch(&mut self, events: Vec<PointerEvent>) -> bool {
        let mut ran = 0;
        for event in events {
            ran += self.owner.handle_pointer_event(event);
        }
        ran > 0
    }

    /// Runs a frame and returns the scene to present.
    ///
    /// Ticks the running tickers with the app clock as the frame
    /// timestamp (Flutter's `handleBeginFrame`), builds dirty widgets, lays the root out with tight constraints of
    /// the logical size, paints, and encodes the display list into the
    /// scene scaled by the scale factor. When the display list (by
    /// pointer), size, scale and background match the previous frame, the
    /// scene is not encoded again and the frame is reported as
    /// [`unchanged`](Frame::unchanged), unless a
    /// [`AppEvent::RedrawRequested`] arrived since.
    ///
    /// # Errors
    ///
    /// [`ShellError::Frame`] with the first error of the frame. The tree
    /// stays usable and the previous scene is kept.
    pub fn draw_frame(&mut self) -> Result<Frame<'_>, ShellError> {
        let forced = self.pending == Pending::ForcedFrame;
        self.pending = Pending::Idle;
        let constraints = BoxConstraints::tight(self.logical_size);

        // The phases of `BuildOwner::pump`, run one by one so each can be
        // timed. `pump` then finds nothing to build or lay out, paints and
        // runs the post-frame mouse check. Every phase runs even when an
        // earlier one fails, as in `pump`.
        let started = Instant::now();
        // A resize or view change since the last frame: update the
        // wrapper. Its `MediaQuery` marks its dependents dirty, and the
        // app's own widget is the same value, so nothing else rebuilds.
        let view_result = match &mut self.view {
            Some(view) if view.dirty => {
                view.dirty = false;
                let wrapped = wrap_in_view(view, self.logical_size, self.scale_factor);
                self.owner.set_root(wrapped)
            }
            _ => Ok(()),
        };
        self.owner.begin_frame(self.now);
        let build_result = view_result.and(self.owner.build_scope());
        let built = Instant::now();
        let layout = match self.owner.render_tree().root() {
            Some(root) => self.owner.render_tree_mut().layout(root, constraints).map(|_| ()),
            None => Ok(()),
        };
        let laid_out = Instant::now();
        let output = self.owner.pump(constraints);
        let painted = Instant::now();
        build_result.map_err(FrameError::Build)?;
        layout.map_err(FrameError::Layout)?;
        let output = output?;

        let same = self.last.as_ref().is_some_and(|last| {
            Arc::ptr_eq(&last.display_list, &output.display_list)
                && last.logical_size == self.logical_size
                && last.scale_factor == self.scale_factor
                && last.background == self.background
        });
        if !same {
            self.scene.reset();
            self.encoder.encode(
                &output.display_list,
                &mut self.scene,
                Affine::scale(self.scale_factor, self.scale_factor),
            );
            self.last = Some(DrawnFrame {
                display_list: output.display_list,
                logical_size: self.logical_size,
                scale_factor: self.scale_factor,
                background: self.background,
            });
        }
        let encoded = Instant::now();
        let unchanged = same && !forced;
        if !unchanged {
            self.frame_count += 1;
        }
        self.stats = FrameStats {
            frame: self.frame_count,
            build: built - started,
            layout: laid_out - built,
            paint: painted - laid_out,
            encode: encoded - painted,
            render: Duration::ZERO,
            semantics: Duration::ZERO,
        };
        let (physical_width, physical_height) = self.physical_size();
        Ok(Frame {
            scene: &self.scene,
            physical_width,
            physical_height,
            base_color: molt_vello::to_peniko_color(self.background),
            unchanged,
        })
    }

    /// How long the phases of the last [`draw_frame`](Self::draw_frame)
    /// took, plus the render time the binding reported and the last
    /// semantics update.
    pub fn frame_stats(&self) -> FrameStats {
        self.stats
    }

    /// Records how long rendering and presenting the last frame took, for
    /// [`frame_stats`](Self::frame_stats). Called by bindings.
    pub fn record_render_time(&mut self, render: Duration) {
        self.stats.render = render;
    }

    // -----------------------------------------------------------------------
    // Services.

    /// The window handle service: title, fullscreen and close requests,
    /// scale factor, lifecycle state.
    pub fn window_handle(&self) -> Option<&WindowHandle> {
        self.owner.service::<WindowHandle>()
    }

    /// The window handle service, mutably.
    pub fn window_handle_mut(&mut self) -> Option<&mut WindowHandle> {
        self.owner.service_mut::<WindowHandle>()
    }

    /// Takes the requests widgets made of the window since the last call.
    /// A [`WindowRequest::Close`] also sets
    /// [`close_requested`](Self::close_requested). Bindings call this after
    /// every event and frame and apply the rest.
    pub fn take_window_requests(&mut self) -> Vec<WindowRequest> {
        let requests = self
            .owner
            .service_mut::<WindowHandle>()
            .map(WindowHandle::take_requests)
            .unwrap_or_default();
        if requests.contains(&WindowRequest::Close) {
            self.close_requested = true;
        }
        requests
    }

    /// What the focused text widget wants from input methods. Bindings
    /// read this after every event and frame.
    pub fn text_input_state(&self) -> TextInputState {
        self.owner.text_input_state()
    }

    // -----------------------------------------------------------------------
    // Semantics.

    /// Turns the semantics tree on or off. While off (the default) nothing
    /// semantic is computed. Turning it on schedules a full rebuild for the
    /// next [`semantics_update`](Self::semantics_update); turning it off
    /// drops the tree.
    pub fn set_semantics_enabled(&mut self, enabled: bool) {
        if enabled == self.semantics.is_some() {
            return;
        }
        if enabled {
            self.semantics = Some(SemanticsOwner::new());
            let render = self.owner.render_tree_mut();
            if let Some(root) = render.root() {
                render.mark_needs_semantics_update(root);
            }
        } else {
            self.semantics = None;
            self.semantics_actions.clear();
        }
    }

    /// Whether the semantics tree is on.
    pub fn semantics_enabled(&self) -> bool {
        self.semantics.is_some()
    }

    /// The semantics tree, while it is on.
    pub fn semantics_owner(&self) -> Option<&SemanticsOwner> {
        self.semantics.as_ref()
    }

    /// Brings the semantics tree up to date with the render tree and
    /// returns what changed since the last call, or `None` when semantics
    /// are off, nothing changed, or the tree needs layout (draw a frame
    /// first). The first update after turning semantics on holds every
    /// node.
    pub fn semantics_update(&mut self) -> Option<SemanticsUpdate> {
        let semantics = self.semantics.as_mut()?;
        let started = Instant::now();
        let update = self.owner.flush_semantics(semantics);
        self.stats.semantics = started.elapsed();
        update
    }

    /// Handles an action the platform sent to semantics node `node`, such
    /// as a screen reader activating a button.
    ///
    /// Resolves which render object registered the action
    /// ([`SemanticsOwner::perform_action`]) and runs the widget callback
    /// for it with [`BuildOwner::perform_semantics_action`] (a
    /// [`Semantics`](molt_widgets::Semantics) or
    /// [`GestureDetector`](molt_widgets::GestureDetector) callback, or a
    /// scroll of the enclosing scrollable). A dispatch no widget handled
    /// is queued for [`take_semantics_actions`](Self::take_semantics_actions).
    /// Returns the dispatch, or `None` when semantics are off or nothing
    /// registered the action there.
    pub fn perform_semantics_action(
        &mut self,
        node: NodeId,
        action: SemanticsAction,
        args: ActionArgs,
    ) -> Option<ActionDispatch> {
        let dispatch = self.semantics.as_ref()?.perform_action(node, action, args)?;
        if self.owner.perform_semantics_action(&dispatch) {
            self.request_frame();
        } else {
            self.semantics_actions.push(dispatch.clone());
        }
        Some(dispatch)
    }

    /// Takes the semantics actions resolved since the last call that no
    /// widget handled, oldest first. See
    /// [`perform_semantics_action`](Self::perform_semantics_action).
    pub fn take_semantics_actions(&mut self) -> Vec<ActionDispatch> {
        std::mem::take(&mut self.semantics_actions)
    }

    /// The display list of the last drawn frame.
    pub fn display_list(&self) -> Option<&Arc<DisplayList>> {
        self.last.as_ref().map(|last| &last.display_list)
    }
}

/// The media data of a view of `logical_size` at `scale_factor`.
fn media_data(config: &ViewConfig, logical_size: Size, scale_factor: f64) -> MediaQueryData {
    MediaQueryData::from_view(logical_size, scale_factor)
        .with_text_scale_factor(config.text_scale_factor)
        .with_padding(config.padding)
        .with_platform_brightness(config.platform_brightness)
}

/// The app's root inside the view wrapper: a `MediaQuery` above a
/// `DefaultTargetPlatform`.
fn wrap_in_view(view: &View, logical_size: Size, scale_factor: f64) -> Widget {
    MediaQuery::new(
        media_data(&view.config, logical_size, scale_factor),
        DefaultTargetPlatform::new(view.config.target_platform, view.root.clone()),
    )
    .into_widget()
}

/// Rounds a physical length to whole pixels, clamped to `u32`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is rounded and clamped to the u32 range first"
)]
pub(crate) fn to_physical(length: f64) -> u32 {
    if length.is_nan() {
        return 0;
    }
    length.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// Replaces negative or non-finite sizes with zero.
fn sanitize_size(size: Size) -> Size {
    let clean = |v: f64| if v.is_finite() && v > 0.0 { v } else { 0.0 };
    Size::new(clean(size.width), clean(size.height))
}

/// Replaces a non-positive or non-finite scale factor with 1.
fn sanitize_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_rounding() {
        assert_eq!(to_physical(799.6), 800);
        assert_eq!(to_physical(-3.0), 0);
        assert_eq!(to_physical(f64::NAN), 0);
        assert_eq!(to_physical(f64::INFINITY), u32::MAX);
    }

    #[test]
    fn bad_config_values_are_sanitized() {
        assert_eq!(sanitize_scale(0.0), 1.0);
        assert_eq!(sanitize_scale(f64::NAN), 1.0);
        assert_eq!(sanitize_size(Size::new(-1.0, f64::INFINITY)), Size::ZERO);
    }
}
