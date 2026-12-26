//! The system clipboard backend.
//!
//! The clipboard types ([`Clipboard`](molt_widgets::Clipboard),
//! [`ClipboardService`], [`MemoryClipboard`](molt_widgets::MemoryClipboard),
//! [`ClipboardError`]) live in `molt_widgets`, where text fields use them;
//! this crate re-exports them. The [`AppRunner`](crate::AppRunner) installs
//! an in-memory [`ClipboardService`], and the window replaces its backend
//! with a [`SystemClipboard`] at startup when the `clipboard` feature is on
//! and the platform clipboard can be opened.
//!
//! Flutter's `Clipboard.getData` / `setData` are async platform calls. Here
//! they are plain calls: the system clipboard answers quickly on desktop.

#[cfg(feature = "clipboard")]
use std::fmt;

use molt_widgets::{BuildOwner, ClipboardService};
#[cfg(feature = "clipboard")]
use molt_widgets::{Clipboard, ClipboardError};

/// The operating system clipboard, through `arboard` (X11 on Linux,
/// including under `XWayland`; the Win32 and `AppKit` clipboards elsewhere).
///
/// On X11 the clipboard is owned by the process: text set here stays
/// available to other apps while this value (and so the app) lives.
#[cfg(feature = "clipboard")]
pub struct SystemClipboard {
    inner: arboard::Clipboard,
}

#[cfg(feature = "clipboard")]
impl SystemClipboard {
    /// Opens the system clipboard.
    ///
    /// # Errors
    ///
    /// [`ClipboardError::Unavailable`] when there is no clipboard, for
    /// example without a display server.
    pub fn new() -> Result<Self, ClipboardError> {
        arboard::Clipboard::new()
            .map(|inner| Self { inner })
            .map_err(|e| ClipboardError::Unavailable(e.to_string()))
    }
}

#[cfg(feature = "clipboard")]
impl fmt::Debug for SystemClipboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemClipboard").finish_non_exhaustive()
    }
}

#[cfg(feature = "clipboard")]
impl Clipboard for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
        match self.inner.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(arboard::Error::ClipboardOccupied) => Err(ClipboardError::Unavailable(
                "occupied by another process".to_owned(),
            )),
            Err(arboard::Error::ConversionFailure) => Err(ClipboardError::NotText),
            Err(e) => Err(ClipboardError::Other(e.to_string())),
        }
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.inner
            .set_text(text)
            .map_err(|e| ClipboardError::Other(e.to_string()))
    }
}

/// Puts the system clipboard behind the clipboard service of `owner`
/// (installing the service if missing). Returns whether the system
/// clipboard could be opened; when not, or without the `clipboard`
/// feature, the service keeps its current backend.
#[cfg(feature = "winit")]
pub(crate) fn install_system_clipboard(owner: &mut BuildOwner) -> bool {
    #[cfg(feature = "clipboard")]
    if let Ok(system) = SystemClipboard::new() {
        owner.clipboard().set_backend(system);
        return true;
    }
    let _ = owner.clipboard();
    false
}

/// The clipboard service on `owner`, if one is installed (the
/// [`AppRunner`](crate::AppRunner) always installs one). Kept for
/// compatibility; [`BuildOwner::clipboard`] installs one when missing.
pub fn clipboard(owner: &mut BuildOwner) -> Option<&mut ClipboardService> {
    owner.service_mut::<ClipboardService>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reachable_through_the_owner() {
        let mut owner = BuildOwner::new();
        assert!(clipboard(&mut owner).is_none());
        owner.insert_service(ClipboardService::in_memory());
        clipboard(&mut owner).unwrap().set_text("x").unwrap();
        assert_eq!(
            clipboard(&mut owner).unwrap().get_text(),
            Ok(Some("x".to_owned()))
        );
        // The widgets' accessor sees the same service.
        assert_eq!(owner.clipboard().get_text(), Ok(Some("x".to_owned())));
    }
}
