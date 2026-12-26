//! Text input and input method (IME) plumbing.
//!
//! The service ([`TextInput`]) and its types live in `molt_widgets`, where
//! [`EditableText`](molt_widgets::EditableText) attaches to it; this crate
//! re-exports them. The shell's part:
//!
//! - Input method events arrive as [`AppEvent::Ime`](crate::AppEvent::Ime)
//!   and go to [`BuildOwner::handle_text_input_event`]: to the attached
//!   field, or into the service's queue.
//! - The window reads [`AppRunner::text_input_state`](crate::AppRunner::text_input_state)
//!   after every event and frame, turns input methods on or off (winit's
//!   `set_ime_allowed`), sets the input purpose (`set_ime_purpose`) and
//!   moves the candidate window (`set_ime_cursor_area`).
//! - Every key event goes to the focused widget with the platform's text
//!   on presses and repeats. The shell never drops a key event because an
//!   input method commit carried the same text: `molt_widgets` decides
//!   which of the two inserts (see its `text_input` module).

use molt_widgets::{BuildOwner, TextInput};

/// The text input service on `owner`, if one is installed (the
/// [`AppRunner`](crate::AppRunner) always installs one). Kept for
/// compatibility; [`BuildOwner::text_input`] installs one when missing.
pub fn text_input(owner: &mut BuildOwner) -> Option<&mut TextInput> {
    owner.service_mut::<TextInput>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use molt_widgets::TextInputEvent;

    #[test]
    fn events_queue_without_a_client() {
        let mut owner = BuildOwner::new();
        assert!(text_input(&mut owner).is_none());
        owner.insert_service(TextInput::new());
        assert!(!owner.handle_text_input_event(TextInputEvent::Commit("a".into())));
        assert!(!owner.handle_text_input_event(TextInputEvent::Disabled));
        let events = text_input(&mut owner).unwrap().take_events();
        assert_eq!(
            events,
            vec![TextInputEvent::Commit("a".into()), TextInputEvent::Disabled]
        );
        assert!(text_input(&mut owner).unwrap().take_events().is_empty());
    }
}
