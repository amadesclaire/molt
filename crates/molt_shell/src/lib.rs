//! The application shell of molt: runs a widget tree in a window or
//! headless.
//!
//! The shell is split so that everything except the operating system
//! window is testable without a display:
//!
//! - [`AppRunner`] is the platform-free core. It owns the
//!   [`BuildOwner`](molt_widgets::BuildOwner), turns [`AppEvent`]s into
//!   widget callbacks, and draws frames into a reusable [`vello::Scene`].
//! - [`HeadlessApp`] adds an [`OffscreenRenderer`] and renders frames to
//!   RGBA8 pixels, for screenshots and visual tests.
//! - [`run_app`] (feature `winit`, on by default) opens a window and
//!   presents frames on a wgpu surface.
//!
//! Input goes to the widgets the way Flutter's binding sends it: pointer
//! reports become `molt_gestures` pointer events (fresh pointer ids per
//! contact, hover and added/removed for the mouse) dispatched through
//! [`BuildOwner::handle_pointer_event`](molt_widgets::BuildOwner::handle_pointer_event),
//! and key events go to
//! [`BuildOwner::handle_key_event`](molt_widgets::BuildOwner::handle_key_event).
//! The runner keeps a clock for gesture timers and tickers, and draws a
//! frame only when something changed or an animation runs.
//!
//! Platform services are values on the owner (render tree services), so
//! event callbacks reach them through `cx.owner_mut().service_mut::<T>()`
//! or the helpers [`clipboard`], [`text_input`] and [`window_handle`]:
//!
//! - [`ClipboardService`]: plain text clipboard, in memory headless and the
//!   system clipboard in a window (feature `clipboard`, [`SystemClipboard`]).
//! - [`TextInput`]: input method plumbing for text widgets such as
//!   `EditableText`. The window turns the input method on and places its
//!   candidate window from [`TextInputState`]; [`AppEvent::Ime`] events go
//!   to the attached field.
//!
//! The clipboard and text input types are defined in `molt_widgets` and
//! re-exported here.
//!
//! [`run_app`] wraps the root in a `MediaQuery` built from the window (size,
//! scale factor, theme) and a `DefaultTargetPlatform` of the host;
//! [`AppRunner::new_in_view`] and [`HeadlessApp::new_in_view`] do the same
//! without a window ([`ViewConfig`]).
//! - [`WindowHandle`]: title, fullscreen and close requests, scale factor,
//!   size and [`AppLifecycleState`].
//!
//! [`AppRunner::frame_stats`] times each frame phase ([`FrameStats`]).
//! Semantics are off until [`AppRunner::set_semantics_enabled`]; with
//! feature `accesskit` the window turns them on when a screen reader
//! connects and mirrors them to AccessKit (see [`accessibility`]). With
//! feature `system-fonts` the window loads the platform's UI font
//! ([`SystemFonts`]). One window per app; multiple windows are not
//! supported yet.
//!
//! ```no_run
//! use molt_core::{Color, Size};
//! use molt_shell::{WindowConfig, run_or_screenshot};
//! use molt_widgets::ColoredBox;
//!
//! fn main() -> Result<(), molt_shell::ShellError> {
//!     run_or_screenshot(
//!         ColoredBox::new(Color::BLUE),
//!         WindowConfig::new("hello", Size::new(320.0, 240.0)),
//!     )
//! }
//! ```

#[cfg(feature = "accesskit")]
pub mod accessibility;
mod app;
mod clipboard;
mod error;
mod headless;
mod launch;
mod pointer;
mod stats;
#[cfg(feature = "system-fonts")]
mod system_fonts;
mod text_input;
#[cfg(feature = "winit")]
mod window;
mod window_handle;

pub use app::{AppConfig, AppEvent, AppRunner, Frame, PointerKind, ViewConfig};
#[cfg(feature = "clipboard")]
pub use clipboard::SystemClipboard;
pub use clipboard::clipboard;
pub use error::ShellError;
pub use headless::{HeadlessApp, OffscreenRenderer};
#[cfg(feature = "screenshot")]
pub use launch::write_png;
pub use launch::{LaunchOptions, SCREENSHOT_ENV, WindowConfig, run_or_screenshot};
pub use molt_widgets::{
    Brightness, Clipboard, ClipboardError, ClipboardService, KeyEvent, MemoryClipboard, MouseCursor,
    PointerButtons, TextInput, TextInputAction, TextInputClient, TextInputConfiguration, TextInputConnection,
    TextInputEvent, TextInputState, TextInputType,
};
pub use pointer::{MOUSE_POINTER, TAP_SLOP};
pub use stats::FrameStats;
#[cfg(feature = "system-fonts")]
pub use system_fonts::{LoadedSystemFonts, SystemFonts, load_system_fonts};
pub use text_input::text_input;
#[cfg(feature = "winit")]
pub use window::run_app;
pub use window_handle::{AppLifecycleState, WindowHandle, WindowRequest, window_handle};
