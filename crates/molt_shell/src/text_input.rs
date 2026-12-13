//! Text input and input method (IME) plumbing.
//!
//! The model is Flutter's `TextInput` / `TextInputClient` cut down to what
//! a desktop window offers:
//!
//! - A widget that edits text (later a `TextField`) takes the
//!   [`TextInput`] service from the owner and calls
//!   [`TextInput::attach`] with a client callback when it gains focus, then
//!   keeps [`set_cursor_area`](TextInput::set_cursor_area) up to date so
//!   the input method can place its candidate window, and calls
//!   [`detach`](TextInput::detach) when it loses focus.
//! - The window binding reads [`TextInput::state`] after every event and
//!   frame and turns input methods on or off (winit's `set_ime_allowed`)
//!   and moves the candidate window (`set_ime_cursor_area`).
//! - Input method events arrive as [`AppEvent::Ime`](crate::AppEvent::Ime).
//!   The [`AppRunner`](crate::AppRunner) calls the attached client with an
//!   [`EventCx`], so it can `set_state` like any other callback. Without a
//!   client the events wait in a queue ([`TextInput::take_events`]).
//!
//! Keys still arrive as key events. A text field handles editing keys
//! (arrows, backspace) from the key events and inserted text from
//! [`TextInputEvent::Commit`].
//!
//! The types here have no platform types in them, so they can move into
//! `molt_widgets` unchanged once it grows a text input entry point.

use std::collections::VecDeque;
use std::fmt;
use std::rc::Rc;

use molt_core::Rect;
use molt_widgets::{BuildOwner, EventCx};

/// An input method event, as winit reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
    /// The input method was turned on for the window. Preedit and commit
    /// events may follow.
    Enabled,
    /// The text being composed changed. An empty `text` clears it.
    Preedit {
        /// The composing text.
        text: String,
        /// The caret or highlighted range inside `text`, as UTF-8 byte
        /// offsets `(start, end)`. `None` hides the caret.
        cursor: Option<(usize, usize)>,
    },
    /// Text to insert at the caret, replacing any composing text.
    Commit(String),
    /// The input method was turned off. Any composing text is gone.
    Disabled,
}

/// What the window should do about input methods, written by the focused
/// text widget and read by the binding.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextInputState {
    /// Whether a text widget wants input method events.
    pub active: bool,
    /// The caret or composing region in logical pixels from the top left of
    /// the window, for the input method's candidate window.
    pub cursor_area: Option<Rect>,
}

/// The client callback of an attached text widget.
pub type TextInputClient = Rc<dyn Fn(&mut EventCx<'_>, TextInputEvent)>;

/// Identifies one [`TextInput::attach`], so a widget only detaches its own
/// connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextInputConnection(u64);

/// The text input service on the owner.
#[derive(Default)]
pub struct TextInput {
    state: TextInputState,
    client: Option<(TextInputConnection, TextInputClient)>,
    next_connection: u64,
    queue: VecDeque<TextInputEvent>,
}

impl TextInput {
    /// A service with no client, inactive.
    pub fn new() -> Self {
        Self::default()
    }

    /// What the window should do about input methods.
    pub fn state(&self) -> TextInputState {
        self.state
    }

    /// Whether a client is attached.
    pub fn has_client(&self) -> bool {
        self.client.is_some()
    }

    /// Attaches `client`, replacing any earlier one, and turns input
    /// methods on. Returns the connection to pass to
    /// [`detach`](Self::detach).
    pub fn attach(
        &mut self,
        client: impl Fn(&mut EventCx<'_>, TextInputEvent) + 'static,
    ) -> TextInputConnection {
        self.next_connection += 1;
        let connection = TextInputConnection(self.next_connection);
        self.client = Some((connection, Rc::new(client)));
        self.state.active = true;
        connection
    }

    /// Detaches `connection` if it is the current one, turns input methods
    /// off and forgets the cursor area. Returns whether it was current.
    pub fn detach(&mut self, connection: TextInputConnection) -> bool {
        if self.client.as_ref().is_some_and(|(c, _)| *c == connection) {
            self.client = None;
            self.state = TextInputState::default();
            true
        } else {
            false
        }
    }

    /// Turns input methods on or off without changing the client, for a
    /// widget that drains the queue instead of attaching.
    pub fn set_active(&mut self, active: bool) {
        self.state.active = active;
    }

    /// Sets where the caret is, in logical pixels from the window's top
    /// left.
    pub fn set_cursor_area(&mut self, area: Option<Rect>) {
        self.state.cursor_area = area;
    }

    /// The attached client, for the runner to call.
    pub(crate) fn client(&self) -> Option<TextInputClient> {
        self.client.as_ref().map(|(_, c)| Rc::clone(c))
    }

    /// Queues an event for [`take_events`](Self::take_events).
    pub fn push_event(&mut self, event: TextInputEvent) {
        self.queue.push_back(event);
    }

    /// Takes the queued events, oldest first.
    pub fn take_events(&mut self) -> Vec<TextInputEvent> {
        self.queue.drain(..).collect()
    }
}

impl fmt::Debug for TextInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextInput")
            .field("state", &self.state)
            .field("client", &self.client.as_ref().map(|(c, _)| *c))
            .field("next_connection", &self.next_connection)
            .field("queued", &self.queue.len())
            .finish()
    }
}

/// The text input service on `owner`, if one is installed (the
/// [`AppRunner`](crate::AppRunner) always installs one).
pub fn text_input(owner: &mut BuildOwner) -> Option<&mut TextInput> {
    owner.service_mut::<TextInput>()
}

/// Delivers `event`: to the attached client if there is one, else into the
/// queue. Returns whether a client ran.
pub(crate) fn deliver(owner: &mut BuildOwner, event: TextInputEvent) -> bool {
    let Some(service) = owner.service_mut::<TextInput>() else {
        return false;
    };
    if let Some(client) = service.client() {
        client(&mut EventCx::new(owner), event);
        true
    } else {
        service.push_event(event);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_and_detach_drive_the_state() {
        let mut input = TextInput::new();
        assert!(!input.state().active);
        let first = input.attach(|_, _| {});
        assert!(input.state().active);
        input.set_cursor_area(Some(Rect::from_ltwh(1.0, 2.0, 3.0, 4.0)));
        let second = input.attach(|_, _| {});
        assert!(!input.detach(first), "a replaced connection cannot detach");
        assert!(input.state().active);
        assert!(input.detach(second));
        assert_eq!(input.state(), TextInputState::default());
    }

    #[test]
    fn events_queue_without_a_client() {
        let mut owner = BuildOwner::new();
        owner.insert_service(TextInput::new());
        assert!(!deliver(&mut owner, TextInputEvent::Commit("a".into())));
        assert!(!deliver(&mut owner, TextInputEvent::Disabled));
        let events = text_input(&mut owner).unwrap().take_events();
        assert_eq!(
            events,
            vec![TextInputEvent::Commit("a".into()), TextInputEvent::Disabled]
        );
        assert!(text_input(&mut owner).unwrap().take_events().is_empty());
    }
}
