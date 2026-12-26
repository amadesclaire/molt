//! Intents, actions and shortcuts: a port of Flutter's `actions.dart` and
//! `shortcuts.dart`, plus `FocusableActionDetector` and the default
//! keyboard wiring of `WidgetsApp`.
//!
//! Intents and actions are matched by the intent's `TypeId`.

use std::any::{Any, TypeId};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::BuildCx;
use crate::basic::SizedBox;
use crate::context::{Callback, EventCx, OwnerContext, ValueCallback, owner_of};
use crate::element::ElementId;
use crate::focus::{FocusHandle, KeyEventCallback};
use crate::focus_widgets::{Focus, FocusScope, FocusTraversalGroup};
use crate::keyboard::{HardwareKeyboard, KeyEvent, KeyEventKind, KeyEventResult, LogicalKey, Modifiers};
use crate::listener::{MouseCursor, MouseRegion};
use crate::owner::BuildOwner;
use crate::traversal::TraversalDirection;
use crate::widget::{IntoWidget, StatelessWidget, Widget};

/// An intent: what a key press or another trigger means, such as
/// "activate". Any `'static` type can be one. Flutter's `Intent`.
pub trait Intent: Any + fmt::Debug {}

/// Does the work for intents of type `I`. Flutter's `Action<I>`.
pub trait Action<I: Intent>: 'static {
    /// Performs the action.
    fn invoke(&self, cx: &mut EventCx<'_>, intent: &I);

    /// Whether the action can run now. A disabled action is passed over:
    /// [`Actions::invoke`] looks further up, and [`Shortcuts`] lets the key
    /// event go on to the next handler.
    fn is_enabled(&self, _intent: &I) -> bool {
        true
    }

    /// Whether a key event that triggered the action stops there
    /// ([`KeyEventResult::Handled`]) or skips the remaining handlers
    /// without being handled.
    fn consumes_key(&self, _intent: &I) -> bool {
        true
    }

    /// [`is_enabled`](Self::is_enabled) with the owner, for actions whose
    /// enablement depends on the app's state (Flutter's `isEnabled` reads
    /// whatever it likes). The framework calls this one; the default calls
    /// `is_enabled`. Override one of the two.
    fn is_enabled_in(&self, owner: &BuildOwner, intent: &I) -> bool {
        let _ = owner;
        self.is_enabled(intent)
    }
}

/// The closure of a [`CallbackAction`].
type InvokeFn<I> = dyn Fn(&mut EventCx<'_>, &I);

/// The enablement test of a [`CallbackAction`].
type EnabledFn<I> = dyn Fn(&BuildOwner, &I) -> bool;

/// An action that calls a closure. Flutter's `CallbackAction`.
pub struct CallbackAction<I> {
    on_invoke: Rc<InvokeFn<I>>,
    enabled: bool,
    enabled_when: Option<Rc<EnabledFn<I>>>,
    consumes_key: bool,
}

impl<I> Clone for CallbackAction<I> {
    fn clone(&self) -> Self {
        Self {
            on_invoke: Rc::clone(&self.on_invoke),
            enabled: self.enabled,
            enabled_when: self.enabled_when.clone(),
            consumes_key: self.consumes_key,
        }
    }
}

impl<I> fmt::Debug for CallbackAction<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallbackAction")
            .field("enabled", &self.enabled)
            .field("consumes_key", &self.consumes_key)
            .finish_non_exhaustive()
    }
}

impl<I: Intent> CallbackAction<I> {
    /// An enabled action that calls `f`.
    pub fn new(f: impl Fn(&mut EventCx<'_>, &I) + 'static) -> Self {
        Self {
            on_invoke: Rc::new(f),
            enabled: true,
            enabled_when: None,
            consumes_key: true,
        }
    }

    /// Sets whether the action is enabled.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Makes the action enabled only while `f` says so, asked each time
    /// the action is looked up (on top of [`enabled`](Self::enabled)).
    #[must_use]
    pub fn enabled_when(mut self, f: impl Fn(&BuildOwner, &I) -> bool + 'static) -> Self {
        self.enabled_when = Some(Rc::new(f));
        self
    }

    /// Sets whether triggering key events are consumed.
    pub fn consumes_key(mut self, consumes: bool) -> Self {
        self.consumes_key = consumes;
        self
    }
}

impl<I: Intent> Action<I> for CallbackAction<I> {
    fn invoke(&self, cx: &mut EventCx<'_>, intent: &I) {
        (self.on_invoke)(cx, intent);
    }

    fn is_enabled(&self, _intent: &I) -> bool {
        self.enabled
    }

    fn consumes_key(&self, _intent: &I) -> bool {
        self.consumes_key
    }

    fn is_enabled_in(&self, owner: &BuildOwner, intent: &I) -> bool {
        self.enabled && self.enabled_when.as_ref().is_none_or(|f| f(owner, intent))
    }
}

/// An action, type-erased over its intent type.
trait ErasedAction {
    fn invoke(&self, cx: &mut EventCx<'_>, intent: &dyn Any);
    fn is_enabled(&self, owner: &BuildOwner, intent: &dyn Any) -> bool;
    fn consumes_key(&self, intent: &dyn Any) -> bool;
}

struct Erase<I, A>(A, PhantomData<fn(I)>);

impl<I: Intent, A: Action<I>> ErasedAction for Erase<I, A> {
    fn invoke(&self, cx: &mut EventCx<'_>, intent: &dyn Any) {
        if let Some(intent) = intent.downcast_ref::<I>() {
            self.0.invoke(cx, intent);
        }
    }

    fn is_enabled(&self, owner: &BuildOwner, intent: &dyn Any) -> bool {
        intent
            .downcast_ref::<I>()
            .is_some_and(|i| self.0.is_enabled_in(owner, i))
    }

    fn consumes_key(&self, intent: &dyn Any) -> bool {
        intent.downcast_ref::<I>().is_none_or(|i| self.0.consumes_key(i))
    }
}

/// An action bound to its intent type, for [`Actions`].
#[derive(Clone)]
pub struct ActionBinding {
    intent: TypeId,
    action: Rc<dyn ErasedAction>,
}

impl fmt::Debug for ActionBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionBinding")
            .field("intent", &self.intent)
            .finish_non_exhaustive()
    }
}

impl ActionBinding {
    /// Binds `action` to intents of type `I`.
    pub fn new<I: Intent, A: Action<I>>(action: A) -> Self {
        Self {
            intent: TypeId::of::<I>(),
            action: Rc::new(Erase(action, PhantomData)),
        }
    }

    /// Binds a closure to intents of type `I`.
    pub fn callback<I: Intent>(f: impl Fn(&mut EventCx<'_>, &I) + 'static) -> Self {
        Self::new(CallbackAction::new(f))
    }
}

/// An intent, type-erased, as stored in [`Shortcuts`].
#[derive(Clone)]
pub struct AnyIntent {
    type_id: TypeId,
    value: Rc<dyn Any>,
    debug: Rc<dyn fmt::Debug>,
}

impl AnyIntent {
    /// Wraps `intent`.
    pub fn new<I: Intent + Clone>(intent: I) -> Self {
        let value = Rc::new(intent);
        Self {
            type_id: TypeId::of::<I>(),
            value: Rc::clone(&value) as Rc<dyn Any>,
            debug: value,
        }
    }

    /// The intent's type.
    pub fn intent_type(&self) -> TypeId {
        self.type_id
    }

    /// The intent, if it is an `I`.
    pub fn downcast_ref<I: Intent>(&self) -> Option<&I> {
        self.value.downcast_ref::<I>()
    }
}

impl fmt::Debug for AnyIntent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.debug.fmt(f)
    }
}

/// Makes actions available to its descendants. Flutter's `Actions`.
#[derive(Clone, Debug)]
pub struct Actions {
    actions: Vec<ActionBinding>,
    child: Widget,
}

impl Actions {
    /// No actions yet, around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            actions: Vec::new(),
            child: child.into_widget(),
        }
    }

    /// Adds `action` for intents of type `I`. A later binding for the same
    /// intent type replaces an earlier one.
    pub fn action<I: Intent>(mut self, action: impl Action<I>) -> Self {
        self.bind(ActionBinding::new(action));
        self
    }

    /// Adds a closure for intents of type `I`.
    pub fn on<I: Intent>(self, f: impl Fn(&mut EventCx<'_>, &I) + 'static) -> Self {
        self.action(CallbackAction::new(f))
    }

    /// Adds a binding.
    pub fn bind(&mut self, binding: ActionBinding) {
        self.actions.retain(|b| b.intent != binding.intent);
        self.actions.push(binding);
    }

    fn find(&self, intent: TypeId) -> Option<&ActionBinding> {
        self.actions.iter().find(|b| b.intent == intent)
    }

    /// The nearest action for `intent` at or above `element`, enabled or
    /// not. Flutter's `Actions.maybeFind`.
    fn maybe_find(owner: &BuildOwner, element: ElementId, intent: TypeId) -> Option<Rc<dyn ErasedAction>> {
        let mut current = Some(element);
        while let Some(e) = current {
            if let Some(actions) = owner.widget(e).and_then(|w| w.downcast_ref::<Actions>())
                && let Some(binding) = actions.find(intent)
            {
                return Some(Rc::clone(&binding.action));
            }
            current = owner.parent(e);
        }
        None
    }

    /// Invokes the nearest enabled action for `intent` at or above
    /// `element`, passing over disabled ones. Flutter's `Actions.invoke`.
    /// Returns whether an action ran.
    pub fn invoke<I: Intent>(cx: &mut EventCx<'_>, element: ElementId, intent: &I) -> bool {
        let found = {
            let owner = cx.owner();
            let mut current = Some(element);
            let mut found = None;
            while let Some(e) = current {
                if let Some(actions) = owner.widget(e).and_then(|w| w.downcast_ref::<Actions>())
                    && let Some(binding) = actions.find(TypeId::of::<I>())
                    && binding.action.is_enabled(owner, intent)
                {
                    found = Some(Rc::clone(&binding.action));
                    break;
                }
                current = owner.parent(e);
            }
            found
        };
        match found {
            Some(action) => {
                action.invoke(cx, intent);
                true
            }
            None => false,
        }
    }

    /// Invokes the action for `intent` from the primary focus, as a
    /// shortcut would. Returns whether an enabled action ran.
    pub fn invoke_from_focus<I: Intent>(cx: &mut EventCx<'_>, intent: &I) -> bool {
        let Some(element) = primary_focus_element(cx.owner()) else {
            return false;
        };
        Self::invoke(cx, element, intent)
    }

    /// Whether an enabled action for `intent` is reachable from `element`.
    pub fn is_enabled<I: Intent>(cx: &impl OwnerContext, element: ElementId, intent: &I) -> bool {
        let owner = owner_of(cx);
        Self::maybe_find(owner, element, TypeId::of::<I>()).is_some_and(|a| a.is_enabled(owner, intent))
    }
}

impl StatelessWidget for Actions {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.child.clone()
    }
}

/// The element of the primary focus node's widget.
fn primary_focus_element(owner: &BuildOwner) -> Option<ElementId> {
    let primary = owner.focus.primary?;
    owner.focus.data(primary)?.element
}

/// Decides whether a key event triggers a shortcut. Flutter's
/// `ShortcutActivator`.
pub trait ShortcutActivator: fmt::Debug + 'static {
    /// Whether `event`, with the keys in `keyboard` held, triggers the
    /// shortcut.
    fn accepts(&self, event: &KeyEvent, keyboard: &HardwareKeyboard) -> bool;
}

/// One key with exactly the given modifiers held. Flutter's
/// `SingleActivator`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SingleActivator {
    /// The key.
    pub trigger: LogicalKey,
    /// The modifiers that must be held (and no others among shift,
    /// control, alt and meta).
    pub modifiers: Modifiers,
    /// Whether key repeats trigger it too.
    pub include_repeats: bool,
}

impl SingleActivator {
    /// `trigger` with no modifiers.
    pub fn new(trigger: LogicalKey) -> Self {
        Self {
            trigger,
            modifiers: Modifiers::NONE,
            include_repeats: true,
        }
    }

    /// Requires `modifiers`.
    pub fn with_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    /// Requires shift.
    pub fn shift(self) -> Self {
        let m = self.modifiers | Modifiers::SHIFT;
        self.with_modifiers(m)
    }

    /// Requires control.
    pub fn control(self) -> Self {
        let m = self.modifiers | Modifiers::CONTROL;
        self.with_modifiers(m)
    }

    /// Requires alt.
    pub fn alt(self) -> Self {
        let m = self.modifiers | Modifiers::ALT;
        self.with_modifiers(m)
    }

    /// Requires meta.
    pub fn meta(self) -> Self {
        let m = self.modifiers | Modifiers::META;
        self.with_modifiers(m)
    }

    /// Sets whether repeats trigger it.
    pub fn include_repeats(mut self, include: bool) -> Self {
        self.include_repeats = include;
        self
    }
}

fn held_modifiers(event: &KeyEvent, keyboard: &HardwareKeyboard) -> Modifiers {
    event.modifiers | keyboard.modifiers()
}

fn is_press(event: &KeyEvent, include_repeats: bool) -> bool {
    event.kind == KeyEventKind::Down || (include_repeats && event.kind == KeyEventKind::Repeat)
}

impl ShortcutActivator for SingleActivator {
    fn accepts(&self, event: &KeyEvent, keyboard: &HardwareKeyboard) -> bool {
        is_press(event, self.include_repeats)
            && event.logical == self.trigger
            && held_modifiers(event, keyboard) == self.modifiers
    }
}

/// A typed character, whatever key produced it, with the given control,
/// alt and meta state (shift is ignored, since it is part of the
/// character). Flutter's `CharacterActivator`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterActivator {
    /// The character.
    pub character: String,
    /// Control, alt and meta modifiers that must be held.
    pub modifiers: Modifiers,
    /// Whether key repeats trigger it too.
    pub include_repeats: bool,
}

impl CharacterActivator {
    /// `character` with no control, alt or meta.
    pub fn new(character: impl Into<String>) -> Self {
        Self {
            character: character.into(),
            modifiers: Modifiers::NONE,
            include_repeats: true,
        }
    }

    /// Requires `modifiers` (shift is ignored).
    pub fn with_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }
}

impl ShortcutActivator for CharacterActivator {
    fn accepts(&self, event: &KeyEvent, keyboard: &HardwareKeyboard) -> bool {
        let held = held_modifiers(event, keyboard);
        let strip = |m: Modifiers| Modifiers(m.0 & !Modifiers::SHIFT.0);
        is_press(event, self.include_repeats)
            && event.text.as_deref() == Some(self.character.as_str())
            && strip(held) == strip(self.modifiers)
    }
}

type ShortcutMap = Vec<(Rc<dyn ShortcutActivator>, AnyIntent)>;

/// Maps key combinations to intents, and invokes the action for a
/// matched intent from the primary focus. Flutter's `Shortcuts` with the
/// default `ShortcutManager`.
///
/// The nearest action for the intent decides: when it is disabled, or
/// there is none, the key event goes on to the next handler up.
#[derive(Clone)]
#[allow(clippy::struct_field_names)] // Flutter's name.
pub struct Shortcuts {
    shortcuts: Rc<ShortcutMap>,
    debug_label: Option<String>,
    child: Widget,
}

impl fmt::Debug for Shortcuts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shortcuts")
            .field("shortcuts", &self.shortcuts.len())
            .field("debug_label", &self.debug_label)
            .finish_non_exhaustive()
    }
}

impl Shortcuts {
    /// No shortcuts yet, around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            shortcuts: Rc::new(Vec::new()),
            debug_label: None,
            child: child.into_widget(),
        }
    }

    /// Adds a shortcut. Earlier shortcuts win when several match.
    pub fn bind<I: Intent + Clone>(mut self, activator: impl ShortcutActivator, intent: I) -> Self {
        Rc::make_mut(&mut self.shortcuts).push((Rc::new(activator), AnyIntent::new(intent)));
        self
    }

    /// A label for debugging.
    pub fn debug_label(mut self, label: impl Into<String>) -> Self {
        self.debug_label = Some(label.into());
        self
    }

    fn handler(shortcuts: Rc<ShortcutMap>) -> KeyEventCallback {
        Rc::new(
            move |cx: &mut EventCx<'_>, _node: FocusHandle, event: &KeyEvent| {
                let owner = cx.owner();
                let keyboard = owner.hardware_keyboard();
                let Some((_, intent)) = shortcuts.iter().find(|(a, _)| a.accepts(event, keyboard)) else {
                    return KeyEventResult::Ignored;
                };
                let Some(element) = primary_focus_element(owner) else {
                    return KeyEventResult::Ignored;
                };
                let Some(action) = Actions::maybe_find(owner, element, intent.type_id) else {
                    return KeyEventResult::Ignored;
                };
                let value: &dyn Any = &*intent.value;
                if !action.is_enabled(owner, value) {
                    return KeyEventResult::Ignored;
                }
                action.invoke(cx, value);
                if action.consumes_key(value) {
                    KeyEventResult::Handled
                } else {
                    KeyEventResult::SkipRemainingHandlers
                }
            },
        )
    }
}

impl StatelessWidget for Shortcuts {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut focus = Focus::new(self.child.clone())
            .can_request_focus(false)
            .skip_traversal(true);
        focus.debug_label = Some(self.debug_label.clone().unwrap_or_else(|| "Shortcuts".to_owned()));
        focus.on_key_event = Some(Self::handler(Rc::clone(&self.shortcuts)));
        focus.into_widget()
    }
}

/// Maps key combinations straight to callbacks, without intents. Every
/// matching binding runs. Flutter's `CallbackShortcuts`.
#[derive(Clone)]
pub struct CallbackShortcuts {
    bindings: Rc<Vec<(Rc<dyn ShortcutActivator>, Callback)>>,
    child: Widget,
}

impl fmt::Debug for CallbackShortcuts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallbackShortcuts")
            .field("bindings", &self.bindings.len())
            .finish_non_exhaustive()
    }
}

impl CallbackShortcuts {
    /// No bindings yet, around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            bindings: Rc::new(Vec::new()),
            child: child.into_widget(),
        }
    }

    /// Adds a binding.
    pub fn bind(mut self, activator: impl ShortcutActivator, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        Rc::make_mut(&mut self.bindings).push((Rc::new(activator), Rc::new(f)));
        self
    }
}

impl StatelessWidget for CallbackShortcuts {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let bindings = Rc::clone(&self.bindings);
        Focus::new(self.child.clone())
            .can_request_focus(false)
            .skip_traversal(true)
            .debug_label("CallbackShortcuts")
            .on_key_event(move |cx, _node, event| {
                let keyboard = cx.owner().hardware_keyboard().clone();
                let mut result = KeyEventResult::Ignored;
                for (activator, callback) in bindings.iter() {
                    if activator.accepts(event, &keyboard) {
                        callback(cx);
                        result = KeyEventResult::Handled;
                    }
                }
                result
            })
            .into_widget()
    }
}

// ---------------------------------------------------------------------------
// Default intents and actions.

/// Activates the focused control (Enter, Space). Flutter's
/// `ActivateIntent`. No default action: controls provide one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActivateIntent;
impl Intent for ActivateIntent {}

/// Dismisses the focused thing (Escape). Flutter's `DismissIntent`. No
/// default action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DismissIntent;
impl Intent for DismissIntent {}

/// Moves focus to the next node (Tab). Flutter's `NextFocusIntent`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NextFocusIntent;
impl Intent for NextFocusIntent {}

/// Moves focus to the previous node (Shift+Tab). Flutter's
/// `PreviousFocusIntent`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreviousFocusIntent;
impl Intent for PreviousFocusIntent {}

/// Moves focus in a direction (arrow keys). Flutter's
/// `DirectionalFocusIntent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectionalFocusIntent {
    /// Where to move.
    pub direction: TraversalDirection,
}
impl Intent for DirectionalFocusIntent {}

/// Asks for primary focus for a node. Flutter's `RequestFocusIntent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestFocusIntent {
    /// The node.
    pub node: FocusHandle,
}
impl Intent for RequestFocusIntent {}

/// Does nothing but consume the key. Flutter's `DoNothingIntent`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoNothingIntent;
impl Intent for DoNothingIntent {}

/// The direction of a [`ScrollIntent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollIncrementType {
    /// A line.
    Line,
    /// A page.
    Page,
}

/// Scrolls the focused scrollable (Page Up, Page Down). Flutter's
/// `ScrollIntent`. No default action yet: scrollables provide one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollIntent {
    /// Toward which edge content moves into view.
    pub direction: TraversalDirection,
    /// How far.
    pub kind: ScrollIncrementType,
}
impl Intent for ScrollIntent {}

fn on_primary(cx: &mut EventCx<'_>, f: impl FnOnce(&mut EventCx<'_>, FocusHandle)) {
    if let Some(primary) = cx.primary_focus() {
        f(cx, primary);
    }
}

/// Flutter's `WidgetsApp.defaultShortcuts` (the non-Apple set).
fn default_shortcuts<M>(child: impl IntoWidget<M>) -> Shortcuts {
    use TraversalDirection as D;
    Shortcuts::new(child)
        .debug_label("Default Shortcuts")
        .bind(SingleActivator::new(LogicalKey::Space), ActivateIntent)
        .bind(SingleActivator::new(LogicalKey::Enter), ActivateIntent)
        .bind(SingleActivator::new(LogicalKey::NumpadEnter), ActivateIntent)
        .bind(SingleActivator::new(LogicalKey::Escape), DismissIntent)
        .bind(SingleActivator::new(LogicalKey::Tab), NextFocusIntent)
        .bind(SingleActivator::new(LogicalKey::Tab).shift(), PreviousFocusIntent)
        .bind(
            SingleActivator::new(LogicalKey::ArrowLeft),
            DirectionalFocusIntent { direction: D::Left },
        )
        .bind(
            SingleActivator::new(LogicalKey::ArrowRight),
            DirectionalFocusIntent { direction: D::Right },
        )
        .bind(
            SingleActivator::new(LogicalKey::ArrowDown),
            DirectionalFocusIntent { direction: D::Down },
        )
        .bind(
            SingleActivator::new(LogicalKey::ArrowUp),
            DirectionalFocusIntent { direction: D::Up },
        )
        .bind(
            SingleActivator::new(LogicalKey::PageUp),
            ScrollIntent {
                direction: D::Up,
                kind: ScrollIncrementType::Page,
            },
        )
        .bind(
            SingleActivator::new(LogicalKey::PageDown),
            ScrollIntent {
                direction: D::Down,
                kind: ScrollIncrementType::Page,
            },
        )
}

/// Flutter's `WidgetsApp.defaultActions` that this crate can perform.
fn default_actions<M>(child: impl IntoWidget<M>) -> Actions {
    Actions::new(child)
        .on::<DoNothingIntent>(|_, _| {})
        .on::<RequestFocusIntent>(|cx, intent| intent.node.request_focus(cx))
        .on::<NextFocusIntent>(|cx, _| {
            on_primary(cx, |cx, p| {
                p.next_focus(cx);
            });
        })
        .on::<PreviousFocusIntent>(|cx, _| {
            on_primary(cx, |cx, p| {
                p.previous_focus(cx);
            });
        })
        .on::<DirectionalFocusIntent>(|cx, intent| {
            let direction = intent.direction;
            on_primary(cx, |cx, p| {
                p.focus_in_direction(cx, direction);
            });
        })
}

/// The keyboard wiring of Flutter's `WidgetsApp`: the default shortcuts
/// (Enter/Space activate, Escape dismisses, Tab/Shift+Tab and the arrows
/// move focus, Page Up/Down scroll), the default actions, a reading-order
/// traversal group and an autofocused scope for the app's content, so
/// key events have somewhere to start. Put it near the root; nothing
/// installs it for you.
#[derive(Clone, Debug)]
pub struct DefaultKeyboardActions {
    child: Widget,
}

impl DefaultKeyboardActions {
    /// The wiring around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
        }
    }
}

impl StatelessWidget for DefaultKeyboardActions {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let content = FocusScope::new(FocusTraversalGroup::new(self.child.clone()))
            .autofocus(true)
            .debug_label("App Scope");
        default_shortcuts(default_actions(content)).into_widget()
    }
}

/// Focus, hover, shortcuts and actions for a custom control in one
/// widget. Flutter's `FocusableActionDetector`, without focus highlight
/// mode tracking.
#[derive(Clone)]
pub struct FocusableActionDetector {
    enabled: bool,
    focus_node: Option<FocusHandle>,
    autofocus: bool,
    actions: Vec<ActionBinding>,
    shortcuts: Shortcuts,
    on_focus_change: Option<ValueCallback<bool>>,
    on_show_hover_highlight: Option<ValueCallback<bool>>,
    cursor: MouseCursor,
    child: Widget,
}

impl fmt::Debug for FocusableActionDetector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FocusableActionDetector")
            .field("enabled", &self.enabled)
            .field("autofocus", &self.autofocus)
            .finish_non_exhaustive()
    }
}

impl FocusableActionDetector {
    /// An enabled detector around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            enabled: true,
            focus_node: None,
            autofocus: false,
            actions: Vec::new(),
            shortcuts: Shortcuts::new(SizedBox::shrink()),
            on_focus_change: None,
            on_show_hover_highlight: None,
            cursor: MouseCursor::Defer,
            child: child.into_widget(),
        }
    }

    /// Whether the control can be focused and hovered.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Uses `node` for focus.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Requests focus when first built.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Adds an action.
    pub fn action<I: Intent>(mut self, action: impl Action<I>) -> Self {
        self.actions.push(ActionBinding::new(action));
        self
    }

    /// Adds a closure action.
    pub fn on<I: Intent>(self, f: impl Fn(&mut EventCx<'_>, &I) + 'static) -> Self {
        self.action(CallbackAction::new(f))
    }

    /// Adds a shortcut.
    pub fn shortcut<I: Intent + Clone>(mut self, activator: impl ShortcutActivator, intent: I) -> Self {
        self.shortcuts = self.shortcuts.bind(activator, intent);
        self
    }

    /// Called when focus changes.
    pub fn on_focus_change(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_focus_change = Some(Rc::new(f));
        self
    }

    /// Called when the mouse enters (true) or leaves (false) an enabled
    /// detector.
    pub fn on_show_hover_highlight(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_show_hover_highlight = Some(Rc::new(f));
        self
    }

    /// The cursor over the control.
    pub fn cursor(mut self, cursor: MouseCursor) -> Self {
        self.cursor = cursor;
        self
    }
}

impl StatelessWidget for FocusableActionDetector {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut focus = Focus::new(self.child.clone())
            .can_request_focus(self.enabled)
            .autofocus(self.autofocus);
        if let Some(node) = self.focus_node {
            focus = focus.focus_node(node);
        }
        focus.on_focus_change.clone_from(&self.on_focus_change);
        let mut region = MouseRegion::new().cursor(self.cursor).child(focus);
        if let Some(hover) = &self.on_show_hover_highlight {
            let (enter, exit) = (Rc::clone(hover), Rc::clone(hover));
            let enabled = self.enabled;
            region = region
                .on_enter(move |cx, _| {
                    if enabled {
                        enter(cx, true);
                    }
                })
                .on_exit(move |cx, _| {
                    if enabled {
                        exit(cx, false);
                    }
                });
        }
        let mut shortcuts = self.shortcuts.clone();
        shortcuts.child = region.into_widget();
        let mut actions = Actions::new(shortcuts);
        for binding in &self.actions {
            actions.bind(binding.clone());
        }
        actions.into_widget()
    }
}
