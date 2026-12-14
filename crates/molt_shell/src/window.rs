//! The desktop window binding: winit events in, vello frames presented.
//!
//! A thin layer over [`AppRunner`]. It translates winit's events into
//! [`AppEvent`]s (physical to logical pixels), asks for a redraw only when
//! the app [`needs_frame`](AppRunner::needs_frame), and presents frames the
//! way `vello::util` intends: vello renders with a compute shader into the
//! surface's intermediate `Rgba8Unorm` target (`RenderSurface::target_view`),
//! then the surface's `TextureBlitter` copies that into the swapchain
//! texture, which is presented.
//!
//! Input: mouse buttons, movement, wheel, touches, trackpad pan/pinch/
//! rotation and keys become [`AppEvent`]s; window focus goes to the focus
//! system. The binding keeps the app clock on a monotonic [`Instant`],
//! wakes the event loop for the next gesture timer
//! (`ControlFlow::WaitUntil`), keeps drawing while an animation runs, and
//! shows the cursor the widgets under the mouse ask for.
//!
//! Platform services: input method events go to the
//! [`TextInput`](crate::TextInput) service and its state turns the input
//! method on and places its candidate window; [`WindowHandle`](crate::WindowHandle)
//! requests (title, fullscreen, close) are applied after every event and
//! frame; the app lifecycle (resumed, suspended, occluded) is forwarded;
//! the system clipboard and fonts are installed at startup (features
//! `clipboard` and `system-fonts`); and with feature `accesskit` an
//! AccessKit adapter exposes the semantics tree to screen readers,
//! computing semantics only while the platform has accessibility on.
//!
//! One window per app: multiple windows are out of scope for now.

use std::sync::Arc;
use std::time::{Duration, Instant};

use molt_core::{Offset, Size};
use molt_widgets::{
    Brightness, IntoWidget, KeyEvent, KeyEventKind, LogicalKey, Modifiers, MouseCursor, PhysicalKey,
    PointerButtons, TextInputType,
};
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu;
use vello::{AaConfig, RenderParams, Renderer};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey as WinitPhysicalKey};
use winit::window::{CursorIcon, Fullscreen, ImePurpose, Theme, Window, WindowId, WindowLevel};

use crate::headless::new_renderer;
use crate::{
    AppEvent, AppLifecycleState, AppRunner, MOUSE_POINTER, PointerKind, ShellError, TextInputEvent,
    TextInputState, ViewConfig, WindowConfig, WindowHandle, WindowRequest,
};

/// Events sent to the event loop from other threads.
#[derive(Debug)]
enum UserEvent {
    /// The AccessKit adapter: accessibility turned on or off, or an
    /// assistive technology asked for an action.
    #[cfg(feature = "accesskit")]
    AccessKit(accesskit_winit::Event),
}

#[cfg(feature = "accesskit")]
impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// The AccessKit adapter of the window and the tree mirrored to it.
#[cfg(feature = "accesskit")]
struct Accessibility {
    adapter: accesskit_winit::Adapter,
    tree: crate::accessibility::AccessKitTree,
    /// Whether an assistive technology asked for the tree.
    active: bool,
    /// Whether the next sync must send the whole tree.
    needs_full_tree: bool,
}

/// The pointer id of trackpad gestures.
const TRACKPAD_POINTER: u64 = u64::MAX;

/// Logical pixels per line for wheels that scroll in lines. Flutter's
/// desktop embedders use a similar step.
const SCROLL_LINE_HEIGHT: f64 = 20.0;

/// The swapchain present mode.
const PRESENT_MODE: wgpu::PresentMode = wgpu::PresentMode::AutoVsync;

/// The frame interval when the monitor does not report its refresh rate.
const DEFAULT_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

/// Opens a window showing `root` and runs the event loop until the window
/// is closed. Must be called on the main thread.
///
/// The root is wrapped in a `MediaQuery` built from the window (logical
/// size, scale factor, the platform theme when winit reports one, text
/// scale 1, no padding) and a `DefaultTargetPlatform` of the host, kept up
/// to date on resize, scale and theme changes (see
/// [`AppRunner::new_in_view`]).
///
/// # Errors
///
/// A build error from mounting `root`, an event loop or window creation
/// error, a GPU or surface error, or the first frame error. Errors while
/// running close the window and are returned here.
pub fn run_app<M>(root: impl IntoWidget<M>, config: WindowConfig) -> Result<(), ShellError> {
    let mut runner = AppRunner::new_in_view(root, config.app_config(1.0), ViewConfig::default())?;
    install_platform_services(&mut runner, &config);
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut shell = WindowShell {
        #[cfg(feature = "accesskit")]
        proxy: event_loop.create_proxy(),
        #[cfg(feature = "accesskit")]
        accessibility: None,
        ime_state: TextInputState::default(),
        config,
        runner,
        render_cx: RenderContext::new(),
        renderers: Vec::new(),
        active: None,
        suspended_window: None,
        cursor: None,
        buttons: PointerButtons::NONE,
        start: Instant::now(),
        modifiers: Modifiers::NONE,
        trackpad: None,
        shown_cursor: None,
        redraw_scheduled: false,
        occluded: false,
        frame_interval: DEFAULT_FRAME_INTERVAL,
        last_frame: None,
        presented: 0,
        error: None,
    };
    event_loop.run_app(&mut shell)?;
    shell.error.map_or(Ok(()), Err)
}

/// Replaces the headless defaults with the platform's: the window title on
/// the window handle, the system clipboard, and the system UI font.
fn install_platform_services(runner: &mut AppRunner, config: &WindowConfig) {
    let size = runner.logical_size();
    let scale = runner.scale_factor();
    runner.insert_service(WindowHandle::new(config.title.clone(), size, scale));
    crate::clipboard::install_system_clipboard(runner.owner_mut());
    #[cfg(feature = "system-fonts")]
    if config.system_fonts
        && let Some(fonts) = runner.owner_mut().service_mut::<molt_text::FontCollection>()
    {
        // Keeps the bundled fonts as a fallback when nothing is found.
        let _ = crate::load_system_fonts(fonts);
    }
}

/// A window with its surface.
struct ActiveWindow {
    // Field order matters for drop order: the surface goes first.
    surface: RenderSurface<'static>,
    window: Arc<Window>,
}

/// What happened when a frame was to be presented.
enum Present {
    /// Nothing to do: the frame was unchanged or the window is empty.
    Skipped,
    /// The frame is on screen.
    Presented,
    /// No swapchain texture this time. Draw again soon.
    Retry,
    /// The window is hidden. Draw again when it shows.
    RetryWhenVisible,
    /// The surface is gone and must be recreated.
    Lost,
}

/// The winit application handler.
struct WindowShell {
    #[cfg(feature = "accesskit")]
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    #[cfg(feature = "accesskit")]
    accessibility: Option<Accessibility>,
    /// The input method state last applied to the window.
    ime_state: TextInputState,
    config: WindowConfig,
    runner: AppRunner,
    render_cx: RenderContext,
    /// One renderer per device in `render_cx.devices`, created on demand.
    renderers: Vec<Option<Renderer>>,
    active: Option<ActiveWindow>,
    /// The window kept across a suspend, when the surface is dropped.
    suspended_window: Option<Arc<Window>>,
    /// The last mouse position in logical pixels.
    cursor: Option<Offset>,
    /// The mouse buttons held.
    buttons: PointerButtons,
    /// The origin of the app clock.
    start: Instant,
    /// The modifier keys the platform reports as held.
    modifiers: Modifiers,
    /// The trackpad gesture in progress: total pan, scale, rotation.
    trackpad: Option<(Offset, f64, f64)>,
    /// The cursor last set on the window.
    shown_cursor: Option<MouseCursor>,
    /// Whether we asked winit for a redraw that has not arrived yet. A
    /// redraw that arrives without one came from the platform.
    redraw_scheduled: bool,
    occluded: bool,
    /// The monitor's frame interval, for pacing frames only tickers ask
    /// for.
    frame_interval: Duration,
    /// When the last frame started and whether it was presented.
    last_frame: Option<(Instant, bool)>,
    presented: u64,
    error: Option<ShellError>,
}

impl WindowShell {
    /// Records the first error and stops the event loop.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: ShellError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
        event_loop.exit();
    }

    /// Creates the window (or takes back the suspended one) and its surface.
    fn activate(&mut self, event_loop: &ActiveEventLoop) -> Result<(), ShellError> {
        let window = if let Some(window) = self.suspended_window.take() {
            window
        } else {
            let window = Arc::new(event_loop.create_window(window_attributes(&self.config))?);
            // The AccessKit adapter must exist before the window is shown.
            #[cfg(feature = "accesskit")]
            {
                let adapter =
                    accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, self.proxy.clone());
                self.accessibility = Some(Accessibility {
                    adapter,
                    tree: crate::accessibility::AccessKitTree::new(
                        self.config.title.clone(),
                        window.scale_factor(),
                    ),
                    active: false,
                    needs_full_tree: false,
                });
            }
            window.set_visible(true);
            // Input methods stay off until a text widget asks.
            window.set_ime_allowed(false);
            self.ime_state = TextInputState::default();
            window
        };
        self.frame_interval = window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz())
            .filter(|&mhz| mhz > 0)
            .map_or(DEFAULT_FRAME_INTERVAL, |mhz| {
                Duration::from_nanos(1_000_000_000_000 / u64::from(mhz))
            });
        if let Some(theme) = window.theme() {
            self.runner
                .handle_event(AppEvent::PlatformBrightness(brightness_of(theme)));
        }
        let size = window.inner_size();
        let scale_factor = window.scale_factor();
        self.runner.handle_event(AppEvent::Resized {
            logical_size: logical_size(size, scale_factor),
            scale_factor,
        });
        let surface = pollster::block_on(self.render_cx.create_surface(
            Arc::clone(&window),
            size.width.max(1),
            size.height.max(1),
            PRESENT_MODE,
        ))?;
        ensure_renderer(&self.render_cx, &mut self.renderers, surface.dev_id)?;
        // A new surface has no content, whatever the app thinks.
        self.runner.handle_event(AppEvent::RedrawRequested);
        window.request_redraw();
        self.redraw_scheduled = true;
        self.active = Some(ActiveWindow { surface, window });
        Ok(())
    }

    /// Draws a frame and presents it if it changed.
    fn render(&mut self, event_loop: &ActiveEventLoop) -> Result<(), ShellError> {
        let Self {
            runner,
            render_cx,
            renderers,
            active,
            ..
        } = self;
        let Some(active) = active.as_mut() else {
            return Ok(());
        };
        let started = Instant::now();
        let outcome = present_frame(runner, render_cx, renderers, active)?;
        if matches!(outcome, Present::Presented) {
            runner.record_render_time(started.elapsed());
        }
        self.last_frame = Some((started, matches!(outcome, Present::Presented)));
        match outcome {
            Present::Skipped => {}
            Present::Presented => {
                self.presented += 1;
                if self.config.exit_after_frames.is_some_and(|n| self.presented >= n) {
                    event_loop.exit();
                }
            }
            Present::Retry => {
                self.runner.handle_event(AppEvent::RedrawRequested);
                active.window.request_redraw();
                self.redraw_scheduled = true;
            }
            Present::RetryWhenVisible => {
                self.occluded = true;
                self.runner.handle_event(AppEvent::RedrawRequested);
            }
            Present::Lost => {
                if let Some(old) = self.active.take() {
                    // Drop the old surface before making a new one for the
                    // same window.
                    self.suspended_window = Some(old.window);
                }
                self.activate(event_loop)?;
            }
        }
        Ok(())
    }

    /// Translates pointer and keyboard events.
    fn input_event(&mut self, event: WindowEvent, scale_factor: f64) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let position = logical_position(position, scale_factor);
                self.cursor = Some(position);
                self.send(AppEvent::PointerMove {
                    pointer: MOUSE_POINTER,
                    position,
                    kind: PointerKind::Mouse,
                });
            }
            WindowEvent::CursorLeft { .. } => {
                if self.buttons.is_empty() {
                    self.cursor = None;
                    self.send(AppEvent::PointerLeft {
                        pointer: MOUSE_POINTER,
                    });
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(position) = self.cursor else {
                    return;
                };
                let bit = match button {
                    MouseButton::Left => PointerButtons::PRIMARY,
                    MouseButton::Right => PointerButtons::SECONDARY,
                    MouseButton::Middle => PointerButtons::TERTIARY,
                    MouseButton::Back => PointerButtons::BACK,
                    MouseButton::Forward => PointerButtons::FORWARD,
                    MouseButton::Other(_) => return,
                };
                self.buttons = match state {
                    ElementState::Pressed => self.buttons | bit,
                    ElementState::Released => PointerButtons(self.buttons.0 & !bit.0),
                };
                self.send(AppEvent::MouseButtons {
                    pointer: MOUSE_POINTER,
                    position,
                    buttons: self.buttons,
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // winit's deltas move the content (positive is right and
                // down). Flutter's scroll delta is the opposite.
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Offset::new(
                        -f64::from(x) * SCROLL_LINE_HEIGHT,
                        -f64::from(y) * SCROLL_LINE_HEIGHT,
                    ),
                    MouseScrollDelta::PixelDelta(pixels) => {
                        let logical = logical_position(pixels, scale_factor);
                        Offset::new(-logical.dx, -logical.dy)
                    }
                };
                self.send(AppEvent::Scroll {
                    position: self.cursor.unwrap_or_default(),
                    delta,
                });
            }
            WindowEvent::Touch(touch) => self.send(touch_event(&touch, scale_factor)),
            WindowEvent::PanGesture { delta, phase, .. } => {
                let delta = Offset::new(
                    f64::from(delta.x) / scale_factor,
                    f64::from(delta.y) / scale_factor,
                );
                self.trackpad_event(phase, |(pan, scale, rotation)| (pan + delta, scale, rotation));
            }
            WindowEvent::PinchGesture { delta, phase, .. } => {
                self.trackpad_event(phase, |(pan, scale, rotation)| {
                    (pan, scale * (1.0 + delta), rotation)
                });
            }
            WindowEvent::RotationGesture { delta, phase, .. } => {
                // winit: degrees, counterclockwise. Flutter: radians, clockwise.
                let delta = -f64::from(delta).to_radians();
                self.trackpad_event(phase, |(pan, scale, rotation)| (pan, scale, rotation + delta));
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers_of(modifiers.state()),
            WindowEvent::ThemeChanged(theme) => {
                self.send(AppEvent::PlatformBrightness(brightness_of(theme)));
            }
            WindowEvent::Ime(ime) => self.send(AppEvent::Ime(match ime {
                Ime::Enabled => TextInputEvent::Enabled,
                Ime::Preedit(text, cursor) => TextInputEvent::Preedit { text, cursor },
                Ime::Commit(text) => TextInputEvent::Commit(text),
                Ime::Disabled => TextInputEvent::Disabled,
            })),
            // Synthetic presses report keys held when the window gained
            // focus; the focus system starts with no keys held.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let key = key_event(&event, self.modifiers);
                self.send(AppEvent::Key(key));
            }
            _ => {}
        }
    }

    /// Feeds a trackpad gesture phase to the app: start, an update with
    /// the totals `update` computes from the previous ones, or the end.
    fn trackpad_event(
        &mut self,
        phase: TouchPhase,
        update: impl FnOnce((Offset, f64, f64)) -> (Offset, f64, f64),
    ) {
        let pointer = TRACKPAD_POINTER;
        if phase == TouchPhase::Started || self.trackpad.is_none() {
            if self.trackpad.is_none() {
                self.trackpad = Some((Offset::ZERO, 1.0, 0.0));
                self.send(AppEvent::PanZoomStart {
                    pointer,
                    position: self.cursor.unwrap_or_default(),
                });
            }
            if phase == TouchPhase::Started {
                return;
            }
        }
        match phase {
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.trackpad = None;
                self.send(AppEvent::PanZoomEnd { pointer });
            }
            TouchPhase::Started | TouchPhase::Moved => {
                let totals = update(self.trackpad.unwrap_or((Offset::ZERO, 1.0, 0.0)));
                self.trackpad = Some(totals);
                let (pan, scale, rotation) = totals;
                self.send(AppEvent::PanZoomUpdate {
                    pointer,
                    pan,
                    scale,
                    rotation,
                });
            }
        }
    }

    /// Moves the app clock to now.
    fn tick_clock(&mut self) {
        self.runner.set_time(self.start.elapsed());
    }

    /// Shows the cursor the widgets ask for, if it changed.
    fn update_cursor(&mut self) {
        let cursor = self.runner.mouse_cursor();
        if self.shown_cursor == Some(cursor) {
            return;
        }
        self.shown_cursor = Some(cursor);
        let Some(active) = &self.active else {
            return;
        };
        match cursor_icon(cursor) {
            Some(icon) => {
                active.window.set_cursor_visible(true);
                active.window.set_cursor(icon);
            }
            None => active.window.set_cursor_visible(false),
        }
    }

    /// Forwards a translated event to the app, on a fresh clock.
    fn send(&mut self, event: AppEvent) {
        self.tick_clock();
        self.runner.handle_event(event);
        self.update_cursor();
        self.apply_app_requests();
    }

    /// Applies what the app asked of the window since the last call:
    /// window handle requests and the input method state.
    fn apply_app_requests(&mut self) {
        let requests = self.runner.take_window_requests();
        let ime = self.runner.text_input_state();
        let Some(active) = &self.active else {
            return;
        };
        let window = &active.window;
        for request in requests {
            match request {
                WindowRequest::SetTitle(title) => {
                    window.set_title(&title);
                    #[cfg(feature = "accesskit")]
                    if let Some(a11y) = &mut self.accessibility {
                        a11y.tree.set_title(&title);
                    }
                }
                WindowRequest::SetFullscreen(on) => {
                    window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
                }
                // `close_requested` is now set; the event loop exits.
                _ => {}
            }
        }
        if ime != self.ime_state {
            if ime.active != self.ime_state.active {
                window.set_ime_allowed(ime.active);
            }
            let purpose = ime_purpose(&ime);
            if ime.active && (!self.ime_state.active || purpose != ime_purpose(&self.ime_state)) {
                window.set_ime_purpose(purpose);
            }
            if ime.active
                && let Some(area) = ime.cursor_area
            {
                window.set_ime_cursor_area(
                    LogicalPosition::new(area.left, area.top),
                    LogicalSize::new(area.width().max(1.0), area.height().max(1.0)),
                );
            }
            self.ime_state = ime;
        }
    }

    /// Sends the semantics changes of the last frame to the AccessKit
    /// adapter, while an assistive technology is listening.
    #[cfg(feature = "accesskit")]
    fn sync_accessibility(&mut self) {
        let Some(a11y) = &mut self.accessibility else {
            return;
        };
        if !a11y.active {
            return;
        }
        a11y.tree.set_scale_factor(self.runner.scale_factor());
        let update = self.runner.semantics_update();
        let incremental = update.as_ref().map(|u| a11y.tree.apply(u));
        if std::mem::take(&mut a11y.needs_full_tree) {
            let tree = &a11y.tree;
            a11y.adapter.update_if_active(|| tree.full_update());
        } else if let Some(update) = incremental {
            a11y.adapter.update_if_active(|| update);
        }
    }

    #[cfg(not(feature = "accesskit"))]
    #[expect(clippy::unused_self, reason = "same signature as with the feature")]
    fn sync_accessibility(&mut self) {}
}

/// The winit attributes for `config`. The window starts hidden; it is
/// shown once the accessibility adapter is attached.
fn window_attributes(config: &WindowConfig) -> winit::window::WindowAttributes {
    let size = config.size;
    let mut attributes = Window::default_attributes()
        .with_title(config.title.clone())
        .with_inner_size(LogicalSize::new(size.width, size.height))
        .with_resizable(config.resizable)
        .with_decorations(config.decorations)
        .with_transparent(config.transparent)
        .with_visible(false)
        .with_window_level(if config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });
    if let Some(min) = config.min_size {
        attributes = attributes.with_min_inner_size(LogicalSize::new(min.width, min.height));
    }
    if let Some(max) = config.max_size {
        attributes = attributes.with_max_inner_size(LogicalSize::new(max.width, max.height));
    }
    if let Some(position) = config.position {
        attributes = attributes.with_position(LogicalPosition::new(position.dx, position.dy));
    }
    attributes
}

/// Draws the app's frame and presents it on `active`'s surface.
fn present_frame(
    runner: &mut AppRunner,
    render_cx: &RenderContext,
    renderers: &mut [Option<Renderer>],
    active: &mut ActiveWindow,
) -> Result<Present, ShellError> {
    let frame = runner.draw_frame()?;
    let (width, height) = (frame.physical_width, frame.physical_height);
    if frame.unchanged || width == 0 || height == 0 {
        return Ok(Present::Skipped);
    }
    let surface = &mut active.surface;
    if surface.config.width != width || surface.config.height != height {
        render_cx.resize_surface(surface, width, height);
    }
    let (texture, suboptimal) = match surface.surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
        wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
        wgpu::CurrentSurfaceTexture::Timeout => return Ok(Present::Retry),
        wgpu::CurrentSurfaceTexture::Occluded => return Ok(Present::RetryWhenVisible),
        wgpu::CurrentSurfaceTexture::Outdated => {
            render_cx.configure_surface(surface);
            return Ok(Present::Retry);
        }
        wgpu::CurrentSurfaceTexture::Lost => return Ok(Present::Lost),
        wgpu::CurrentSurfaceTexture::Validation => {
            return Err(ShellError::Surface(
                "validation error while acquiring the next swapchain texture".to_owned(),
            ));
        }
    };
    let device = render_cx
        .devices
        .get(surface.dev_id)
        .ok_or(ShellError::NoAdapter)?;
    let renderer = renderers
        .get_mut(surface.dev_id)
        .and_then(Option::as_mut)
        .ok_or(ShellError::NoAdapter)?;
    renderer.render_to_texture(
        &device.device,
        &device.queue,
        frame.scene,
        &surface.target_view,
        &RenderParams {
            base_color: frame.base_color,
            width,
            height,
            antialiasing_method: AaConfig::Area,
        },
    )?;
    let mut encoder = device
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("molt_shell surface blit"),
        });
    {
        let surface_view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        surface
            .blitter
            .copy(&device.device, &mut encoder, &surface.target_view, &surface_view);
    }
    device.queue.submit([encoder.finish()]);
    active.window.pre_present_notify();
    device.queue.present(texture);
    if suboptimal {
        render_cx.configure_surface(surface);
    }
    Ok(Present::Presented)
}

/// Makes sure `renderers` has a renderer for device `dev_id`.
fn ensure_renderer(
    render_cx: &RenderContext,
    renderers: &mut Vec<Option<Renderer>>,
    dev_id: usize,
) -> Result<(), ShellError> {
    if renderers.len() <= dev_id {
        renderers.resize_with(dev_id + 1, || None);
    }
    if let Some(slot @ None) = renderers.get_mut(dev_id) {
        let device = render_cx.devices.get(dev_id).ok_or(ShellError::NoAdapter)?;
        *slot = Some(new_renderer(&device.device)?);
    }
    Ok(())
}

/// The app event for a touch. Touch id `n` is pointer `n + 1`.
fn touch_event(touch: &winit::event::Touch, scale_factor: f64) -> AppEvent {
    let pointer = touch.id.saturating_add(1);
    let position = logical_position(touch.location, scale_factor);
    let kind = PointerKind::Touch;
    match touch.phase {
        TouchPhase::Started => AppEvent::PointerDown {
            pointer,
            position,
            kind,
        },
        TouchPhase::Moved => AppEvent::PointerMove {
            pointer,
            position,
            kind,
        },
        TouchPhase::Ended => AppEvent::PointerUp {
            pointer,
            position,
            kind,
        },
        TouchPhase::Cancelled => AppEvent::PointerCancel {
            pointer,
            position,
            kind,
        },
    }
}

/// The input method purpose for a text input state: passwords (obscured
/// fields and visible password fields) ask the input method not to learn
/// or suggest. winit has no purposes for numbers, URLs and the like.
fn ime_purpose(state: &TextInputState) -> ImePurpose {
    if state.obscure_text || state.input_type == TextInputType::VisiblePassword {
        ImePurpose::Password
    } else {
        ImePurpose::Normal
    }
}

/// The platform brightness for a winit theme.
fn brightness_of(theme: Theme) -> Brightness {
    match theme {
        Theme::Light => Brightness::Light,
        Theme::Dark => Brightness::Dark,
    }
}

/// The modifiers held in a winit modifier state.
fn modifiers_of(state: winit::keyboard::ModifiersState) -> Modifiers {
    let mut held = Modifiers::NONE;
    for (on, bit) in [
        (state.shift_key(), Modifiers::SHIFT),
        (state.control_key(), Modifiers::CONTROL),
        (state.alt_key(), Modifiers::ALT),
        (state.super_key(), Modifiers::META),
    ] {
        if on {
            held |= bit;
        }
    }
    held
}

/// A widgets key event for a winit key event.
fn key_event(event: &winit::event::KeyEvent, modifiers: Modifiers) -> KeyEvent {
    let kind = match (event.state, event.repeat) {
        (ElementState::Pressed, false) => KeyEventKind::Down,
        (ElementState::Pressed, true) => KeyEventKind::Repeat,
        (ElementState::Released, _) => KeyEventKind::Up,
    };
    let logical = logical_key(&event.logical_key, event.location);
    let mut key = KeyEvent::new(kind, logical).with_modifiers(modifiers);
    if let WinitPhysicalKey::Code(code) = event.physical_key
        && let Some(physical) = physical_key(code)
    {
        key = key.with_physical(physical);
    }
    if kind != KeyEventKind::Up {
        key = key.with_text(event.text.as_ref().map(|text| text.as_str().to_owned()));
    }
    key
}

/// The winit cursor for a widget cursor. `None` hides the cursor.
fn cursor_icon(cursor: MouseCursor) -> Option<CursorIcon> {
    Some(match cursor {
        MouseCursor::None => return None,
        MouseCursor::Defer | MouseCursor::Basic => CursorIcon::Default,
        MouseCursor::Click => CursorIcon::Pointer,
        MouseCursor::Text => CursorIcon::Text,
        MouseCursor::Forbidden => CursorIcon::NotAllowed,
        MouseCursor::Wait => CursorIcon::Wait,
        MouseCursor::Progress => CursorIcon::Progress,
        MouseCursor::Precise => CursorIcon::Crosshair,
        MouseCursor::Move => CursorIcon::Move,
        MouseCursor::Grab => CursorIcon::Grab,
        MouseCursor::Grabbing => CursorIcon::Grabbing,
        MouseCursor::ResizeLeftRight => CursorIcon::EwResize,
        MouseCursor::ResizeUpDown => CursorIcon::NsResize,
        MouseCursor::ResizeColumn => CursorIcon::ColResize,
        MouseCursor::ResizeRow => CursorIcon::RowResize,
    })
}

/// The logical key of a winit key. Sides of modifier keys and the numpad
/// enter come from `location`.
fn logical_key(key: &Key, location: KeyLocation) -> LogicalKey {
    let right = location == KeyLocation::Right;
    let named = match key {
        Key::Character(text) => return LogicalKey::character(text.as_str()),
        Key::Named(named) => *named,
        Key::Unidentified(_) | Key::Dead(_) => return LogicalKey::Unidentified,
    };
    match named {
        NamedKey::ArrowLeft => LogicalKey::ArrowLeft,
        NamedKey::ArrowRight => LogicalKey::ArrowRight,
        NamedKey::ArrowUp => LogicalKey::ArrowUp,
        NamedKey::ArrowDown => LogicalKey::ArrowDown,
        NamedKey::Enter if location == KeyLocation::Numpad => LogicalKey::NumpadEnter,
        NamedKey::Enter => LogicalKey::Enter,
        NamedKey::Tab => LogicalKey::Tab,
        NamedKey::Escape => LogicalKey::Escape,
        NamedKey::Backspace => LogicalKey::Backspace,
        NamedKey::Delete => LogicalKey::Delete,
        NamedKey::Insert => LogicalKey::Insert,
        NamedKey::Home => LogicalKey::Home,
        NamedKey::End => LogicalKey::End,
        NamedKey::PageUp => LogicalKey::PageUp,
        NamedKey::PageDown => LogicalKey::PageDown,
        NamedKey::Space => LogicalKey::Space,
        NamedKey::CapsLock => LogicalKey::CapsLock,
        NamedKey::Shift if right => LogicalKey::ShiftRight,
        NamedKey::Shift => LogicalKey::ShiftLeft,
        NamedKey::Control if right => LogicalKey::ControlRight,
        NamedKey::Control => LogicalKey::ControlLeft,
        NamedKey::Alt | NamedKey::AltGraph if right => LogicalKey::AltRight,
        NamedKey::Alt | NamedKey::AltGraph => LogicalKey::AltLeft,
        NamedKey::Super | NamedKey::Meta if right => LogicalKey::MetaRight,
        NamedKey::Super | NamedKey::Meta => LogicalKey::MetaLeft,
        NamedKey::F1 => LogicalKey::F(1),
        NamedKey::F2 => LogicalKey::F(2),
        NamedKey::F3 => LogicalKey::F(3),
        NamedKey::F4 => LogicalKey::F(4),
        NamedKey::F5 => LogicalKey::F(5),
        NamedKey::F6 => LogicalKey::F(6),
        NamedKey::F7 => LogicalKey::F(7),
        NamedKey::F8 => LogicalKey::F(8),
        NamedKey::F9 => LogicalKey::F(9),
        NamedKey::F10 => LogicalKey::F(10),
        NamedKey::F11 => LogicalKey::F(11),
        NamedKey::F12 => LogicalKey::F(12),
        _ => LogicalKey::Unidentified,
    }
}

/// The USB HID physical key of a winit key code, for the keys
/// [`PhysicalKey`] names.
fn physical_key(code: KeyCode) -> Option<PhysicalKey> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    const FUNCTIONS: [KeyCode; 12] = [
        KeyCode::F1,
        KeyCode::F2,
        KeyCode::F3,
        KeyCode::F4,
        KeyCode::F5,
        KeyCode::F6,
        KeyCode::F7,
        KeyCode::F8,
        KeyCode::F9,
        KeyCode::F10,
        KeyCode::F11,
        KeyCode::F12,
    ];
    let index = |list: &[KeyCode]| {
        list.iter()
            .position(|&c| c == code)
            .and_then(|i| u8::try_from(i).ok())
    };
    if let Some(i) = index(&LETTERS) {
        return Some(PhysicalKey::letter(i));
    }
    if let Some(i) = index(&DIGITS) {
        return Some(PhysicalKey::digit(i));
    }
    if let Some(i) = index(&FUNCTIONS) {
        return Some(PhysicalKey::function(i + 1));
    }
    Some(match code {
        KeyCode::ArrowLeft => PhysicalKey::ARROW_LEFT,
        KeyCode::ArrowRight => PhysicalKey::ARROW_RIGHT,
        KeyCode::ArrowUp => PhysicalKey::ARROW_UP,
        KeyCode::ArrowDown => PhysicalKey::ARROW_DOWN,
        KeyCode::Enter => PhysicalKey::ENTER,
        KeyCode::NumpadEnter => PhysicalKey::NUMPAD_ENTER,
        KeyCode::Tab => PhysicalKey::TAB,
        KeyCode::Escape => PhysicalKey::ESCAPE,
        KeyCode::Backspace => PhysicalKey::BACKSPACE,
        KeyCode::Delete => PhysicalKey::DELETE,
        KeyCode::Insert => PhysicalKey::INSERT,
        KeyCode::Home => PhysicalKey::HOME,
        KeyCode::End => PhysicalKey::END,
        KeyCode::PageUp => PhysicalKey::PAGE_UP,
        KeyCode::PageDown => PhysicalKey::PAGE_DOWN,
        KeyCode::Space => PhysicalKey::SPACE,
        KeyCode::ShiftLeft => PhysicalKey::SHIFT_LEFT,
        KeyCode::ShiftRight => PhysicalKey::SHIFT_RIGHT,
        KeyCode::ControlLeft => PhysicalKey::CONTROL_LEFT,
        KeyCode::ControlRight => PhysicalKey::CONTROL_RIGHT,
        KeyCode::AltLeft => PhysicalKey::ALT_LEFT,
        KeyCode::AltRight => PhysicalKey::ALT_RIGHT,
        KeyCode::SuperLeft => PhysicalKey::META_LEFT,
        KeyCode::SuperRight => PhysicalKey::META_RIGHT,
        KeyCode::CapsLock => PhysicalKey::CAPS_LOCK,
        _ => return None,
    })
}

/// A physical size in logical pixels.
fn logical_size(size: PhysicalSize<u32>, scale_factor: f64) -> Size {
    let logical: LogicalSize<f64> = size.to_logical(scale_factor);
    Size::new(logical.width, logical.height)
}

/// A physical position in logical pixels.
fn logical_position(position: PhysicalPosition<f64>, scale_factor: f64) -> Offset {
    Offset::new(position.x / scale_factor, position.y / scale_factor)
}

impl ApplicationHandler<UserEvent> for WindowShell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_none()
            && let Err(error) = self.activate(event_loop)
        {
            self.fail(event_loop, error);
        }
        self.send(AppEvent::Lifecycle(AppLifecycleState::Resumed));
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Mobile platforms take the surface away while suspended.
        if let Some(active) = self.active.take() {
            self.suspended_window = Some(active.window);
        }
        self.send(AppEvent::Lifecycle(AppLifecycleState::Paused));
    }

    #[cfg_attr(
        not(feature = "accesskit"),
        expect(unused_variables, reason = "no user events")
    )]
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            #[cfg(feature = "accesskit")]
            UserEvent::AccessKit(event) => self.accesskit_event(event_loop, event.window_event),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        let Some(active) = &self.active else {
            return;
        };
        if active.window.id() != window_id {
            return;
        }
        let scale_factor = active.window.scale_factor();
        #[cfg(feature = "accesskit")]
        if let Some(a11y) = &mut self.accessibility {
            a11y.adapter.process_event(&active.window, &event);
        }
        match event {
            WindowEvent::CloseRequested => {
                self.send(AppEvent::CloseRequested);
                event_loop.exit();
            }
            WindowEvent::Destroyed => {
                // Destroyed from outside, without a close request.
                self.active = None;
                event_loop.exit();
            }
            WindowEvent::Resized(size) => self.send(AppEvent::Resized {
                logical_size: logical_size(size, scale_factor),
                scale_factor,
            }),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                // winit follows up with `Resized` if the physical size
                // changes. The logical size changes either way.
                let size = active.window.inner_size();
                self.send(AppEvent::Resized {
                    logical_size: logical_size(size, scale_factor),
                    scale_factor,
                });
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.buttons = PointerButtons::NONE;
                    self.trackpad = None;
                }
                self.send(AppEvent::FocusChanged(focused));
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                self.send(AppEvent::Lifecycle(if occluded {
                    AppLifecycleState::Hidden
                } else {
                    AppLifecycleState::Resumed
                }));
                if !occluded {
                    self.send(AppEvent::RedrawRequested);
                }
            }
            WindowEvent::RedrawRequested => {
                if !std::mem::take(&mut self.redraw_scheduled) {
                    // The platform asked (expose, resize): present even if
                    // the app did not change.
                    self.send(AppEvent::RedrawRequested);
                }
                self.tick_clock();
                if let Err(error) = self.render(event_loop) {
                    self.fail(event_loop, error);
                }
                self.update_cursor();
                self.apply_app_requests();
                self.sync_accessibility();
            }
            other => self.input_event(other, scale_factor),
        }
        if self.runner.close_requested() {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Fire gesture timers that are due (a long press while the mouse
        // is still), then sleep until the next one.
        self.tick_clock();
        self.update_cursor();
        self.apply_app_requests();
        if self.runner.close_requested() {
            event_loop.exit();
            return;
        }
        let mut wake = self
            .runner
            .next_wakeup()
            .and_then(|at| self.start.checked_add(at));
        // Running tickers keep `needs_frame` true, so an animation draws
        // frame after frame. A presented frame is paced by the vsync of
        // the surface. A frame that changed nothing (a blinking caret
        // between blinks) presents nothing, so nothing would pace the next
        // one: it waits for the next frame interval instead of spinning.
        if let Some(active) = &self.active
            && !self.redraw_scheduled
            && !self.occluded
        {
            let paced_at = match self.last_frame {
                Some((started, false)) if !self.runner.has_pending_changes() => {
                    Some(started + self.frame_interval).filter(|&at| at > Instant::now())
                }
                _ => None,
            };
            if let Some(at) = paced_at.filter(|_| self.runner.needs_frame()) {
                wake = Some(wake.map_or(at, |w| w.min(at)));
            } else if self.runner.needs_frame() {
                active.window.request_redraw();
                self.redraw_scheduled = true;
            }
        }
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

#[cfg(feature = "accesskit")]
impl WindowShell {
    /// Handles an event of the AccessKit adapter.
    fn accesskit_event(&mut self, event_loop: &ActiveEventLoop, event: accesskit_winit::WindowEvent) {
        use accesskit_winit::WindowEvent as A11yEvent;
        match event {
            A11yEvent::InitialTreeRequested => {
                // Start from a fresh semantics tree, so the next update
                // holds every node even if accessibility was already on.
                self.runner.set_semantics_enabled(false);
                self.runner.set_semantics_enabled(true);
                if let Some(a11y) = &mut self.accessibility {
                    a11y.tree.clear();
                    a11y.active = true;
                    a11y.needs_full_tree = true;
                }
                // Sends what the last frame laid out right away; a tree
                // that needs layout follows after the next frame.
                self.sync_accessibility();
                self.runner.handle_event(AppEvent::RedrawRequested);
                if let Some(active) = &self.active {
                    active.window.request_redraw();
                    self.redraw_scheduled = true;
                }
            }
            A11yEvent::ActionRequested(request) => {
                if let Some((node, action, args)) = crate::accessibility::semantics_action(&request) {
                    self.tick_clock();
                    // Runs the widget's callback. Nobody drains the queue
                    // of unhandled actions in a window: drop them.
                    self.runner.perform_semantics_action(node, action, args);
                    drop(self.runner.take_semantics_actions());
                    self.update_cursor();
                    self.apply_app_requests();
                }
            }
            A11yEvent::AccessibilityDeactivated => {
                self.runner.set_semantics_enabled(false);
                if let Some(a11y) = &mut self.accessibility {
                    a11y.tree.clear();
                    a11y.active = false;
                }
            }
        }
        if self.runner.close_requested() {
            event_loop.exit();
        }
    }
}
