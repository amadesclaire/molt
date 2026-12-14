//! The text input service: the link between the focused editable field and
//! the platform's input method. Flutter's `TextInput` and
//! `TextInputConnection` from `services/text_input.dart`, headless.
//!
//! An editable field attaches a client when it gains focus and detaches it
//! when it loses focus. After each frame the shell reads
//! [`BuildOwner::text_input_state`] (whether a field takes text, where its
//! caret is in window coordinates, what kind of text it wants) and turns the
//! platform's input method on or off and positions its candidate window.
//! Input method events come back through
//! [`BuildOwner::handle_text_input_event`].
//!
//! # Key text and input method commits
//!
//! Flutter desktop inserts the `text` of printable key presses through the
//! focused field, and input method commits through the same field. A
//! platform may report one typed character both ways (a key event with
//! text, and a commit of the same text). The rule here, see
//! [`TextInput`]: a key press inserts its text when nothing is composing,
//! no control or meta modifier is held (control together with alt, as
//! AltGr sends on Windows, still types) and the text has no control
//! characters. While a field composes (a non-empty preedit), key presses
//! go to the input method only: the field swallows them. An insertion from
//! one source that repeats the text of the insertion just made by the other
//! source, with nothing else in between, is dropped as an echo. So a shell
//! sends every key event and every input method event as it gets them, and
//! never deduplicates.

use std::fmt;
use std::rc::Rc;

use molt_core::Rect;
use molt_text::{RenderEditable, TextEditingDelta};

use crate::context::{EventCx, OwnerContext, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::owner::BuildOwner;

/// An event from the platform's input method. The variants of winit's
/// `Ime` event, plus Flutter's delta updates and actions.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextInputEvent {
    /// The input method is ready for the focused field.
    Enabled,
    /// The text being composed changed. An empty `text` ends composing
    /// without inserting anything. `cursor` is the byte range of the
    /// input method's cursor inside `text`; the caret goes to its start.
    Preedit {
        /// The composing text.
        text: String,
        /// The cursor inside `text`, in bytes.
        cursor: Option<(usize, usize)>,
    },
    /// Final text: replaces the composing text (or the selection).
    Commit(String),
    /// The input method was turned off. Composing text is kept.
    Disabled,
    /// Edits in Flutter's delta model (`TextEditingDeltas`), applied in
    /// order, as Android-style input methods send them.
    UpdateEditingValue(Vec<TextEditingDelta>),
    /// The input method's action button (done, next, search...).
    PerformAction(TextInputAction),
}

/// The kind of text a field takes, a hint for the input method. Flutter's
/// `TextInputType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextInputType {
    /// Plain text on one line.
    #[default]
    Text,
    /// Text over several lines: Enter types a newline.
    Multiline,
    /// Numbers.
    Number,
    /// A phone number.
    Phone,
    /// A date and time.
    Datetime,
    /// An email address.
    EmailAddress,
    /// A URL.
    Url,
    /// A password shown as visible text.
    VisiblePassword,
    /// A person's name.
    Name,
    /// A postal address.
    StreetAddress,
    /// No input method keyboard.
    None,
}

/// What the input method's action button does. Flutter's `TextInputAction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextInputAction {
    /// No action.
    None,
    /// The platform's default.
    Unspecified,
    /// Done: submits and leaves the field.
    Done,
    /// Go to the target of the text.
    Go,
    /// Search for the text.
    Search,
    /// Send the text.
    Send,
    /// Move to the next field.
    Next,
    /// Move to the previous field.
    Previous,
    /// Continue an action.
    ContinueAction,
    /// Join something.
    Join,
    /// Route to the text.
    Route,
    /// Call an emergency number.
    EmergencyCall,
    /// Insert a newline.
    Newline,
}

/// What the shell needs to drive the platform's input method, read after
/// each frame with [`BuildOwner::text_input_state`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextInputState {
    /// Whether a field takes text: the shell turns the input method on.
    pub active: bool,
    /// The caret of the attached field in root (window) coordinates, for
    /// the input method's candidate window. Updated after each layout.
    pub cursor_area: Option<Rect>,
    /// The kind of text the field takes.
    pub input_type: TextInputType,
    /// The action button the field asks for. `None` when nothing is
    /// attached.
    pub action: Option<TextInputAction>,
    /// Whether the field hides its text (a password field).
    pub obscure_text: bool,
    /// Whether the input method may autocorrect.
    pub autocorrect: bool,
    /// Whether the input method may suggest words.
    pub enable_suggestions: bool,
}

/// The configuration a client attaches with. Flutter's
/// `TextInputConfiguration`, reduced to the hints [`TextInputState`]
/// passes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct TextInputConfiguration {
    /// The kind of text.
    pub input_type: TextInputType,
    /// The action button.
    pub action: TextInputAction,
    /// Whether the text is hidden.
    pub obscure_text: bool,
    /// Whether autocorrect is allowed.
    pub autocorrect: bool,
    /// Whether suggestions are allowed.
    pub enable_suggestions: bool,
}

impl Default for TextInputConfiguration {
    fn default() -> Self {
        Self {
            input_type: TextInputType::Text,
            action: TextInputAction::Done,
            obscure_text: false,
            autocorrect: true,
            enable_suggestions: true,
        }
    }
}

/// The callback receiving input method events for the attached field.
pub type TextInputClient = Rc<dyn Fn(&mut EventCx<'_>, TextInputEvent)>;

/// Proof of an attachment, to detach with. A newer attachment replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextInputConnection(u64);

/// Where an insertion came from, for the echo rule (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InsertionSource {
    Key,
    InputMethod,
}

struct Client {
    connection: TextInputConnection,
    callback: TextInputClient,
    element: Option<ElementId>,
    editable: Option<molt_render::RenderId>,
}

/// The text input service, a render-tree service
/// ([`BuildOwner::insert_service`]). [`BuildOwner::text_input`] installs
/// one when missing.
///
/// Holds at most one client: the focused editable field. Events that
/// arrive without a client queue up until [`take_events`](Self::take_events).
#[derive(Default)]
pub struct TextInput {
    state: TextInputState,
    client: Option<Client>,
    next_connection: u64,
    queue: Vec<TextInputEvent>,
    last_insertion: Option<(InsertionSource, String)>,
}

impl TextInput {
    /// A service with no client.
    pub fn new() -> Self {
        Self::default()
    }

    /// The state for the shell.
    pub fn state(&self) -> TextInputState {
        self.state
    }

    /// Whether a client is attached.
    pub fn has_client(&self) -> bool {
        self.client.is_some()
    }

    /// The element of the attached client, if it gave one.
    pub fn client_element(&self) -> Option<ElementId> {
        self.client.as_ref().and_then(|c| c.element)
    }

    /// Attaches `client`, replacing any other, and marks the state active.
    pub fn attach(&mut self, client: impl Fn(&mut EventCx<'_>, TextInputEvent) + 'static) -> TextInputConnection {
        self.attach_with(None, TextInputConfiguration::default(), Rc::new(client))
    }

    /// Attaches `client` for `element` with `configuration`.
    pub fn attach_with(
        &mut self,
        element: Option<ElementId>,
        configuration: TextInputConfiguration,
        client: TextInputClient,
    ) -> TextInputConnection {
        self.next_connection += 1;
        let connection = TextInputConnection(self.next_connection);
        self.client = Some(Client {
            connection,
            callback: client,
            element,
            editable: None,
        });
        self.last_insertion = None;
        self.state = TextInputState {
            active: true,
            cursor_area: None,
            input_type: configuration.input_type,
            action: Some(configuration.action),
            obscure_text: configuration.obscure_text,
            autocorrect: configuration.autocorrect,
            enable_suggestions: configuration.enable_suggestions,
        };
        connection
    }

    /// Detaches the client of `connection`. Returns false, doing nothing,
    /// when a newer attachment replaced it.
    pub fn detach(&mut self, connection: TextInputConnection) -> bool {
        if self.client.as_ref().is_some_and(|c| c.connection == connection) {
            self.client = None;
            self.state = TextInputState::default();
            self.last_insertion = None;
            true
        } else {
            false
        }
    }

    /// Whether `connection` is the current attachment.
    pub fn is_attached(&self, connection: TextInputConnection) -> bool {
        self.client.as_ref().is_some_and(|c| c.connection == connection)
    }

    /// Sets whether the input method should be on.
    pub fn set_active(&mut self, active: bool) {
        self.state.active = active;
    }

    /// Sets the caret area reported to the shell.
    pub fn set_cursor_area(&mut self, area: Option<Rect>) {
        self.state.cursor_area = area;
    }

    /// Updates the hints of the current attachment.
    pub fn set_configuration(&mut self, connection: TextInputConnection, configuration: TextInputConfiguration) {
        if self.is_attached(connection) {
            self.state.input_type = configuration.input_type;
            self.state.action = Some(configuration.action);
            self.state.obscure_text = configuration.obscure_text;
            self.state.autocorrect = configuration.autocorrect;
            self.state.enable_suggestions = configuration.enable_suggestions;
        }
    }

    /// Sets the editable render object whose caret becomes
    /// [`TextInputState::cursor_area`] after each layout.
    pub(crate) fn set_editable(&mut self, connection: TextInputConnection, editable: Option<molt_render::RenderId>) {
        if let Some(client) = self.client.as_mut().filter(|c| c.connection == connection) {
            client.editable = editable;
        }
    }

    fn client(&self) -> Option<TextInputClient> {
        self.client.as_ref().map(|c| Rc::clone(&c.callback))
    }

    /// Queues an event for later, as when no client is attached.
    pub fn push_event(&mut self, event: TextInputEvent) {
        self.queue.push(event);
    }

    /// Takes the events that arrived without a client.
    pub fn take_events(&mut self) -> Vec<TextInputEvent> {
        std::mem::take(&mut self.queue)
    }

    /// Applies the echo rule to an insertion of `text` from `source`.
    /// Returns whether to insert it.
    pub(crate) fn accept_insertion(&mut self, source: InsertionSource, text: &str) -> bool {
        match self.last_insertion.take() {
            Some((last, last_text)) if last != source && last_text == text => false,
            _ => {
                self.last_insertion = Some((source, text.to_owned()));
                true
            }
        }
    }

    /// Forgets the last insertion: something else happened in between.
    pub(crate) fn break_echo(&mut self) {
        self.last_insertion = None;
    }
}

impl fmt::Debug for TextInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextInput")
            .field("state", &self.state)
            .field("client", &self.client.as_ref().map(|c| c.connection))
            .field("next_connection", &self.next_connection)
            .field("queued", &self.queue.len())
            .finish_non_exhaustive()
    }
}

impl BuildOwner {
    /// The text input service, installing one when there is none.
    pub fn text_input(&mut self) -> &mut TextInput {
        if self.render.service::<TextInput>().is_none() {
            self.render.insert_service(TextInput::new());
        }
        self.render
            .service_mut::<TextInput>()
            .unwrap_or_else(|| unreachable!("the text input service was just installed"))
    }

    /// The state the shell reads after each frame: whether a field takes
    /// text, its caret in root coordinates and its hints. Default (inactive)
    /// without a service.
    pub fn text_input_state(&self) -> TextInputState {
        self.render.service::<TextInput>().map(TextInput::state).unwrap_or_default()
    }

    /// Routes an input method event to the attached field, or queues it
    /// when nothing is attached. Returns whether a client got it. Pending
    /// focus changes are applied afterwards; the edit shows at the next
    /// [`pump`](Self::pump).
    pub fn handle_text_input_event(&mut self, event: TextInputEvent) -> bool {
        let client = self.text_input().client();
        let delivered = if let Some(client) = client {
            client(&mut EventCx::new(self), event);
            true
        } else {
            self.text_input().push_event(event);
            false
        };
        self.after_input();
        delivered
    }

    /// Applies input method edits in Flutter's delta model to the attached
    /// field. Flutter's `updateEditingValueWithDeltas`.
    pub fn update_editing_value(&mut self, deltas: Vec<TextEditingDelta>) -> bool {
        self.handle_text_input_event(TextInputEvent::UpdateEditingValue(deltas))
    }

    /// Detaches the client of an unmounted element.
    pub(crate) fn text_input_element_unmounted(&mut self, element: ElementId) {
        if let Some(input) = self.render.service_mut::<TextInput>()
            && let Some(client) = &input.client
            && client.element == Some(element)
        {
            let connection = client.connection;
            input.detach(connection);
        }
    }

    /// After layout: the attached field's caret in root coordinates.
    pub(crate) fn update_text_input_cursor_area(&mut self) {
        let Some(input) = self.render.service::<TextInput>() else {
            return;
        };
        let Some(id) = input.client.as_ref().and_then(|c| c.editable) else {
            return;
        };
        let area = self.render.object::<RenderEditable>(id).and_then(RenderEditable::caret_rect).map(|rect| {
            crate::geometry::local_to_global(&self.render, id, false).transform_rect_bbox(rect)
        });
        if let Some(input) = self.render.service_mut::<TextInput>() {
            input.state.cursor_area = area;
        }
    }
}

/// The text input service of any owner context.
pub(crate) fn text_input_of(cx: &mut impl OwnerContext) -> &mut TextInput {
    owner_of_mut(cx).text_input()
}

/// The text input state of any owner context.
pub(crate) fn text_input_state_of(cx: &impl OwnerContext) -> TextInputState {
    owner_of(cx).text_input_state()
}

impl crate::testing::WidgetTester {
    /// The [`EditableText`](crate::EditableText) at `element` or below it.
    fn editable_at(&self, element: ElementId) -> Option<ElementId> {
        let owner = self.owner();
        std::iter::once(element)
            .chain(owner.descendants(element))
            .find(|&e| owner.widget(e).is_some_and(crate::Widget::is::<crate::EditableText>))
    }

    /// Focuses the field at or below `element`, which attaches it to the
    /// text input service, as tapping it to show the keyboard does.
    /// Returns whether a field was found. Flutter's `showKeyboard`.
    pub fn show_keyboard(&mut self, element: ElementId) -> bool {
        let Some(field) = self.editable_at(element) else {
            return false;
        };
        let focus = self
            .owner()
            .with_state::<crate::EditableTextState, _>(field, crate::EditableTextState::focus_node)
            .flatten();
        let Some(focus) = focus else {
            return false;
        };
        focus.request_focus(self);
        self.owner_mut().after_input();
        true
    }

    /// Focuses the field at or below `element` and replaces its whole text
    /// with `text` through the input method, caret at the end, as Flutter's
    /// `enterText` does: formatters and `on_changed` run. Returns whether a
    /// field got the text. Pump to see it.
    pub fn enter_text(&mut self, element: ElementId, text: &str) -> bool {
        if !self.show_keyboard(element) {
            return false;
        }
        let Some(field) = self.editable_at(element) else {
            return false;
        };
        let controller = self
            .owner()
            .with_state::<crate::EditableTextState, _>(field, crate::EditableTextState::controller)
            .flatten();
        let Some(controller) = controller else {
            return false;
        };
        let old = controller.value(self);
        let new = molt_text::TextEditingValue::new(text);
        self.owner_mut().update_editing_value(vec![TextEditingDelta::between(&old, &new)])
    }

    /// Sends an input method event, see
    /// [`BuildOwner::handle_text_input_event`].
    pub fn send_text_input_event(&mut self, event: TextInputEvent) -> bool {
        self.owner_mut().handle_text_input_event(event)
    }

    /// The state the shell would read after the last frame.
    pub fn text_input_state(&self) -> TextInputState {
        self.owner().text_input_state()
    }

    /// The clipboard service (in memory unless one was installed).
    pub fn clipboard(&mut self) -> &mut crate::ClipboardService {
        self.owner_mut().clipboard()
    }
}
