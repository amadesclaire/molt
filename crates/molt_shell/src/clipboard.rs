//! The clipboard service.
//!
//! [`Clipboard`] is the backend trait. [`ClipboardService`] wraps one and
//! is what the [`AppRunner`](crate::AppRunner) installs as a service on the
//! owner, so event callbacks reach it with
//! `cx.owner_mut().service_mut::<ClipboardService>()` (or [`clipboard`]).
//! Headless apps and tests get a [`MemoryClipboard`]; windowed apps get a
//! [`SystemClipboard`] when the `clipboard` feature is on and the platform
//! clipboard can be opened.
//!
//! Flutter's `Clipboard.getData` / `setData` are async platform calls. Here
//! they are plain calls: the system clipboard answers quickly on desktop.

use std::fmt;

use molt_widgets::BuildOwner;

/// Why a clipboard operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardError {
    /// The platform clipboard could not be opened or is busy.
    Unavailable(String),
    /// The clipboard holds something that is not text.
    NotText,
    /// Another platform error.
    Other(String),
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(e) => write!(f, "clipboard unavailable: {e}"),
            Self::NotText => f.write_str("the clipboard does not hold text"),
            Self::Other(e) => write!(f, "clipboard error: {e}"),
        }
    }
}

impl std::error::Error for ClipboardError {}

/// A clipboard backend: plain text in and out.
pub trait Clipboard {
    /// The text on the clipboard, or `None` when it is empty or holds
    /// something else.
    ///
    /// # Errors
    ///
    /// [`ClipboardError`] if the platform clipboard cannot be read.
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError>;

    /// Puts `text` on the clipboard.
    ///
    /// # Errors
    ///
    /// [`ClipboardError`] if the platform clipboard cannot be written.
    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// A clipboard that lives in the process. For headless apps and tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryClipboard {
    text: Option<String>,
}

impl MemoryClipboard {
    /// An empty clipboard.
    pub fn new() -> Self {
        Self::default()
    }
}

impl Clipboard for MemoryClipboard {
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(self.text.clone())
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.text = Some(text.to_owned());
        Ok(())
    }
}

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

/// The clipboard as a service on the owner: one boxed [`Clipboard`].
pub struct ClipboardService {
    backend: Box<dyn Clipboard>,
}

impl ClipboardService {
    /// A service over `backend`.
    pub fn new(backend: impl Clipboard + 'static) -> Self {
        Self {
            backend: Box::new(backend),
        }
    }

    /// A service over a fresh [`MemoryClipboard`].
    pub fn in_memory() -> Self {
        Self::new(MemoryClipboard::new())
    }

    /// The system clipboard if it can be opened, otherwise an in-memory
    /// one. Always in-memory without the `clipboard` feature.
    pub fn system_or_memory() -> Self {
        #[cfg(feature = "clipboard")]
        if let Ok(system) = SystemClipboard::new() {
            return Self::new(system);
        }
        Self::in_memory()
    }

    /// Replaces the backend.
    pub fn set_backend(&mut self, backend: impl Clipboard + 'static) {
        self.backend = Box::new(backend);
    }

    /// The text on the clipboard. See [`Clipboard::get_text`].
    ///
    /// # Errors
    ///
    /// The backend's error.
    pub fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.backend.get_text()
    }

    /// Puts `text` on the clipboard. See [`Clipboard::set_text`].
    ///
    /// # Errors
    ///
    /// The backend's error.
    pub fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.backend.set_text(text)
    }
}

impl Default for ClipboardService {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl fmt::Debug for ClipboardService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipboardService").finish_non_exhaustive()
    }
}

/// The clipboard service on `owner`, if one is installed (the
/// [`AppRunner`](crate::AppRunner) always installs one).
pub fn clipboard(owner: &mut BuildOwner) -> Option<&mut ClipboardService> {
    owner.service_mut::<ClipboardService>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_clipboard_round_trip() {
        let mut service = ClipboardService::in_memory();
        assert_eq!(service.get_text(), Ok(None));
        service.set_text("héllo").unwrap();
        assert_eq!(service.get_text(), Ok(Some("héllo".to_owned())));
        service.set_backend(MemoryClipboard::new());
        assert_eq!(service.get_text(), Ok(None));
    }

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
    }
}
