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

mod app;
mod error;
mod headless;
mod launch;
mod pointer;
#[cfg(feature = "winit")]
mod window;

pub use app::{AppConfig, AppEvent, AppRunner, Frame, PointerKind};
pub use error::ShellError;
pub use headless::{HeadlessApp, OffscreenRenderer};
#[cfg(feature = "screenshot")]
pub use launch::write_png;
pub use launch::{LaunchOptions, SCREENSHOT_ENV, WindowConfig, run_or_screenshot};
pub use molt_widgets::{KeyEvent, MouseCursor, PointerButtons};
pub use pointer::{MOUSE_POINTER, TAP_SLOP};
#[cfg(feature = "winit")]
pub use window::run_app;
