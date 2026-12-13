//! The desktop window binding: winit events in, vello frames presented.
//!
//! A thin layer over [`AppRunner`]. It translates winit's events into
//! [`AppEvent`]s (physical to logical pixels), asks for a redraw only when
//! the app [`needs_frame`](AppRunner::needs_frame), and presents frames the
//! way `vello::util` intends: vello renders with a compute shader into the
//! surface's intermediate `Rgba8Unorm` target (`RenderSurface::target_view`),
//! then the surface's `TextureBlitter` copies that into the swapchain
//! texture, which is presented.

use std::sync::Arc;

use molt_core::{Offset, Size};
use molt_widgets::IntoWidget;
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu;
use vello::{AaConfig, RenderParams, Renderer};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::headless::new_renderer;
use crate::{AppEvent, AppRunner, KeyEvent, PointerKind, ShellError, WindowConfig};

/// The pointer id of the mouse. Touch id `n` is reported as pointer
/// `n + 1`, so fingers never collide with the mouse.
pub const MOUSE_POINTER: u64 = 0;

/// Logical pixels per line for wheels that scroll in lines. Flutter's
/// desktop embedders use a similar step.
const SCROLL_LINE_HEIGHT: f64 = 20.0;

/// The swapchain present mode.
const PRESENT_MODE: wgpu::PresentMode = wgpu::PresentMode::AutoVsync;

/// Opens a window showing `root` and runs the event loop until the window
/// is closed. Must be called on the main thread.
///
/// # Errors
///
/// A build error from mounting `root`, an event loop or window creation
/// error, a GPU or surface error, or the first frame error. Errors while
/// running close the window and are returned here.
pub fn run_app<M>(root: impl IntoWidget<M>, config: WindowConfig) -> Result<(), ShellError> {
    let runner = AppRunner::new(root, config.app_config(1.0))?;
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut shell = WindowShell {
        config,
        runner,
        render_cx: RenderContext::new(),
        renderers: Vec::new(),
        active: None,
        suspended_window: None,
        cursor: None,
        mouse_down: false,
        redraw_scheduled: false,
        occluded: false,
        presented: 0,
        error: None,
    };
    event_loop.run_app(&mut shell)?;
    shell.error.map_or(Ok(()), Err)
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
    mouse_down: bool,
    /// Whether we asked winit for a redraw that has not arrived yet. A
    /// redraw that arrives without one came from the platform.
    redraw_scheduled: bool,
    occluded: bool,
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
            let size = self.config.size;
            let attributes = Window::default_attributes()
                .with_title(self.config.title.clone())
                .with_inner_size(LogicalSize::new(size.width, size.height))
                .with_resizable(self.config.resizable);
            Arc::new(event_loop.create_window(attributes)?)
        };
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
        let outcome = present_frame(runner, render_cx, renderers, active)?;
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
                if !self.mouse_down {
                    self.cursor = None;
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let Some(position) = self.cursor else {
                    return;
                };
                let kind = PointerKind::Mouse;
                let pointer = MOUSE_POINTER;
                match state {
                    ElementState::Pressed => {
                        self.mouse_down = true;
                        self.send(AppEvent::PointerDown {
                            pointer,
                            position,
                            kind,
                        });
                    }
                    ElementState::Released => {
                        self.mouse_down = false;
                        self.send(AppEvent::PointerUp {
                            pointer,
                            position,
                            kind,
                        });
                    }
                }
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
            WindowEvent::Touch(touch) => {
                let pointer = touch.id.saturating_add(1);
                let position = logical_position(touch.location, scale_factor);
                let kind = PointerKind::Touch;
                self.send(match touch.phase {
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
                });
            }
            WindowEvent::KeyboardInput { event, .. } => self.send(AppEvent::Key(KeyEvent {
                pressed: event.state == ElementState::Pressed,
                repeat: event.repeat,
                text: event.text.map(|text| text.as_str().to_owned()),
            })),
            _ => {}
        }
    }

    /// Forwards a translated event to the app.
    fn send(&mut self, event: AppEvent) {
        self.runner.handle_event(event);
    }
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

/// A physical size in logical pixels.
fn logical_size(size: PhysicalSize<u32>, scale_factor: f64) -> Size {
    let logical: LogicalSize<f64> = size.to_logical(scale_factor);
    Size::new(logical.width, logical.height)
}

/// A physical position in logical pixels.
fn logical_position(position: PhysicalPosition<f64>, scale_factor: f64) -> Offset {
    Offset::new(position.x / scale_factor, position.y / scale_factor)
}

impl ApplicationHandler for WindowShell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.active.is_none()
            && let Err(error) = self.activate(event_loop)
        {
            self.fail(event_loop, error);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Mobile platforms take the surface away while suspended.
        if let Some(active) = self.active.take() {
            self.suspended_window = Some(active.window);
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
                    self.mouse_down = false;
                }
                self.send(AppEvent::FocusChanged(focused));
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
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
                if let Err(error) = self.render(event_loop) {
                    self.fail(event_loop, error);
                }
            }
            other => self.input_event(other, scale_factor),
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(active) = &self.active
            && self.runner.needs_frame()
            && !self.redraw_scheduled
            && !self.occluded
        {
            active.window.request_redraw();
            self.redraw_scheduled = true;
        }
    }
}
