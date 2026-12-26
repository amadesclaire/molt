//! Contexts handed to user code, and typed state handles.

use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::element::{ElementId, ElementKind};
use crate::error::BuildError;
use crate::owner::BuildOwner;
use crate::widget::{Erased, InheritedWidget, Widget};

/// The context of a running build, `init_state`, `did_change_dependencies`,
/// `create_render_object` or `update_render_object` call: Flutter's
/// `BuildContext`, bound to one element.
pub struct BuildCx<'a> {
    owner: &'a mut BuildOwner,
    element: ElementId,
}

impl<'a> BuildCx<'a> {
    pub(crate) fn new(owner: &'a mut BuildOwner, element: ElementId) -> Self {
        Self { owner, element }
    }

    /// The element being built.
    pub fn element(&self) -> ElementId {
        self.element
    }

    /// The widget configuring the element being built.
    pub fn widget(&self) -> Option<&Widget> {
        self.owner.elements.get(self.element).map(|n| &n.widget)
    }

    /// The owner, read only: the element tree, the render tree as of the
    /// last layout, services and focus. Reading is always safe during a
    /// build; changes go through handles and the other methods of this
    /// context, so the framework can track what they dirty.
    pub fn owner(&self) -> &BuildOwner {
        self.owner
    }

    /// A typed handle to this element's state, for use in callbacks. `S`
    /// must be the state type of this element's widget, or the handle is a
    /// harmless no-op.
    pub fn handle<S: 'static>(&self) -> StateHandle<S> {
        StateHandle::new(self.element)
    }

    /// The nearest ancestor inherited widget of type `T`, registering this
    /// element as a dependent: when that widget is replaced and
    /// [`update_should_notify`](InheritedWidget::update_should_notify) says
    /// so, this element rebuilds (and a state gets
    /// `did_change_dependencies` first). Like Flutter's
    /// `dependOnInheritedWidgetOfExactType`.
    pub fn depend_on<T: InheritedWidget>(&mut self) -> Option<Rc<T>> {
        let element = self.element;
        let Some(ancestor) = self.owner.inherited_ancestor(element, TypeId::of::<T>()) else {
            if let Some(node) = self.owner.elements.get_mut(element) {
                node.had_unsatisfied_dependencies = true;
            }
            return None;
        };
        if let Some(node) = self.owner.elements.get_mut(ancestor)
            && let ElementKind::Inherited { dependents } = &mut node.kind
        {
            dependents.insert(element);
        }
        if let Some(node) = self.owner.elements.get_mut(element) {
            node.dependencies.insert(ancestor);
        }
        self.owner.inherited_widget::<T>(ancestor)
    }

    /// The nearest ancestor inherited widget of type `T`, without
    /// registering a dependency. Like Flutter's
    /// `getInheritedWidgetOfExactType`.
    pub fn get_inherited<T: InheritedWidget>(&self) -> Option<Rc<T>> {
        let ancestor = self.owner.inherited_ancestor(self.element, TypeId::of::<T>())?;
        self.owner.inherited_widget::<T>(ancestor)
    }
}

impl fmt::Debug for BuildCx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuildCx")
            .field("element", &self.element)
            .finish_non_exhaustive()
    }
}

/// The context of an event callback, wrapping the owner.
///
/// Callbacks use it to change state through a [`StateHandle`]. The changes
/// take effect at the next [`BuildOwner::pump`].
pub struct EventCx<'a> {
    owner: &'a mut BuildOwner,
    element: Option<ElementId>,
}

impl<'a> EventCx<'a> {
    /// Wraps `owner` for a callback.
    pub fn new(owner: &'a mut BuildOwner) -> Self {
        Self { owner, element: None }
    }

    /// Wraps `owner` for a callback that belongs to `element`.
    pub fn for_element(owner: &'a mut BuildOwner, element: ElementId) -> Self {
        Self {
            owner,
            element: Some(element),
        }
    }

    /// The element whose callback is running, when the framework knows it:
    /// the `Listener`, `MouseRegion`, gesture detector or `Focus` widget
    /// that registered the callback. `None` for callbacks that belong to no
    /// single element (post-build callbacks, controller listeners, timers)
    /// and for contexts made with [`new`](Self::new).
    pub fn element(&self) -> Option<ElementId> {
        self.element
    }

    /// The owner.
    pub fn owner(&self) -> &BuildOwner {
        self.owner
    }

    /// The owner, mutably.
    pub fn owner_mut(&mut self) -> &mut BuildOwner {
        self.owner
    }
}

impl fmt::Debug for EventCx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventCx").finish_non_exhaustive()
    }
}

/// A callback taking no value, such as `on_tap`.
pub type Callback = Rc<dyn Fn(&mut EventCx<'_>)>;

/// A callback taking a value, such as `on_changed`.
pub type ValueCallback<T> = Rc<dyn Fn(&mut EventCx<'_>, T)>;

mod sealed {
    /// Proof of being inside this crate. Its field is private, so nobody else
    /// can call the hidden [`OwnerContext`](super::OwnerContext) methods.
    #[derive(Debug)]
    pub struct Token(pub(super) ());

    pub trait Sealed {}
}

/// Anything that gives access to the [`BuildOwner`]: the owner itself,
/// [`BuildCx`], [`EventCx`] and the
/// [`WidgetTester`](crate::testing::WidgetTester). Accepted by
/// [`StateHandle`]. Sealed.
pub trait OwnerContext: sealed::Sealed {
    #[doc(hidden)]
    fn __owner(&self, token: sealed::Token) -> &BuildOwner;
    #[doc(hidden)]
    fn __owner_mut(&mut self, token: sealed::Token) -> &mut BuildOwner;
}

pub(crate) fn owner_of(cx: &impl OwnerContext) -> &BuildOwner {
    cx.__owner(sealed::Token(()))
}

pub(crate) fn owner_of_mut(cx: &mut impl OwnerContext) -> &mut BuildOwner {
    cx.__owner_mut(sealed::Token(()))
}

impl sealed::Sealed for BuildOwner {}
impl OwnerContext for BuildOwner {
    fn __owner(&self, _: sealed::Token) -> &BuildOwner {
        self
    }
    fn __owner_mut(&mut self, _: sealed::Token) -> &mut BuildOwner {
        self
    }
}

impl sealed::Sealed for BuildCx<'_> {}
impl OwnerContext for BuildCx<'_> {
    fn __owner(&self, _: sealed::Token) -> &BuildOwner {
        self.owner
    }
    fn __owner_mut(&mut self, _: sealed::Token) -> &mut BuildOwner {
        self.owner
    }
}

impl sealed::Sealed for EventCx<'_> {}
impl OwnerContext for EventCx<'_> {
    fn __owner(&self, _: sealed::Token) -> &BuildOwner {
        self.owner
    }
    fn __owner_mut(&mut self, _: sealed::Token) -> &mut BuildOwner {
        self.owner
    }
}

impl sealed::Sealed for crate::testing::WidgetTester {}
impl OwnerContext for crate::testing::WidgetTester {
    fn __owner(&self, _: sealed::Token) -> &BuildOwner {
        self.owner()
    }
    fn __owner_mut(&mut self, _: sealed::Token) -> &mut BuildOwner {
        self.owner_mut()
    }
}

/// A typed, copyable handle to the state `S` of one stateful element.
///
/// Get one with [`BuildCx::handle`] and move it into callbacks. A handle
/// whose element is gone, or whose element holds a different state type, is
/// a harmless no-op.
pub struct StateHandle<S> {
    element: ElementId,
    marker: PhantomData<fn() -> S>,
}

impl<S> Clone for StateHandle<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S> Copy for StateHandle<S> {}

impl<S> PartialEq for StateHandle<S> {
    fn eq(&self, other: &Self) -> bool {
        self.element == other.element
    }
}

impl<S> Eq for StateHandle<S> {}

impl<S> std::hash::Hash for StateHandle<S> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.element.hash(state);
    }
}

impl<S> fmt::Debug for StateHandle<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("StateHandle").field(&self.element).finish()
    }
}

impl<S: 'static> StateHandle<S> {
    /// A handle to the state of `element`.
    pub fn new(element: ElementId) -> Self {
        Self {
            element,
            marker: PhantomData,
        }
    }

    /// The element whose state this handle points at.
    pub fn element(&self) -> ElementId {
        self.element
    }

    /// Runs `f` on the state and schedules the element to rebuild, like
    /// Flutter's `setState`. Returns whether `f` ran.
    ///
    /// Returns false, doing nothing, when the element is gone or holds a
    /// different state type. Calling it for an element while that element's
    /// own state is in use (inside its `build` or another state method) is
    /// ignored and recorded as [`BuildError::SetStateDuringBuild`]. On an
    /// element that was removed in the current build but not yet disposed,
    /// `f` runs but no rebuild is scheduled, as in Flutter.
    pub fn set_state(&self, cx: &mut impl OwnerContext, f: impl FnOnce(&mut S)) -> bool {
        let owner = owner_of_mut(cx);
        let Some(node) = owner.elements.get_mut(self.element) else {
            return false;
        };
        let ElementKind::Stateful { state, .. } = &mut node.kind else {
            return false;
        };
        let Some(state) = state else {
            owner.record(BuildError::SetStateDuringBuild(self.element));
            return false;
        };
        let Some(state) = state.as_any_mut().downcast_mut::<S>() else {
            return false;
        };
        f(state);
        owner.mark_needs_build(self.element);
        true
    }

    /// Runs `f` on the state and returns its result. `None` when the
    /// element is gone, holds a different state type, or its state is in
    /// use.
    pub fn read<R>(&self, cx: &impl OwnerContext, f: impl FnOnce(&S) -> R) -> Option<R> {
        let owner = owner_of(cx);
        let node = owner.elements.get(self.element)?;
        let ElementKind::Stateful {
            state: Some(state), ..
        } = &node.kind
        else {
            return None;
        };
        state.as_any().downcast_ref::<S>().map(f)
    }

    /// Whether the element exists and holds a state of type `S`.
    pub fn is_mounted(&self, cx: &impl OwnerContext) -> bool {
        self.read(cx, |_| ()).is_some()
    }
}

/// Reads the concrete inherited widget out of an element.
pub(crate) fn inherited_of<T: InheritedWidget>(widget: &Widget) -> Option<Rc<T>> {
    match widget.erased() {
        Erased::Inherited(inherited) => inherited.shared().downcast::<T>().ok(),
        _ => None,
    }
}
