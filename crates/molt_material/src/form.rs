//! Flutter's `Form`, `FormField` and `AutovalidateMode`, with a copyable
//! [`FormHandle`] standing in for `GlobalKey<FormState>`.

use std::fmt;
use std::rc::Rc;

use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    BuildCx, BuildOwner, Callback, ElementId, EventCx, GlobalKey, InheritedWidget, IntoWidget, OwnerContext,
    State, StateHandle, StatefulWidget, StatelessWidget, Widget,
};

/// When fields validate on their own. Flutter's `AutovalidateMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutovalidateMode {
    /// Only when the form or field is asked to.
    #[default]
    Disabled,
    /// On every build.
    Always,
    /// After the user changed the field (or, on a form, any field).
    OnUserInteraction,
}

/// Anything that can reach the build owner: event callbacks, the owner and
/// the tester. Lets a [`FormHandle`] run from a button callback or a test.
pub trait FormContext {
    /// The build owner.
    fn form_owner(&mut self) -> &mut BuildOwner;
}

impl FormContext for EventCx<'_> {
    fn form_owner(&mut self) -> &mut BuildOwner {
        self.owner_mut()
    }
}

impl FormContext for BuildOwner {
    fn form_owner(&mut self) -> &mut BuildOwner {
        self
    }
}

impl FormContext for WidgetTester {
    fn form_owner(&mut self) -> &mut BuildOwner {
        self.owner_mut()
    }
}

/// A container for form fields: validates, saves and resets them together.
/// Flutter's `Form`.
#[derive(Clone)]
pub struct Form {
    /// The subtree holding the fields.
    pub child: Widget,
    /// When the fields validate on their own.
    pub autovalidate_mode: AutovalidateMode,
    /// Called when any field changes.
    pub on_changed: Option<Callback>,
}

impl fmt::Debug for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Form")
            .field("autovalidate_mode", &self.autovalidate_mode)
            .finish_non_exhaustive()
    }
}

impl Form {
    /// A form around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
            autovalidate_mode: AutovalidateMode::Disabled,
            on_changed: None,
        }
    }

    /// Sets the autovalidate mode.
    #[must_use]
    pub fn autovalidate_mode(mut self, mode: AutovalidateMode) -> Self {
        self.autovalidate_mode = mode;
        self
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }
}

/// The state of a [`Form`].
#[derive(Debug, Default)]
pub struct FormState {
    has_interacted: bool,
    generation: u64,
}

impl StatefulWidget for Form {
    type State = FormState;

    fn create_state(&self) -> FormState {
        FormState::default()
    }
}

impl State<Form> for FormState {
    fn build(&mut self, widget: &Form, cx: &mut BuildCx<'_>) -> Widget {
        FormScope {
            form: cx.element(),
            mode: widget.autovalidate_mode,
            has_interacted: self.has_interacted,
            generation: self.generation,
            child: widget.child.clone(),
        }
        .into_widget()
    }
}

/// What fields learn from their form.
#[derive(Clone, Debug)]
struct FormScope {
    form: ElementId,
    mode: AutovalidateMode,
    has_interacted: bool,
    generation: u64,
    child: Widget,
}

impl InheritedWidget for FormScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.generation != old.generation
            || self.mode != old.mode
            || self.has_interacted != old.has_interacted
    }
}

/// A copyable handle to a [`Form`], Flutter's `FormState` reached through
/// `Form.of` or a global key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormHandle {
    element: ElementId,
}

impl FormHandle {
    /// The form above `cx`, without depending on it. Flutter's
    /// `Form.maybeOf`.
    pub fn of(cx: &BuildCx<'_>) -> Option<Self> {
        cx.get_inherited::<FormScope>().map(|s| Self { element: s.form })
    }

    /// The form whose [`Form`] widget carries `key`.
    pub fn from_key(cx: &mut impl FormContext, key: &GlobalKey) -> Option<Self> {
        let owner = cx.form_owner();
        let element = owner.element_for(key)?;
        StateHandle::<FormState>::new(element)
            .is_mounted(owner)
            .then_some(Self { element })
    }

    /// The form's element.
    pub fn element(self) -> ElementId {
        self.element
    }

    /// The fields below the form, in tree order.
    fn fields(self, owner: &BuildOwner) -> Vec<(ElementId, FieldOps)> {
        owner
            .descendants(self.element)
            .into_iter()
            .filter_map(|e| {
                let marker = owner.widget(e)?.downcast_ref::<FieldMarker>()?;
                Some((owner.parent(e)?, marker.ops))
            })
            .collect()
    }

    /// Validates every field, showing their errors. Returns whether all are
    /// valid. Flutter's `FormState.validate`. The new errors reach the
    /// field states after the current (or next) build pass.
    pub fn validate(self, cx: &mut impl FormContext) -> bool {
        let owner = cx.form_owner();
        let fields = self.fields(owner);
        let mut valid = true;
        for (element, ops) in fields {
            valid &= (ops.validate)(owner, element);
        }
        valid
    }

    /// Saves every field (each runs its `on_saved`). Flutter's
    /// `FormState.save`.
    pub fn save(self, cx: &mut impl FormContext) {
        let owner = cx.form_owner();
        for (element, ops) in self.fields(owner) {
            (ops.save)(owner, element);
        }
    }

    /// Resets every field to its initial value and clears the errors.
    /// Flutter's `FormState.reset`.
    pub fn reset(self, cx: &mut impl FormContext) {
        let owner = cx.form_owner();
        for (element, ops) in self.fields(owner) {
            (ops.reset)(owner, element);
        }
        StateHandle::<FormState>::new(self.element).set_state(owner, |s| {
            s.has_interacted = false;
            s.generation += 1;
        });
    }

    /// Records that a field changed: runs `on_changed` and, in
    /// [`AutovalidateMode::OnUserInteraction`], starts validating every
    /// field.
    fn field_did_change(self, cx: &mut EventCx<'_>) {
        let on_changed = cx
            .owner()
            .widget(self.element)
            .and_then(|w| w.downcast_ref::<Form>())
            .and_then(|f| f.on_changed.clone());
        StateHandle::<FormState>::new(self.element).set_state(cx, |s| {
            s.has_interacted = true;
            s.generation += 1;
        });
        if let Some(f) = on_changed {
            f(cx);
        }
    }
}

/// The validate, save and reset entry points of one field's value type.
#[derive(Clone, Copy)]
struct FieldOps {
    validate: fn(&mut BuildOwner, ElementId) -> bool,
    save: fn(&mut BuildOwner, ElementId),
    reset: fn(&mut BuildOwner, ElementId),
}

impl fmt::Debug for FieldOps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FieldOps")
    }
}

/// Marks a form field's subtree so the form can find it.
#[derive(Clone, Debug)]
struct FieldMarker {
    ops: FieldOps,
    child: Widget,
}

impl StatelessWidget for FieldMarker {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.child.clone()
    }
}

/// Checks a value, returning the error text or `None` when valid.
pub type FormFieldValidator<T> = Rc<dyn Fn(Option<&T>) -> Option<String>>;
/// Receives the value on save.
pub type FormFieldSetter<T> = Rc<dyn Fn(Option<&T>)>;
/// Builds a field from its state and a handle to change it.
pub type FormFieldBuilder<T> = Rc<dyn Fn(&mut BuildCx<'_>, &FormFieldState<T>, FormFieldHandle<T>) -> Widget>;
/// Runs after a reset with the initial value (a molt addition, see
/// [`FormField::on_reset`]).
pub type FormFieldReset<T> = Rc<dyn Fn(&mut BuildOwner, Option<&T>)>;

/// One field of a [`Form`]: keeps a value and its validation error.
/// Flutter's `FormField<T>`.
pub struct FormField<T: Clone + 'static> {
    /// Builds the field's widgets.
    pub builder: FormFieldBuilder<T>,
    /// The first value, and the value a reset goes back to.
    pub initial_value: Option<T>,
    /// Checks the value.
    pub validator: Option<FormFieldValidator<T>>,
    /// Receives the value on save.
    pub on_saved: Option<FormFieldSetter<T>>,
    /// Runs after a reset, with the initial value. Flutter subclasses
    /// `FormFieldState` for this (as `TextFormField` does to reset its
    /// controller); molt takes a callback.
    pub on_reset: Option<FormFieldReset<T>>,
    /// When the field validates on its own; the form's mode applies when
    /// this is [`AutovalidateMode::Disabled`].
    pub autovalidate_mode: AutovalidateMode,
    /// Whether the field takes part (a disabled field is skipped).
    pub enabled: bool,
}

impl<T: Clone + 'static> Clone for FormField<T> {
    fn clone(&self) -> Self {
        Self {
            builder: Rc::clone(&self.builder),
            initial_value: self.initial_value.clone(),
            validator: self.validator.clone(),
            on_saved: self.on_saved.clone(),
            on_reset: self.on_reset.clone(),
            autovalidate_mode: self.autovalidate_mode,
            enabled: self.enabled,
        }
    }
}

impl<T: Clone + 'static> fmt::Debug for FormField<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FormField")
            .field("autovalidate_mode", &self.autovalidate_mode)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> FormField<T> {
    /// A field built by `builder`.
    pub fn new(
        builder: impl Fn(&mut BuildCx<'_>, &FormFieldState<T>, FormFieldHandle<T>) -> Widget + 'static,
    ) -> Self {
        Self {
            builder: Rc::new(builder),
            initial_value: None,
            validator: None,
            on_saved: None,
            on_reset: None,
            autovalidate_mode: AutovalidateMode::Disabled,
            enabled: true,
        }
    }

    /// Sets the initial value.
    #[must_use]
    pub fn initial_value(mut self, value: T) -> Self {
        self.initial_value = Some(value);
        self
    }

    /// Sets the validator.
    #[must_use]
    pub fn validator(mut self, f: impl Fn(Option<&T>) -> Option<String> + 'static) -> Self {
        self.validator = Some(Rc::new(f));
        self
    }

    /// Sets `on_saved`.
    #[must_use]
    pub fn on_saved(mut self, f: impl Fn(Option<&T>) + 'static) -> Self {
        self.on_saved = Some(Rc::new(f));
        self
    }

    /// Sets `on_reset`.
    #[must_use]
    pub fn on_reset(mut self, f: impl Fn(&mut BuildOwner, Option<&T>) + 'static) -> Self {
        self.on_reset = Some(Rc::new(f));
        self
    }

    /// Sets the autovalidate mode.
    #[must_use]
    pub fn autovalidate_mode(mut self, mode: AutovalidateMode) -> Self {
        self.autovalidate_mode = mode;
        self
    }

    /// Enables or disables the field.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// The state of a [`FormField`]. Flutter's `FormFieldState<T>`.
#[derive(Debug)]
pub struct FormFieldState<T> {
    value: Option<T>,
    error: Option<String>,
    has_interacted: bool,
    form: Option<FormHandle>,
}

impl<T> FormFieldState<T> {
    /// The current value.
    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// The error of the last validation.
    pub fn error_text(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether the last validation failed.
    pub fn has_error(&self) -> bool {
        self.error.is_some()
    }

    /// Whether the user changed the value since the last reset.
    pub fn has_interacted_by_user(&self) -> bool {
        self.has_interacted
    }
}

/// A copyable handle to a [`FormField`]'s state, given to its builder.
pub struct FormFieldHandle<T> {
    handle: StateHandle<FormFieldState<T>>,
}

impl<T> Clone for FormFieldHandle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for FormFieldHandle<T> {}

impl<T: 'static> fmt::Debug for FormFieldHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FormFieldHandle")
            .field("element", &self.handle.element())
            .finish()
    }
}

impl<T: Clone + 'static> FormFieldHandle<T> {
    /// The handle of the field state at `element`.
    pub fn new(element: ElementId) -> Self {
        Self {
            handle: StateHandle::new(element),
        }
    }

    /// The field's element.
    pub fn element(self) -> ElementId {
        self.handle.element()
    }

    /// Sets the value as the user did, marking the field interacted with
    /// and telling the form. Flutter's `didChange`.
    pub fn did_change(self, cx: &mut EventCx<'_>, value: Option<T>) {
        self.handle.set_state(cx, |s| {
            s.value = value;
            s.has_interacted = true;
        });
        if let Some(Some(form)) = self.handle.read(cx, |s| s.form) {
            form.field_did_change(cx);
        }
    }

    /// Sets the value without marking an interaction. Flutter's `setValue`.
    pub fn set_value(self, cx: &mut impl OwnerContext, value: Option<T>) {
        self.handle.set_state(cx, |s| s.value = value);
    }

    /// The current value.
    pub fn value(self, cx: &impl OwnerContext) -> Option<T> {
        self.handle.read(cx, |s| s.value.clone()).flatten()
    }

    /// The current error.
    pub fn error_text(self, cx: &impl OwnerContext) -> Option<String> {
        self.handle.read(cx, |s| s.error.clone()).flatten()
    }

    /// Validates the field, showing the error. Returns whether it is valid.
    pub fn validate(self, cx: &mut impl FormContext) -> bool {
        validate_field::<T>(cx.form_owner(), self.handle.element())
    }

    /// Saves the field.
    pub fn save(self, cx: &mut impl FormContext) {
        save_field::<T>(cx.form_owner(), self.handle.element());
    }

    /// Resets the field.
    pub fn reset(self, cx: &mut impl FormContext) {
        reset_field::<T>(cx.form_owner(), self.handle.element());
    }
}

fn field_widget<T: Clone + 'static>(owner: &BuildOwner, element: ElementId) -> Option<FormField<T>> {
    owner.widget(element)?.downcast_ref::<FormField<T>>().cloned()
}

fn validate_field<T: Clone + 'static>(owner: &mut BuildOwner, element: ElementId) -> bool {
    let Some(widget) = field_widget::<T>(owner, element) else {
        return true;
    };
    if !widget.enabled {
        return true;
    }
    let handle = StateHandle::<FormFieldState<T>>::new(element);
    let Some((value, current)) = handle.read(owner, |s| (s.value.clone(), s.error.clone())) else {
        return true;
    };
    let error = widget.validator.as_ref().and_then(|v| v(value.as_ref()));
    let valid = error.is_none();
    if error != current {
        // Applied after the current build pass: see `defer_field_update`.
        defer_field_update(owner, move |cx| {
            handle.set_state(cx, |s| s.error = error);
        });
    }
    valid
}

/// Runs a change to field states after the current (or next) build pass.
///
/// Works around a `molt_widgets` build-scheduling bug: when a button press
/// marks itself and several same-depth fields dirty in one event, the
/// owner's dirty-list step-back can skip one field, which then stays
/// marked dirty without ever rebuilding. Marking the fields in a later
/// pass, where they are the only dirty elements at their depth, avoids it.
fn defer_field_update(owner: &mut BuildOwner, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
    owner.add_post_build_callback(f);
}

fn save_field<T: Clone + 'static>(owner: &mut BuildOwner, element: ElementId) {
    let Some(widget) = field_widget::<T>(owner, element) else {
        return;
    };
    let value = StateHandle::<FormFieldState<T>>::new(element)
        .read(owner, |s| s.value.clone())
        .flatten();
    if let Some(on_saved) = &widget.on_saved {
        on_saved(value.as_ref());
    }
}

fn reset_field<T: Clone + 'static>(owner: &mut BuildOwner, element: ElementId) {
    let Some(widget) = field_widget::<T>(owner, element) else {
        return;
    };
    defer_field_update(owner, move |cx| {
        StateHandle::<FormFieldState<T>>::new(element).set_state(cx, |s| {
            s.value.clone_from(&widget.initial_value);
            s.error = None;
            s.has_interacted = false;
        });
        if let Some(on_reset) = &widget.on_reset {
            on_reset(cx.owner_mut(), widget.initial_value.as_ref());
        }
    });
}

impl<T: Clone + 'static> StatefulWidget for FormField<T> {
    type State = FormFieldState<T>;

    fn create_state(&self) -> FormFieldState<T> {
        FormFieldState {
            value: self.initial_value.clone(),
            error: None,
            has_interacted: false,
            form: None,
        }
    }
}

impl<T: Clone + 'static> State<FormField<T>> for FormFieldState<T> {
    fn build(&mut self, widget: &FormField<T>, cx: &mut BuildCx<'_>) -> Widget {
        let scope = cx.depend_on::<FormScope>();
        self.form = scope.as_ref().map(|s| FormHandle { element: s.form });
        let form_validates = scope.as_ref().is_some_and(|s| match s.mode {
            AutovalidateMode::Disabled => false,
            AutovalidateMode::Always => true,
            AutovalidateMode::OnUserInteraction => s.has_interacted,
        });
        let field_validates = match widget.autovalidate_mode {
            AutovalidateMode::Disabled => false,
            AutovalidateMode::Always => true,
            AutovalidateMode::OnUserInteraction => self.has_interacted,
        };
        if widget.enabled && (form_validates || field_validates) {
            self.error = widget.validator.as_ref().and_then(|v| v(self.value.as_ref()));
        }
        let handle = FormFieldHandle::new(cx.element());
        let child = (widget.builder)(cx, self, handle);
        FieldMarker {
            ops: FieldOps {
                validate: validate_field::<T>,
                save: save_field::<T>,
                reset: reset_field::<T>,
            },
            child,
        }
        .into_widget()
    }
}
