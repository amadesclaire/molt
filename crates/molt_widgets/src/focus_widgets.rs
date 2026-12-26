//! Focus widgets: Flutter's `Focus`, `FocusScope` and
//! `FocusTraversalGroup`.

use std::fmt;
use std::rc::Rc;

use crate::context::{BuildCx, EventCx, ValueCallback, owner_of_mut};
use crate::focus::{FocusHandle, FocusId, KeyEventCallback};
use crate::keyboard::{KeyEvent, KeyEventResult};
use crate::traversal::TraversalPolicy;
use crate::widget::{InheritedWidget, IntoWidget, State, StatefulWidget, Widget};

/// Makes a focus node part of the focus tree, under the node of the
/// nearest enclosing `Focus` (or the root scope), and reports key events
/// and focus changes for it. Flutter's `Focus`.
///
/// The widget creates its own node unless given one with
/// [`focus_node`](Self::focus_node). Settings left unset keep the node's
/// own values for a given node, and Flutter's defaults for an own node.
#[derive(Clone)]
#[allow(clippy::struct_field_names)] // Flutter's names.
pub struct Focus {
    pub(crate) focus_node: Option<FocusHandle>,
    pub(crate) autofocus: bool,
    pub(crate) on_key_event: Option<KeyEventCallback>,
    pub(crate) on_focus_change: Option<ValueCallback<bool>>,
    pub(crate) can_request_focus: Option<bool>,
    pub(crate) skip_traversal: Option<bool>,
    pub(crate) descendants_are_focusable: Option<bool>,
    pub(crate) descendants_are_traversable: Option<bool>,
    pub(crate) debug_label: Option<String>,
    pub(crate) scope: bool,
    pub(crate) policy: Option<TraversalPolicy>,
    pub(crate) traversal_edge_behavior: Option<crate::traversal::TraversalEdgeBehavior>,
    pub(crate) child: Widget,
}

impl fmt::Debug for Focus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Focus")
            .field("focus_node", &self.focus_node)
            .field("autofocus", &self.autofocus)
            .field("scope", &self.scope)
            .field("debug_label", &self.debug_label)
            .finish_non_exhaustive()
    }
}

impl Focus {
    /// A focus widget around `child` with its own node.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            focus_node: None,
            autofocus: false,
            on_key_event: None,
            on_focus_change: None,
            can_request_focus: None,
            skip_traversal: None,
            descendants_are_focusable: None,
            descendants_are_traversable: None,
            debug_label: None,
            scope: false,
            policy: None,
            traversal_edge_behavior: None,
            child: child.into_widget(),
        }
    }

    /// Replaces the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = child.into_widget();
        self
    }

    /// Uses `node` instead of a node of its own.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Requests focus when first built if nothing in its scope is focused
    /// yet.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Handles key events while this node or a descendant has focus.
    pub fn on_key_event(
        mut self,
        f: impl Fn(&mut EventCx<'_>, FocusHandle, &KeyEvent) -> KeyEventResult + 'static,
    ) -> Self {
        self.on_key_event = Some(Rc::new(f));
        self
    }

    /// Called with the new value when this node gains or loses focus
    /// (including focus of a descendant).
    pub fn on_focus_change(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_focus_change = Some(Rc::new(f));
        self
    }

    /// Whether the node may be focused.
    pub fn can_request_focus(mut self, value: bool) -> Self {
        self.can_request_focus = Some(value);
        self
    }

    /// Whether traversal skips the node.
    pub fn skip_traversal(mut self, value: bool) -> Self {
        self.skip_traversal = Some(value);
        self
    }

    /// Whether the node's descendants may be focused.
    pub fn descendants_are_focusable(mut self, value: bool) -> Self {
        self.descendants_are_focusable = Some(value);
        self
    }

    /// Whether traversal may reach the node's descendants.
    pub fn descendants_are_traversable(mut self, value: bool) -> Self {
        self.descendants_are_traversable = Some(value);
        self
    }

    /// For a scope ([`FocusScope::new`]): what next/previous traversal does
    /// past its last or first member. Scopes default to
    /// [`TraversalEdgeBehavior::ClosedLoop`]; the scopes of modal routes
    /// always use it, which keeps Tab inside a dialog. Ignored for plain
    /// focus nodes.
    ///
    /// [`TraversalEdgeBehavior::ClosedLoop`]: crate::TraversalEdgeBehavior::ClosedLoop
    pub fn traversal_edge_behavior(mut self, behavior: crate::traversal::TraversalEdgeBehavior) -> Self {
        self.traversal_edge_behavior = Some(behavior);
        self
    }

    /// A label for debugging.
    pub fn debug_label(mut self, label: impl Into<String>) -> Self {
        self.debug_label = Some(label.into());
        self
    }

    /// The nearest enclosing focus node, registering a dependency: the
    /// caller rebuilds when that node's focus changes. Flutter's
    /// `Focus.maybeOf`.
    pub fn maybe_of(cx: &mut BuildCx<'_>) -> Option<FocusHandle> {
        cx.depend_on::<FocusMarker>().map(|m| m.node)
    }

    /// Whether the nearest enclosing focus node has focus, registering a
    /// dependency. Like `Focus.of(context).hasFocus`.
    pub fn has_focus_of(cx: &mut BuildCx<'_>) -> bool {
        cx.depend_on::<FocusMarker>().is_some_and(|m| m.has_focus)
    }

    /// Whether the nearest enclosing focus node has primary focus,
    /// registering a dependency.
    pub fn has_primary_focus_of(cx: &mut BuildCx<'_>) -> bool {
        cx.depend_on::<FocusMarker>().is_some_and(|m| m.has_primary)
    }
}

/// The state of a [`Focus`].
#[derive(Debug, Default)]
pub struct FocusState {
    own: Option<FocusId>,
    attached: Option<FocusId>,
    did_autofocus: bool,
}

impl FocusState {
    /// The node the widget attaches.
    pub fn node(&self) -> Option<FocusHandle> {
        self.attached.map(FocusHandle)
    }
}

impl StatefulWidget for Focus {
    type State = FocusState;

    fn create_state(&self) -> FocusState {
        FocusState::default()
    }
}

impl State<Focus> for FocusState {
    fn build(&mut self, widget: &Focus, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        let parent = cx.get_inherited::<FocusMarker>().map(|m| m.node.0);
        let owner = owner_of_mut(cx);
        let focus = &mut owner.focus;
        let parent = parent.unwrap_or(focus.root);
        let own = widget.focus_node.is_none();
        let node = match widget.focus_node {
            Some(handle) => handle.0,
            None => *self
                .own
                .get_or_insert_with(|| focus.create(Some(element), widget.scope)),
        };
        if self.attached != Some(node) {
            // The widget switched nodes: Flutter detaches the old
            // attachment in `didUpdateWidget`.
            if let Some(old) = self.attached
                && focus.data(old).is_some_and(|d| d.element == Some(element))
            {
                focus.detach(old);
                if let Some(data) = focus.data_mut(old) {
                    data.element = None;
                }
            }
            self.attached = Some(node);
            self.did_autofocus = false;
        }
        let pick = |value: Option<bool>, default: bool| {
            if own {
                Some(value.unwrap_or(default))
            } else {
                value
            }
        };
        if let Some(value) = pick(widget.can_request_focus, true) {
            focus.set_can_request_focus(node, value);
        }
        if let Some(value) = pick(widget.descendants_are_focusable, true) {
            focus.set_descendants_are_focusable(node, value);
        }
        if let Some(data) = focus.data_mut(node) {
            data.element = Some(element);
            if let Some(value) = pick(widget.skip_traversal, false) {
                data.skip_traversal = value;
            }
            if let Some(value) = pick(widget.descendants_are_traversable, true) {
                data.descendants_are_traversable = value;
            }
            if widget.debug_label.is_some() || own {
                data.debug_label.clone_from(&widget.debug_label);
            }
            if widget.on_key_event.is_some() || own {
                data.on_key_event.clone_from(&widget.on_key_event);
            }
            data.on_focus_change.clone_from(&widget.on_focus_change);
            if widget.policy.is_some() || own {
                data.policy = widget.policy;
            }
            if let Some(behavior) = widget.traversal_edge_behavior {
                data.traversal_edge_behavior = behavior;
            }
        }
        focus.reparent(node, parent);
        if widget.autofocus && !self.did_autofocus {
            let scope = focus.enclosing_scope(node).unwrap_or(focus.root);
            focus.add_autofocus(scope, node);
            self.did_autofocus = true;
        }
        let has_focus = focus.has_focus(node);
        let has_primary = focus.primary == Some(node);
        FocusMarker {
            node: FocusHandle(node),
            has_focus,
            has_primary,
            child: widget.child.clone(),
        }
        .into_widget()
    }
}

/// Publishes the node of a [`Focus`] to its descendants: Flutter's
/// `_FocusInheritedScope`.
#[derive(Clone, Debug)]
pub(crate) struct FocusMarker {
    pub(crate) node: FocusHandle,
    pub(crate) has_focus: bool,
    pub(crate) has_primary: bool,
    pub(crate) child: Widget,
}

impl InheritedWidget for FocusMarker {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.node != old.node || self.has_focus != old.has_focus || self.has_primary != old.has_primary
    }
}

/// A [`Focus`] whose node is a scope: it remembers which of its
/// descendants was focused last and gives focus back to it. Flutter's
/// `FocusScope`; [`FocusScope::new`] returns the configured `Focus`.
#[derive(Clone, Copy, Debug)]
pub struct FocusScope;

impl FocusScope {
    /// A focus scope around `child` with its own scope node. Give it a
    /// node made with
    /// [`BuildCx::create_focus_scope_node`](crate::BuildCx::create_focus_scope_node)
    /// through [`Focus::focus_node`] to control it.
    #[allow(clippy::new_ret_no_self)]
    pub fn new<M>(child: impl IntoWidget<M>) -> Focus {
        let mut focus = Focus::new(child);
        focus.scope = true;
        focus
    }
}

/// Groups its descendants for focus traversal: they are sorted with
/// `policy` among themselves and visited together. Flutter's
/// `FocusTraversalGroup`, built as a [`Focus`] that cannot be focused and
/// is skipped by traversal.
#[derive(Clone, Copy, Debug)]
pub struct FocusTraversalGroup;

impl FocusTraversalGroup {
    /// A reading-order group around `child`.
    #[allow(clippy::new_ret_no_self)]
    pub fn new<M>(child: impl IntoWidget<M>) -> Focus {
        Self::with_policy(TraversalPolicy::ReadingOrder, child)
    }

    /// A group around `child` with `policy`.
    pub fn with_policy<M>(policy: TraversalPolicy, child: impl IntoWidget<M>) -> Focus {
        let mut focus = Focus::new(child)
            .can_request_focus(false)
            .skip_traversal(true)
            .debug_label("FocusTraversalGroup");
        focus.policy = Some(policy);
        focus
    }
}
