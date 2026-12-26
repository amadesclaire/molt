//! The window as a service: what widgets may ask of the window, and the
//! app lifecycle.
//!
//! [`WindowHandle`] lives on the owner. Event callbacks reach it with
//! `cx.owner_mut().service_mut::<WindowHandle>()` (or [`window_handle`]),
//! read the scale factor, size and lifecycle state, and ask for a new
//! title, fullscreen or closing. Requests are queued; the window binding
//! applies them after the event or frame that made them. Headless, the
//! [`AppRunner`](crate::AppRunner) applies what it can (closing) and the
//! rest is only recorded.

use molt_core::Size;
use molt_widgets::BuildOwner;

/// Where the app is in its lifecycle, Flutter's `AppLifecycleState`
/// without `detached`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AppLifecycleState {
    /// Visible and has input focus.
    #[default]
    Resumed,
    /// Visible but without input focus.
    Inactive,
    /// Not visible (minimized or fully covered), but still running.
    Hidden,
    /// Suspended by the platform: no surface, nothing is drawn.
    Paused,
}

/// Something a widget asked of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowRequest {
    /// Change the title.
    SetTitle(String),
    /// Enter (true) or leave (false) borderless fullscreen.
    SetFullscreen(bool),
    /// Close the window, ending the app.
    Close,
}

/// The window, as widgets see it.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowHandle {
    title: String,
    logical_size: Size,
    scale_factor: f64,
    fullscreen: bool,
    focused: bool,
    lifecycle: AppLifecycleState,
    requests: Vec<WindowRequest>,
}

impl WindowHandle {
    /// A handle for a window titled `title`.
    pub fn new(title: impl Into<String>, logical_size: Size, scale_factor: f64) -> Self {
        Self {
            title: title.into(),
            logical_size,
            scale_factor,
            fullscreen: false,
            focused: true,
            lifecycle: AppLifecycleState::Resumed,
            requests: Vec::new(),
        }
    }

    /// The title, including a change not yet applied.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Asks for a new title.
    pub fn set_title(&mut self, title: impl Into<String>) {
        let title = title.into();
        if title != self.title {
            self.title.clone_from(&title);
            self.requests.push(WindowRequest::SetTitle(title));
        }
    }

    /// Whether the window is fullscreen, including a change not yet
    /// applied.
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    /// Asks for fullscreen on or off.
    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        if fullscreen != self.fullscreen {
            self.fullscreen = fullscreen;
            self.requests.push(WindowRequest::SetFullscreen(fullscreen));
        }
    }

    /// Toggles fullscreen.
    pub fn toggle_fullscreen(&mut self) {
        self.set_fullscreen(!self.fullscreen);
    }

    /// Asks for the window to close.
    pub fn request_close(&mut self) {
        if !self.requests.contains(&WindowRequest::Close) {
            self.requests.push(WindowRequest::Close);
        }
    }

    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    /// The window's inner size in logical pixels.
    pub fn logical_size(&self) -> Size {
        self.logical_size
    }

    /// Whether the window has keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// The lifecycle state.
    pub fn lifecycle(&self) -> AppLifecycleState {
        self.lifecycle
    }

    /// Takes the requests not yet applied, oldest first. For bindings.
    pub fn take_requests(&mut self) -> Vec<WindowRequest> {
        std::mem::take(&mut self.requests)
    }

    pub(crate) fn set_metrics(&mut self, logical_size: Size, scale_factor: f64) {
        self.logical_size = logical_size;
        self.scale_factor = scale_factor;
    }

    pub(crate) fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    pub(crate) fn set_lifecycle(&mut self, lifecycle: AppLifecycleState) {
        self.lifecycle = lifecycle;
    }

    /// Records that the platform changed fullscreen on its own (for
    /// example the user pressed the window manager's key).
    pub fn sync_fullscreen(&mut self, fullscreen: bool) {
        self.fullscreen = fullscreen;
    }
}

/// The window handle service on `owner`, if one is installed (the
/// [`AppRunner`](crate::AppRunner) always installs one).
pub fn window_handle(owner: &mut BuildOwner) -> Option<&mut WindowHandle> {
    owner.service_mut::<WindowHandle>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_queued_once() {
        let mut handle = WindowHandle::new("a", Size::new(10.0, 10.0), 2.0);
        handle.set_title("a");
        handle.set_title("b");
        handle.toggle_fullscreen();
        handle.request_close();
        handle.request_close();
        assert_eq!(handle.title(), "b");
        assert!(handle.is_fullscreen());
        assert_eq!(
            handle.take_requests(),
            vec![
                WindowRequest::SetTitle("b".into()),
                WindowRequest::SetFullscreen(true),
                WindowRequest::Close,
            ]
        );
        assert!(handle.take_requests().is_empty());
        assert_eq!(handle.scale_factor(), 2.0);
    }
}
