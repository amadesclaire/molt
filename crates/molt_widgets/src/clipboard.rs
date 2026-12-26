//! The clipboard service: Flutter's `Clipboard` from `services/clipboard.dart`.
//!
//! The widget layer reads and writes text through a [`ClipboardService`]
//! stored as a service of the owner's render tree
//! ([`BuildOwner::insert_service`]). When none is installed, the first use
//! installs an in-memory one, so editing works headless and in tests. A
//! shell installs a [`ClipboardService`] around the system clipboard by
//! implementing [`Clipboard`] for it.

use std::fmt;

use crate::BuildOwner;
use crate::context::{OwnerContext, owner_of_mut};

/// Why a clipboard operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardError {
    /// The clipboard could not be reached (no display server, occupied).
    Unavailable(String),
    /// The clipboard holds something that is not text.
    NotText,
    /// Any other failure of the backend.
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

/// A clipboard backend that holds plain text.
pub trait Clipboard {
    /// The text on the clipboard, `None` when it is empty.
    ///
    /// # Errors
    ///
    /// When the backend cannot be read, or holds something that is not text.
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError>;

    /// Replaces the clipboard's content with `text`.
    ///
    /// # Errors
    ///
    /// When the backend cannot be written.
    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// A clipboard that lives in memory: the default backend and the one tests
/// use.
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

/// The clipboard service: a boxed [`Clipboard`] backend, stored as a
/// render-tree service.
pub struct ClipboardService {
    backend: Box<dyn Clipboard>,
}

impl ClipboardService {
    /// A service around `backend`.
    pub fn new(backend: impl Clipboard + 'static) -> Self {
        Self {
            backend: Box::new(backend),
        }
    }

    /// A service around a [`MemoryClipboard`].
    pub fn in_memory() -> Self {
        Self::new(MemoryClipboard::new())
    }

    /// Replaces the backend.
    pub fn set_backend(&mut self, backend: impl Clipboard + 'static) {
        self.backend = Box::new(backend);
    }

    /// The text on the clipboard.
    ///
    /// # Errors
    ///
    /// See [`Clipboard::get_text`].
    pub fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.backend.get_text()
    }

    /// Puts `text` on the clipboard.
    ///
    /// # Errors
    ///
    /// See [`Clipboard::set_text`].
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

impl BuildOwner {
    /// The clipboard service, installing an in-memory one when there is
    /// none.
    pub fn clipboard(&mut self) -> &mut ClipboardService {
        if self.render.service::<ClipboardService>().is_none() {
            self.render.insert_service(ClipboardService::in_memory());
        }
        self.render
            .service_mut::<ClipboardService>()
            .unwrap_or_else(|| unreachable!("the clipboard service was just installed"))
    }
}

/// The clipboard service of any owner context, see [`BuildOwner::clipboard`].
pub(crate) fn clipboard_of(cx: &mut impl OwnerContext) -> &mut ClipboardService {
    owner_of_mut(cx).clipboard()
}
