//! [`TextEditingController`]: the text, selection and composing range of
//! an editable field, behind a copyable handle. Flutter's
//! `TextEditingController`.
//!
//! The value lives in the owner (a render-tree service), together with the
//! field's undo history. A controller made with
//! [`BuildCx::create_text_editing_controller`] belongs to the element that
//! made it and goes away when that element unmounts, like a focus node.
//! Fields showing a controller rebuild when its value changes through the
//! handle; other listeners get callbacks.

use std::fmt;
use std::rc::Rc;

use molt_core::slotmap::{SlotMap, new_key_type};
use molt_render::RenderId;
use molt_text::{RenderEditable, TextEditingValue, TextEditor, TextSelection};

use crate::context::{BuildCx, EventCx, OwnerContext, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::owner::BuildOwner;

new_key_type! {
    /// The id of a [`TextEditingController`] in the owner.
    pub struct ControllerId;
}

/// A listener callback of a controller.
pub type ControllerListener = Rc<dyn Fn(&mut EventCx<'_>, TextEditingController)>;

pub(crate) struct ControllerEntry {
    pub(crate) editor: TextEditor,
    /// The element that created the controller; it is disposed with it.
    creator: Option<ElementId>,
    /// Elements rebuilt on every change (the fields showing it).
    pub(crate) dependents: Vec<ElementId>,
    listeners: Vec<(u64, ControllerListener)>,
}

/// The owner's editing data: controllers and fields waiting for their caret
/// to be scrolled into view.
#[derive(Default)]
pub(crate) struct TextEditingRegistry {
    pub(crate) controllers: SlotMap<ControllerId, ControllerEntry>,
    next_listener: u64,
    /// Editable render objects whose caret should be revealed after the
    /// next layout.
    pub(crate) reveal: Vec<RenderId>,
    /// Whether carets stop blinking, see
    /// [`BuildOwner::deterministic_cursor`].
    pub(crate) deterministic_cursor: bool,
}

impl BuildOwner {
    pub(crate) fn text_registry(&self) -> Option<&TextEditingRegistry> {
        self.render.service::<TextEditingRegistry>()
    }

    pub(crate) fn text_registry_mut(&mut self) -> &mut TextEditingRegistry {
        if self.render.service::<TextEditingRegistry>().is_none() {
            self.render.insert_service(TextEditingRegistry::default());
        }
        self.render
            .service_mut::<TextEditingRegistry>()
            .unwrap_or_else(|| unreachable!("the editing registry was just installed"))
    }

    /// Creates a controller showing `value`, owned by `creator` when given.
    pub(crate) fn create_text_controller(
        &mut self,
        creator: Option<ElementId>,
        value: TextEditingValue,
    ) -> TextEditingController {
        let id = self.text_registry_mut().controllers.insert(ControllerEntry {
            editor: TextEditor::from_value(value),
            creator,
            dependents: Vec::new(),
            listeners: Vec::new(),
        });
        TextEditingController(id)
    }

    pub(crate) fn controller_entry(&self, controller: TextEditingController) -> Option<&ControllerEntry> {
        self.text_registry()?.controllers.get(controller.0)
    }

    pub(crate) fn controller_entry_mut(
        &mut self,
        controller: TextEditingController,
    ) -> Option<&mut ControllerEntry> {
        self.render
            .service_mut::<TextEditingRegistry>()?
            .controllers
            .get_mut(controller.0)
    }

    /// Marks the dependents of `controller` dirty and returns its
    /// listeners, after a change.
    pub(crate) fn controller_changed(
        &mut self,
        controller: TextEditingController,
    ) -> Vec<ControllerListener> {
        let Some(entry) = self.controller_entry(controller) else {
            return Vec::new();
        };
        let dependents = entry.dependents.clone();
        let listeners = entry.listeners.iter().map(|(_, l)| Rc::clone(l)).collect();
        for element in dependents {
            if self.elements.contains(element) {
                self.mark_needs_build(element);
            }
        }
        listeners
    }

    /// Asks for the caret of the editable at `id` to be scrolled into view
    /// after the next layout.
    pub(crate) fn request_caret_reveal(&mut self, id: RenderId) {
        let registry = self.text_registry_mut();
        if !registry.reveal.contains(&id) {
            registry.reveal.push(id);
        }
        // Layout may be clean: make sure a frame runs the reveal.
        self.render.mark_needs_paint(id);
    }

    /// Runs after each layout round: scrolls requested carets into view and
    /// updates the caret area for the input method. Returns whether more
    /// layout work is needed (never: scrolling an editable is paint only).
    pub(crate) fn text_after_layout(&mut self) -> bool {
        let reveal = match self.render.service_mut::<TextEditingRegistry>() {
            Some(registry) => std::mem::take(&mut registry.reveal),
            None => Vec::new(),
        };
        for id in reveal {
            let target = self
                .render
                .object::<RenderEditable>(id)
                .map(RenderEditable::scroll_offset_to_reveal_caret);
            if let Some(target) = target {
                RenderEditable::set_scroll_offset_in(&mut self.render, id, target);
            }
        }
        self.update_text_input_cursor_area();
        false
    }

    /// Disposes the controllers `element` created and drops it as a
    /// dependent.
    pub(crate) fn text_element_unmounted(&mut self, element: ElementId) {
        self.text_input_element_unmounted(element);
        let Some(registry) = self.render.service_mut::<TextEditingRegistry>() else {
            return;
        };
        registry
            .controllers
            .retain(|_, entry| entry.creator != Some(element));
        for entry in registry.controllers.values_mut() {
            entry.dependents.retain(|&e| e != element);
        }
    }
}

/// The text, selection and composing range of an editable field. A
/// copyable handle to data in the owner. Flutter's `TextEditingController`.
///
/// Changing the value through the handle rebuilds the fields showing it and
/// runs its listeners. A handle whose controller was disposed reads as empty
/// and ignores changes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextEditingController(pub(crate) ControllerId);

impl fmt::Debug for TextEditingController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("TextEditingController").field(&self.0).finish()
    }
}

impl TextEditingController {
    /// A controller showing `text` with the caret at its end, owned by
    /// nobody: it lives as long as the owner. Prefer
    /// [`BuildCx::create_text_editing_controller`] inside widgets.
    pub fn new(cx: &mut impl OwnerContext, text: impl Into<String>) -> Self {
        owner_of_mut(cx).create_text_controller(None, TextEditingValue::new(text))
    }

    /// A controller showing `value`, owned by nobody.
    pub fn from_value(cx: &mut impl OwnerContext, value: TextEditingValue) -> Self {
        owner_of_mut(cx).create_text_controller(None, value)
    }

    /// The id in the owner.
    pub fn id(self) -> ControllerId {
        self.0
    }

    /// Whether the controller still exists.
    pub fn exists(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).controller_entry(self).is_some()
    }

    /// The whole value. Empty for a disposed controller.
    pub fn value(self, cx: &impl OwnerContext) -> TextEditingValue {
        owner_of(cx)
            .controller_entry(self)
            .map(|e| e.editor.value.clone())
            .unwrap_or_default()
    }

    /// The text.
    pub fn text(self, cx: &impl OwnerContext) -> String {
        owner_of(cx)
            .controller_entry(self)
            .map(|e| e.editor.value.text.clone())
            .unwrap_or_default()
    }

    /// The selection.
    pub fn selection(self, cx: &impl OwnerContext) -> TextSelection {
        owner_of(cx)
            .controller_entry(self)
            .map(|e| e.editor.value.selection)
            .unwrap_or_default()
    }

    /// Whether the undo history has a step to undo.
    pub fn can_undo(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx)
            .controller_entry(self)
            .is_some_and(|e| e.editor.history.can_undo())
    }

    /// Whether the undo history has a step to redo.
    pub fn can_redo(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx)
            .controller_entry(self)
            .is_some_and(|e| e.editor.history.can_redo())
    }

    /// Replaces the value (clamped to the text), rebuilds the fields showing
    /// it and runs the listeners when it changed. Flutter's `value` setter.
    pub fn set_value(self, cx: &mut impl OwnerContext, value: TextEditingValue) {
        let owner = owner_of_mut(cx);
        let Some(entry) = owner.controller_entry_mut(self) else {
            return;
        };
        let value = value.clamped();
        if entry.editor.value == value {
            return;
        }
        entry.editor.set_value(value);
        let listeners = owner.controller_changed(self);
        let mut cx = EventCx::new(owner);
        for listener in listeners {
            listener(&mut cx, self);
        }
    }

    /// Replaces the text, putting the caret at its end and ending
    /// composing. Flutter's `text` setter.
    pub fn set_text(self, cx: &mut impl OwnerContext, text: impl Into<String>) {
        self.set_value(cx, TextEditingValue::new(text));
    }

    /// Replaces the selection, clamped. Flutter's `selection` setter.
    pub fn set_selection(self, cx: &mut impl OwnerContext, selection: TextSelection) {
        let mut value = self.value(cx);
        value.selection = selection;
        self.set_value(cx, value);
    }

    /// Empties the text. Flutter's `clear`.
    pub fn clear(self, cx: &mut impl OwnerContext) {
        self.set_text(cx, "");
    }

    /// Adds a listener that runs after every change. Returns an id for
    /// [`remove_listener`](Self::remove_listener).
    pub fn add_listener(
        self,
        cx: &mut impl OwnerContext,
        f: impl Fn(&mut EventCx<'_>, TextEditingController) + 'static,
    ) -> u64 {
        let owner = owner_of_mut(cx);
        let registry = owner.text_registry_mut();
        registry.next_listener += 1;
        let id = registry.next_listener;
        if let Some(entry) = registry.controllers.get_mut(self.0) {
            entry.listeners.push((id, Rc::new(f)));
        }
        id
    }

    /// Removes a listener added with [`add_listener`](Self::add_listener).
    pub fn remove_listener(self, cx: &mut impl OwnerContext, id: u64) {
        if let Some(entry) = owner_of_mut(cx).controller_entry_mut(self) {
            entry.listeners.retain(|(i, _)| *i != id);
        }
    }

    /// Disposes the controller now. Later calls through the handle do
    /// nothing.
    pub fn dispose(self, cx: &mut impl OwnerContext) {
        if let Some(registry) = owner_of_mut(cx).render.service_mut::<TextEditingRegistry>() {
            registry.controllers.remove(self.0);
        }
    }

    /// Makes `element` rebuild whenever the value changes.
    pub(crate) fn add_dependent(self, owner: &mut BuildOwner, element: ElementId) {
        if let Some(entry) = owner.controller_entry_mut(self)
            && !entry.dependents.contains(&element)
        {
            entry.dependents.push(element);
        }
    }

    /// Stops rebuilding `element` on changes.
    pub(crate) fn remove_dependent(self, owner: &mut BuildOwner, element: ElementId) {
        if let Some(entry) = owner.controller_entry_mut(self) {
            entry.dependents.retain(|&e| e != element);
        }
    }
}

impl BuildCx<'_> {
    /// Creates a controller showing `text`, owned by this element: it is
    /// disposed when the element unmounts. Call it in `init_state`.
    pub fn create_text_editing_controller(&mut self, text: impl Into<String>) -> TextEditingController {
        let element = self.element();
        owner_of_mut(self).create_text_controller(Some(element), TextEditingValue::new(text))
    }
}
