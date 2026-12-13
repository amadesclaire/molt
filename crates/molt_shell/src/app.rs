//! The platform-free app core: input events in, vello scenes out.
//!
//! [`AppRunner`] owns the widget pipeline ([`BuildOwner`]), the scene
//! encoder and a reusable [`vello::Scene`]. A platform binding (the winit
//! window, the headless renderer, a test) feeds it [`AppEvent`]s, asks
//! [`needs_frame`](AppRunner::needs_frame), and calls
//! [`draw_frame`](AppRunner::draw_frame) to get a scene to present. Nothing
//! here knows about windows, surfaces or a GPU.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use molt_core::{Affine, BoxConstraints, Color, Offset, Size};
use molt_paint::DisplayList;
use molt_widgets::{BuildOwner, IntoWidget};
use vello::Scene;
use vello::peniko;

use crate::ShellError;
use crate::pointer::TapTracker;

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
    /// A mouse. The window binding reports the left button as pointer 0.
    #[default]
    Mouse,
    /// A finger on a touch screen.
    Touch,
}

/// A keyboard event. A placeholder until focus and keyboard input land:
/// the core accepts it and does nothing with it yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyEvent {
    /// Whether the key went down (true) or up (false).
    pub pressed: bool,
    /// Whether this is an automatic repeat of a held key.
    pub repeat: bool,
    /// The text the key produces, if any.
    pub text: Option<String>,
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
    /// A pointer touched the surface or a mouse button went down.
    PointerDown {
        /// Identifies the pointer across down, move and up.
        pointer: u64,
        /// Where, in logical pixels from the top left of the surface.
        position: Offset,
        /// The device.
        kind: PointerKind,
    },
    /// A pointer moved, whether down or hovering.
    PointerMove {
        /// Identifies the pointer.
        pointer: u64,
        /// The new position.
        position: Offset,
        /// The device.
        kind: PointerKind,
    },
    /// A pointer left the surface or a mouse button went up.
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
    /// A scroll wheel or touchpad scrolled. Not delivered to widgets yet.
    Scroll {
        /// The pointer position.
        position: Offset,
        /// The scroll amount in logical pixels, with Flutter's sign
        /// convention: positive `dy` scrolls down (content moves up).
        delta: Offset,
    },
    /// A key went down or up. Not delivered to widgets yet.
    Key(KeyEvent),
    /// The surface gained (true) or lost (false) keyboard focus.
    FocusChanged(bool),
    /// The user asked to close the window.
    CloseRequested,
    /// The platform needs the surface drawn again, for example after it
    /// was exposed or reconfigured. The next frame is reported as changed
    /// even if nothing in the app changed.
    RedrawRequested,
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
    taps: TapTracker,
    pending: Pending,
    last: Option<DrawnFrame>,
    frame_count: u64,
    close_requested: bool,
    focused: bool,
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
    pub fn new<M>(root: impl IntoWidget<M>, config: AppConfig) -> Result<Self, ShellError> {
        let mut owner = BuildOwner::new();
        owner.set_root(root)?;
        Ok(Self {
            owner,
            encoder: molt_vello::SceneEncoder::new(),
            scene: Scene::new(),
            logical_size: sanitize_size(config.logical_size),
            scale_factor: sanitize_scale(config.scale_factor),
            background: config.background,
            taps: TapTracker::default(),
            pending: Pending::Frame,
            last: None,
            frame_count: 0,
            close_requested: false,
            focused: true,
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
    pub fn set_root<M>(&mut self, root: impl IntoWidget<M>) -> Result<(), ShellError> {
        self.request_frame();
        self.owner.set_root(root)?;
        Ok(())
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
    /// has been drawn yet, or an event, resize, root change or owner access
    /// may have changed what is on screen.
    pub fn needs_frame(&self) -> bool {
        self.pending != Pending::Idle
    }

    /// Asks for a frame, unless a forced one is already pending.
    fn request_frame(&mut self) {
        if self.pending == Pending::Idle {
            self.pending = Pending::Frame;
        }
    }

    /// Handles one event. Returns true if the event did something: a tap
    /// reached at least one callback, the surface changed, or a redraw or
    /// close was requested.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "events are owned; key and scroll events will be consumed once focus and gestures land"
    )]
    pub fn handle_event(&mut self, event: AppEvent) -> bool {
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
                self.request_frame();
                true
            }
            AppEvent::PointerDown {
                pointer, position, ..
            } => {
                self.taps.down(pointer, position);
                false
            }
            AppEvent::PointerMove {
                pointer, position, ..
            } => {
                self.taps.moved(pointer, position);
                false
            }
            AppEvent::PointerUp {
                pointer, position, ..
            } => match self.taps.up(pointer, position) {
                Some(tap) => self.dispatch_tap(tap),
                None => false,
            },
            AppEvent::PointerCancel { pointer, .. } => {
                self.taps.cancel(pointer);
                false
            }
            AppEvent::Scroll { .. } | AppEvent::Key(_) => false,
            AppEvent::FocusChanged(focused) => {
                self.focused = focused;
                if !focused {
                    self.taps.clear();
                }
                false
            }
            AppEvent::CloseRequested => {
                self.close_requested = true;
                true
            }
            AppEvent::RedrawRequested => {
                self.pending = Pending::ForcedFrame;
                true
            }
        }
    }

    /// Delivers a tap at `position` (logical) to every hit tap callback.
    fn dispatch_tap(&mut self, position: Offset) -> bool {
        let ran = self.owner.dispatch_tap(position);
        // `BuildOwner` cannot tell whether a callback dirtied anything, so
        // any callback that ran may have changed the UI.
        if ran > 0 {
            self.request_frame();
        }
        ran > 0
    }

    /// Runs a frame and returns the scene to present.
    ///
    /// Builds dirty widgets, lays the root out with tight constraints of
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
        let output = self.owner.pump(BoxConstraints::tight(self.logical_size))?;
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
        let unchanged = same && !forced;
        if !unchanged {
            self.frame_count += 1;
        }
        let (physical_width, physical_height) = self.physical_size();
        Ok(Frame {
            scene: &self.scene,
            physical_width,
            physical_height,
            base_color: molt_vello::to_peniko_color(self.background),
            unchanged,
        })
    }

    /// The display list of the last drawn frame.
    pub fn display_list(&self) -> Option<&Arc<DisplayList>> {
        self.last.as_ref().map(|last| &last.display_list)
    }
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
