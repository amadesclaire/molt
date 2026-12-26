//! Keyboard focus: a port of Flutter's `FocusManager`, `FocusNode` and
//! `FocusScopeNode` (`focus_manager.dart`).
//!
//! Focus nodes live in a [`Tree`] owned by the [`BuildOwner`], keyed by
//! [`FocusId`]. Widgets and callbacks hold copyable [`FocusHandle`]s. The
//! tree mirrors the nesting of [`Focus`](crate::Focus) widgets: each one
//! attaches its node under the node of the nearest enclosing `Focus` (or
//! the root scope) every time it builds, as Flutter's `FocusAttachment`
//! does.
//!
//! As in Flutter, focus requests are not applied at once: they mark the
//! next focus, and the change (with its notifications) is applied after the
//! current input event, after a build scope, or at the next frame.

use std::rc::Rc;

use molt_core::Rect;
use molt_core::tree::Tree;

use crate::context::{EventCx, OwnerContext, ValueCallback, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::keyboard::{HardwareKeyboard, KeyEvent, KeyEventResult};
use crate::owner::BuildOwner;
use crate::traversal::{TraversalDirection, TraversalPolicy};

molt_core::slotmap::new_key_type! {
    /// Handle to a focus node in a [`BuildOwner`]'s focus tree.
    pub struct FocusId;
}

/// A key handler of a focus node: Flutter's `FocusOnKeyEventCallback`.
/// Gets the node it is installed on.
pub type KeyEventCallback = Rc<dyn Fn(&mut EventCx<'_>, FocusHandle, &KeyEvent) -> KeyEventResult>;

/// Where focus goes when a node is unfocused. Flutter's
/// `UnfocusDisposition`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UnfocusDisposition {
    /// Focus the nearest focusable enclosing scope itself, clearing its
    /// focus history so that "next" starts over.
    #[default]
    Scope,
    /// Focus the most recently focused child of the nearest focusable
    /// enclosing scope, or the scope itself if it has none.
    PreviouslyFocusedChild,
}

/// One focus node.
#[allow(clippy::struct_excessive_bools)] // Flutter's node properties.
pub(crate) struct FocusNodeData {
    pub(crate) debug_label: Option<String>,
    /// The element of the [`Focus`](crate::Focus) widget it is attached
    /// by: its rectangle and its place for action lookup.
    pub(crate) element: Option<ElementId>,
    /// The element that created the node; the node is dropped when it
    /// unmounts.
    pub(crate) creator: Option<ElementId>,
    pub(crate) is_scope: bool,
    pub(crate) can_request_focus: bool,
    pub(crate) skip_traversal: bool,
    pub(crate) descendants_are_focusable: bool,
    pub(crate) descendants_are_traversable: bool,
    /// For scopes: the focus history, most recent last. Flutter's
    /// `_focusedChildren`.
    pub(crate) focused_children: Vec<FocusId>,
    /// For traversal groups: the policy of the group.
    pub(crate) policy: Option<TraversalPolicy>,
    pub(crate) on_key_event: Option<KeyEventCallback>,
    pub(crate) on_focus_change: Option<ValueCallback<bool>>,
    /// The focus state last reported to the node's widget.
    pub(crate) notified_focus: bool,
    pub(crate) notified_primary: bool,
    /// Flutter's `_requestFocusWhenReparented`.
    pub(crate) request_when_reparented: bool,
    /// For scopes: what next/previous traversal does at the first or last
    /// member. Flutter's `FocusScopeNode.traversalEdgeBehavior`.
    pub(crate) traversal_edge_behavior: crate::traversal::TraversalEdgeBehavior,
}

impl FocusNodeData {
    fn new(creator: Option<ElementId>, is_scope: bool) -> Self {
        Self {
            debug_label: None,
            element: None,
            creator,
            is_scope,
            can_request_focus: true,
            skip_traversal: false,
            descendants_are_focusable: true,
            descendants_are_traversable: true,
            focused_children: Vec::new(),
            policy: None,
            on_key_event: None,
            on_focus_change: None,
            notified_focus: false,
            notified_primary: false,
            request_when_reparented: false,
            traversal_edge_behavior: crate::traversal::TraversalEdgeBehavior::ClosedLoop,
        }
    }
}

/// A notification to deliver after a focus change.
pub(crate) struct FocusNotification {
    element: Option<ElementId>,
    callback: Option<(ValueCallback<bool>, bool)>,
}

/// Flutter's `FocusManager`, minus the parts that need the widget tree.
pub(crate) struct FocusManager {
    pub(crate) nodes: Tree<FocusId, FocusNodeData>,
    pub(crate) root: FocusId,
    pub(crate) primary: Option<FocusId>,
    pub(crate) marked: Option<FocusId>,
    /// `(scope, node)` pairs from autofocus requests.
    pub(crate) autofocus: Vec<(FocusId, FocusId)>,
    pub(crate) needs_update: bool,
    pub(crate) suspended: Option<FocusId>,
    pub(crate) app_focused: bool,
    pub(crate) keyboard: HardwareKeyboard,
}

impl Default for FocusManager {
    fn default() -> Self {
        let mut nodes = Tree::new();
        let mut root = FocusNodeData::new(None, true);
        root.debug_label = Some("Root Focus Scope".to_owned());
        let root = nodes.insert(root);
        Self {
            nodes,
            root,
            primary: None,
            marked: None,
            autofocus: Vec::new(),
            // The first apply focuses the root scope, as in Flutter.
            needs_update: true,
            suspended: None,
            app_focused: true,
            keyboard: HardwareKeyboard::default(),
        }
    }
}

impl FocusManager {
    pub(crate) fn create(&mut self, creator: Option<ElementId>, is_scope: bool) -> FocusId {
        self.nodes.insert(FocusNodeData::new(creator, is_scope))
    }

    pub(crate) fn data(&self, id: FocusId) -> Option<&FocusNodeData> {
        self.nodes.get(id)
    }

    pub(crate) fn data_mut(&mut self, id: FocusId) -> Option<&mut FocusNodeData> {
        self.nodes.get_mut(id)
    }

    fn is_scope(&self, id: FocusId) -> bool {
        self.nodes.get(id).is_some_and(|n| n.is_scope)
    }

    /// Whether `id` is in the tree under the root scope (or is the root).
    pub(crate) fn is_attached(&self, id: FocusId) -> bool {
        self.nodes.root_of(id) == Some(self.root)
    }

    /// Flutter's `enclosingScope`: the nearest scope above `id`.
    pub(crate) fn enclosing_scope(&self, id: FocusId) -> Option<FocusId> {
        self.nodes.ancestors(id).find(|&a| self.is_scope(a))
    }

    /// Flutter's `nearestScope`: `id` itself if it is a scope.
    pub(crate) fn nearest_scope(&self, id: FocusId) -> Option<FocusId> {
        if self.is_scope(id) {
            Some(id)
        } else {
            self.enclosing_scope(id)
        }
    }

    /// Flutter's `canRequestFocus`: the node allows it and no ancestor
    /// keeps its descendants from being focused.
    pub(crate) fn can_request_focus(&self, id: FocusId) -> bool {
        self.nodes.get(id).is_some_and(|n| n.can_request_focus)
            && self
                .nodes
                .ancestors(id)
                .all(|a| self.nodes.get(a).is_some_and(|n| n.descendants_are_focusable))
    }

    /// Whether focus traversal may land on `id`: it can be focused, does
    /// not skip traversal, and no ancestor hides its descendants from it.
    pub(crate) fn can_traverse_to(&self, id: FocusId) -> bool {
        self.can_request_focus(id)
            && self.nodes.get(id).is_some_and(|n| !n.skip_traversal)
            && self
                .nodes
                .ancestors(id)
                .all(|a| self.nodes.get(a).is_some_and(|n| n.descendants_are_traversable))
    }

    pub(crate) fn has_focus(&self, id: FocusId) -> bool {
        self.primary
            .is_some_and(|p| self.nodes.is_ancestor_or_self(id, p))
    }

    /// Flutter's `focusedChild`: the most recent entry of a scope's
    /// history.
    pub(crate) fn focused_child(&self, scope: FocusId) -> Option<FocusId> {
        self.nodes.get(scope)?.focused_children.last().copied()
    }

    /// Flutter's `_setAsFocusedChildForScope`.
    fn set_as_focused_child_for_scope(&mut self, id: FocusId) {
        let mut scope_focus = id;
        let ancestors: Vec<FocusId> = self.nodes.ancestors(id).collect();
        for ancestor in ancestors {
            let Some(data) = self.nodes.get_mut(ancestor) else {
                continue;
            };
            if !data.is_scope {
                continue;
            }
            data.focused_children.retain(|&c| c != scope_focus);
            data.focused_children.push(scope_focus);
            scope_focus = ancestor;
        }
    }

    /// Flutter's `_markNextFocus`.
    fn mark_next_focus(&mut self, id: FocusId) {
        if self.primary == Some(id) {
            self.marked = None;
        } else {
            self.marked = Some(id);
            self.needs_update = true;
        }
    }

    /// Flutter's `requestFocus()` with no argument on a node or scope.
    pub(crate) fn request_focus(&mut self, id: FocusId) {
        self.do_request_focus(id, true);
    }

    /// Flutter's `_doRequestFocus`, for nodes and scopes.
    fn do_request_focus(&mut self, id: FocusId, find_first_focus: bool) {
        if self.is_scope(id) {
            // A previously focused child may no longer be focusable.
            while let Some(child) = self.focused_child(id) {
                if self.can_request_focus(child) && self.nodes.is_ancestor_or_self(id, child) {
                    break;
                }
                if let Some(data) = self.nodes.get_mut(id) {
                    data.focused_children.pop();
                }
            }
            match self.focused_child(id) {
                Some(child) if find_first_focus => self.do_request_focus(child, true),
                _ => {
                    if self.can_request_focus(id) {
                        self.set_as_focused_child_for_scope(id);
                        self.mark_next_focus(id);
                    }
                }
            }
            return;
        }
        if !self.can_request_focus(id) {
            return;
        }
        if self.nodes.parent(id).is_none() {
            if let Some(data) = self.nodes.get_mut(id) {
                data.request_when_reparented = true;
            }
            return;
        }
        self.set_as_focused_child_for_scope(id);
        if self.primary == Some(id) && self.marked.is_none_or(|m| m == id) {
            return;
        }
        self.mark_next_focus(id);
    }

    /// Flutter's `FocusNode.unfocus`.
    pub(crate) fn unfocus(&mut self, id: FocusId, disposition: UnfocusDisposition) {
        if !self.has_focus(id) && self.marked != Some(id) {
            return;
        }
        let Some(mut scope) = self.enclosing_scope(id) else {
            // The root scope cannot be unfocused.
            return;
        };
        match disposition {
            UnfocusDisposition::Scope => {
                if self.can_request_focus(scope)
                    && let Some(data) = self.nodes.get_mut(scope)
                {
                    data.focused_children.clear();
                }
                while !self.can_request_focus(scope) {
                    scope = self.enclosing_scope(scope).unwrap_or(self.root);
                    if scope == self.root {
                        break;
                    }
                }
                self.do_request_focus(scope, false);
            }
            UnfocusDisposition::PreviouslyFocusedChild => {
                if self.can_request_focus(scope)
                    && let Some(data) = self.nodes.get_mut(scope)
                {
                    data.focused_children.retain(|&c| c != id);
                }
                while !self.can_request_focus(scope) {
                    let enclosing = self.enclosing_scope(scope);
                    if let Some(enclosing) = enclosing
                        && let Some(data) = self.nodes.get_mut(enclosing)
                    {
                        data.focused_children.retain(|&c| c != scope);
                    }
                    scope = enclosing.unwrap_or(self.root);
                    if scope == self.root {
                        break;
                    }
                }
                self.do_request_focus(scope, true);
            }
        }
    }

    /// Flutter's `_removeChild`: detaches `child` from its parent and, if
    /// asked, forgets it (and its descendants) in its scope's history.
    fn remove_child(&mut self, child: FocusId, remove_scope_focus: bool) {
        if remove_scope_focus && let Some(scope) = self.enclosing_scope(child) {
            let gone: Vec<FocusId> = self.nodes.descendants(child).collect();
            if let Some(data) = self.nodes.get_mut(scope) {
                data.focused_children.retain(|c| !gone.contains(c));
            }
        }
        self.nodes.detach(child).ok();
    }

    /// Flutter's `_reparent`: makes `child` the last child of `parent`
    /// unless it already is a child of it.
    pub(crate) fn reparent(&mut self, child: FocusId, parent: FocusId) {
        if child == parent || self.nodes.parent(child) == Some(parent) || !self.nodes.contains(parent) {
            return;
        }
        if self.nodes.is_ancestor_or_self(child, parent) {
            // Would make a cycle; leave the tree alone.
            return;
        }
        let old_scope = self.enclosing_scope(child);
        let had_focus = self.has_focus(child);
        if self.nodes.parent(child).is_some() {
            let new_scope = self.nearest_scope(parent);
            self.remove_child(child, old_scope != new_scope);
        }
        if self.nodes.append_child(parent, child).is_err() {
            return;
        }
        if had_focus && let Some(primary) = self.primary {
            // Update the focus chain without changing the focus.
            self.set_as_focused_child_for_scope(primary);
        }
        let request = self.nodes.get_mut(child).is_some_and(|data| {
            let request = data.request_when_reparented;
            data.request_when_reparented = false;
            request
        });
        if request {
            self.do_request_focus(child, true);
        }
        self.needs_update = true;
    }

    /// Flutter's `FocusAttachment.detach`: unfocuses the node if it (is
    /// about to) have primary focus, then takes it out of the tree.
    pub(crate) fn detach(&mut self, id: FocusId) {
        if self.nodes.parent(id).is_none() {
            return;
        }
        if self.primary == Some(id) || self.marked == Some(id) {
            self.unfocus(id, UnfocusDisposition::PreviouslyFocusedChild);
        }
        self.mark_detached(id);
        self.remove_child(id, true);
        self.needs_update = true;
    }

    /// Flutter's `_markDetached`.
    fn mark_detached(&mut self, id: FocusId) {
        if self.primary == Some(id) {
            self.primary = None;
        }
    }

    /// Drops `id` for good: detaches it, detaches its children (they
    /// become roots of their own) and forgets it everywhere.
    pub(crate) fn remove(&mut self, id: FocusId) {
        if id == self.root || !self.nodes.contains(id) {
            return;
        }
        self.detach(id);
        let children: Vec<FocusId> = self.nodes.children(id).collect();
        for child in children {
            self.detach(child);
        }
        self.nodes.remove(id).ok();
        if self.marked == Some(id) {
            self.marked = None;
        }
        if self.primary == Some(id) {
            self.primary = None;
        }
        if self.suspended == Some(id) {
            self.suspended = None;
        }
        self.autofocus.retain(|&(scope, node)| scope != id && node != id);
        let keys: Vec<FocusId> = self.nodes.iter().map(|(k, _)| k).collect();
        for key in keys {
            if let Some(data) = self.nodes.get_mut(key) {
                data.focused_children.retain(|&c| c != id);
            }
        }
        self.needs_update = true;
    }

    /// Flutter's `canRequestFocus` setter.
    pub(crate) fn set_can_request_focus(&mut self, id: FocusId, value: bool) {
        let Some(data) = self.nodes.get_mut(id) else {
            return;
        };
        if data.can_request_focus == value {
            return;
        }
        data.can_request_focus = value;
        if !value && self.has_focus(id) {
            self.unfocus(id, UnfocusDisposition::PreviouslyFocusedChild);
        }
        self.needs_update = true;
    }

    /// Flutter's `descendantsAreFocusable` setter.
    pub(crate) fn set_descendants_are_focusable(&mut self, id: FocusId, value: bool) {
        let Some(data) = self.nodes.get_mut(id) else {
            return;
        };
        if data.descendants_are_focusable == value {
            return;
        }
        data.descendants_are_focusable = value;
        if !value && self.has_focus(id) {
            self.unfocus(id, UnfocusDisposition::PreviouslyFocusedChild);
        }
        self.needs_update = true;
    }

    /// Flutter's `FocusScopeNode.autofocus`.
    pub(crate) fn add_autofocus(&mut self, scope: FocusId, node: FocusId) {
        self.autofocus.push((scope, node));
        self.needs_update = true;
    }

    /// Flutter's `applyFocusChangesIfNeeded`. Returns the notifications
    /// to deliver.
    pub(crate) fn apply_changes(&mut self) -> Vec<FocusNotification> {
        if !self.needs_update {
            return Vec::new();
        }
        self.needs_update = false;
        let previous = self.primary;
        for (scope, node) in std::mem::take(&mut self.autofocus) {
            // `_Autofocus.applyIfValid`.
            let valid = self.is_attached(scope)
                && self.focused_child(scope).is_none()
                && self.nodes.ancestors(node).any(|a| a == scope);
            if valid {
                self.do_request_focus(node, true);
            }
        }
        if self.primary.is_some_and(|p| !self.is_attached(p)) {
            self.primary = None;
        }
        if self.marked.is_some_and(|m| !self.is_attached(m)) {
            self.marked = None;
        }
        if self.primary.is_none() && self.marked.is_none() {
            self.marked = Some(self.root);
        }
        if let Some(marked) = self.marked.take() {
            self.primary = Some(marked);
        }
        self.collect_notifications(previous)
    }

    /// Compares every node's focus state with what its widget was last
    /// told. Flutter tracks dirty nodes instead; comparing everything also
    /// reports a lost focus whose node was detached. The order follows
    /// Flutter's: newly focused ancestors, ancestors that lost focus, the
    /// old primary focus, the new one, then anything else, deepest first.
    fn collect_notifications(&mut self, previous: Option<FocusId>) -> Vec<FocusNotification> {
        let primary = self.primary;
        let ancestors = |id: Option<FocusId>| -> Vec<FocusId> {
            id.map(|id| self.nodes.ancestors(id).collect())
                .unwrap_or_default()
        };
        let previous = previous.filter(|&p| self.nodes.contains(p));
        let previous_path = ancestors(previous);
        let next_path = ancestors(primary);
        let mut order: Vec<FocusId> = Vec::new();
        order.extend(next_path.iter().filter(|n| !previous_path.contains(n)));
        order.extend(previous_path.iter().filter(|n| !next_path.contains(n)));
        order.extend(previous);
        order.extend(primary);
        let mut rest: Vec<(usize, FocusId)> = self
            .nodes
            .iter()
            .map(|(k, _)| k)
            .filter(|k| !order.contains(k))
            .map(|k| (self.nodes.depth(k), k))
            .collect();
        rest.sort_by_key(|&(depth, _)| std::cmp::Reverse(depth));
        order.extend(rest.into_iter().map(|(_, k)| k));
        let mut focused = next_path;
        focused.extend(primary);
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for id in order {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let Some(data) = self.nodes.get_mut(id) else {
                continue;
            };
            let has_focus = focused.contains(&id);
            let has_primary = primary == Some(id);
            if has_focus == data.notified_focus && has_primary == data.notified_primary {
                continue;
            }
            let focus_changed = has_focus != data.notified_focus;
            data.notified_focus = has_focus;
            data.notified_primary = has_primary;
            out.push(FocusNotification {
                element: data.element,
                callback: if focus_changed {
                    data.on_focus_change.clone().map(|cb| (cb, has_focus))
                } else {
                    None
                },
            });
        }
        out
    }

    /// `id` and its ancestors, nearest first: the key event bubbling path.
    pub(crate) fn path(&self, id: FocusId) -> Vec<FocusId> {
        std::iter::once(id).chain(self.nodes.ancestors(id)).collect()
    }
}

/// A copyable handle to a focus node, for widgets and callbacks. Create
/// one with [`BuildCx::create_focus_node`](crate::BuildCx::create_focus_node)
/// or let a [`Focus`](crate::Focus) widget create its own. Operations on a
/// handle whose node is gone do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FocusHandle(pub(crate) FocusId);

impl FocusHandle {
    /// The node's id.
    pub fn id(self) -> FocusId {
        self.0
    }

    /// Asks for primary focus (for a scope: for its most recently focused
    /// child, or the scope itself). Applied after the current event or at
    /// the next frame. Flutter's `requestFocus`.
    pub fn request_focus(self, cx: &mut impl OwnerContext) {
        owner_of_mut(cx).focus.request_focus(self.0);
    }

    /// Gives up focus, sending it where `disposition` says, if this node or
    /// a descendant has it. Flutter's `unfocus`.
    pub fn unfocus(self, cx: &mut impl OwnerContext, disposition: UnfocusDisposition) {
        owner_of_mut(cx).focus.unfocus(self.0, disposition);
    }

    /// Whether this node or a descendant has primary focus (as last
    /// applied).
    pub fn has_focus(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).focus.has_focus(self.0)
    }

    /// Whether this node has primary focus.
    pub fn has_primary_focus(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).focus.primary == Some(self.0)
    }

    /// Whether the node may be focused: it allows it and no ancestor keeps
    /// its descendants from being focused.
    pub fn can_request_focus(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).focus.can_request_focus(self.0)
    }

    /// Sets whether the node may be focused. Turning it off while the node
    /// has focus moves focus to the previously focused child of its scope.
    pub fn set_can_request_focus(self, cx: &mut impl OwnerContext, value: bool) {
        owner_of_mut(cx).focus.set_can_request_focus(self.0, value);
    }

    /// Sets whether traversal skips the node. It can still be focused.
    pub fn set_skip_traversal(self, cx: &mut impl OwnerContext, value: bool) {
        if let Some(data) = owner_of_mut(cx).focus.data_mut(self.0) {
            data.skip_traversal = value;
        }
    }

    /// Whether the node is in the focus tree.
    pub fn is_attached(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).focus.is_attached(self.0)
    }

    /// Whether the node still exists.
    pub fn exists(self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).focus.nodes.contains(self.0)
    }

    /// The scope that this node is in (for a scope: the one above it).
    pub fn enclosing_scope(self, cx: &impl OwnerContext) -> Option<FocusHandle> {
        owner_of(cx).focus.enclosing_scope(self.0).map(FocusHandle)
    }

    /// For a scope, its most recently focused child.
    pub fn focused_child(self, cx: &impl OwnerContext) -> Option<FocusHandle> {
        owner_of(cx).focus.focused_child(self.0).map(FocusHandle)
    }

    /// The node's rectangle in global coordinates: the bounds of its
    /// widget's render object.
    pub fn rect(self, cx: &impl OwnerContext) -> Option<Rect> {
        owner_of(cx).focus_rect(self.0)
    }

    /// The element of the widget this node is attached by.
    pub fn element(self, cx: &impl OwnerContext) -> Option<ElementId> {
        owner_of(cx).focus.data(self.0)?.element
    }

    /// The node's debug label.
    pub fn debug_label(self, cx: &impl OwnerContext) -> Option<String> {
        owner_of(cx).focus.data(self.0)?.debug_label.clone()
    }

    /// Moves focus to the next node in traversal order. Flutter's
    /// `nextFocus`. Returns whether focus moved.
    pub fn next_focus(self, cx: &mut impl OwnerContext) -> bool {
        crate::traversal::move_focus(owner_of_mut(cx), self.0, true)
    }

    /// Moves focus to the previous node in traversal order. Flutter's
    /// `previousFocus`.
    pub fn previous_focus(self, cx: &mut impl OwnerContext) -> bool {
        crate::traversal::move_focus(owner_of_mut(cx), self.0, false)
    }

    /// Moves focus to the nearest node in `direction`. Flutter's
    /// `focusInDirection`.
    pub fn focus_in_direction(self, cx: &mut impl OwnerContext, direction: TraversalDirection) -> bool {
        crate::traversal::in_direction(owner_of_mut(cx), self.0, direction)
    }
}

impl crate::context::BuildCx<'_> {
    /// Creates a focus node owned by this element: it is dropped when the
    /// element unmounts. Attach it with a [`Focus`](crate::Focus) widget.
    /// Flutter's `FocusNode()` created in `initState`.
    pub fn create_focus_node(&mut self, debug_label: Option<&str>) -> FocusHandle {
        let element = self.element();
        create_node(owner_of_mut(self), element, debug_label, false)
    }

    /// Creates a focus scope node owned by this element. Attach it with a
    /// [`FocusScope`](crate::FocusScope).
    pub fn create_focus_scope_node(&mut self, debug_label: Option<&str>) -> FocusHandle {
        let element = self.element();
        create_node(owner_of_mut(self), element, debug_label, true)
    }
}

fn create_node(owner: &mut BuildOwner, element: ElementId, label: Option<&str>, scope: bool) -> FocusHandle {
    let id = owner.focus.create(Some(element), scope);
    if let Some(data) = owner.focus.data_mut(id) {
        data.debug_label = label.map(str::to_owned);
    }
    FocusHandle(id)
}

impl BuildOwner {
    /// Creates a focus node (a scope node with `scope`) owned by nobody: it
    /// lives until removed. For tests and for code that keeps nodes outside
    /// the tree; widgets use [`BuildCx::create_focus_node`].
    ///
    /// [`BuildCx::create_focus_node`]: crate::BuildCx::create_focus_node
    pub fn create_focus_node(&mut self, debug_label: Option<&str>, scope: bool) -> FocusHandle {
        let id = self.focus.create(None, scope);
        if let Some(data) = self.focus.data_mut(id) {
            data.debug_label = debug_label.map(str::to_owned);
        }
        FocusHandle(id)
    }

    /// The node with primary focus, as last applied. The root scope when
    /// nothing else has focus.
    pub fn primary_focus(&self) -> Option<FocusHandle> {
        self.focus.primary.map(FocusHandle)
    }

    /// The root focus scope.
    pub fn root_focus_scope(&self) -> FocusHandle {
        FocusHandle(self.focus.root)
    }

    /// The keys currently held down.
    pub fn hardware_keyboard(&self) -> &HardwareKeyboard {
        &self.focus.keyboard
    }

    /// Whether the application window has input focus.
    pub fn is_app_focused(&self) -> bool {
        self.focus.app_focused
    }

    /// Tells the focus system that the application window gained or lost
    /// input focus. Losing it parks primary focus on the root scope and
    /// forgets held keys; regaining it restores the node that had focus.
    /// Flutter's `FocusManager` reaction to app lifecycle changes.
    pub fn set_app_focused(&mut self, focused: bool) {
        if self.focus.app_focused == focused {
            return;
        }
        self.focus.app_focused = focused;
        if focused {
            if let Some(node) = self.focus.suspended.take()
                && self.focus.is_attached(node)
            {
                self.focus.request_focus(node);
            }
        } else {
            self.focus.keyboard.clear();
            if self.focus.primary != Some(self.focus.root) {
                self.focus.suspended = self.focus.primary;
                self.focus.marked = Some(self.focus.root);
                self.focus.needs_update = true;
            }
        }
        self.apply_focus_changes();
    }

    /// Dispatches a key event: updates the held keys, then offers the
    /// event to the key handlers from the primary focus up to the root
    /// until one handles it. Flutter's `FocusManager._handleKeyMessage`.
    /// Returns whether a handler handled it.
    #[allow(clippy::needless_pass_by_value)] // Like `handle_pointer_event`.
    pub fn handle_key_event(&mut self, event: KeyEvent) -> bool {
        self.apply_focus_changes();
        self.focus.keyboard.handle(&event);
        let handled = self.dispatch_key(&event);
        self.after_input();
        handled
    }

    fn dispatch_key(&mut self, event: &KeyEvent) -> bool {
        let Some(primary) = self.focus.primary else {
            return false;
        };
        let handlers: Vec<(FocusId, KeyEventCallback)> = self
            .focus
            .path(primary)
            .into_iter()
            .filter_map(|id| Some((id, self.focus.data(id)?.on_key_event.clone()?)))
            .collect();
        for (id, handler) in handlers {
            if !self.focus.nodes.contains(id) {
                continue;
            }
            let element = self.focus.data(id).and_then(|d| d.element);
            let mut cx = match element {
                Some(element) => EventCx::for_element(self, element),
                None => EventCx::new(self),
            };
            match handler(&mut cx, FocusHandle(id), event) {
                KeyEventResult::Handled => return true,
                KeyEventResult::SkipRemainingHandlers => return false,
                KeyEventResult::Ignored => {}
            }
        }
        false
    }

    /// Applies pending focus changes and delivers their notifications:
    /// `on_focus_change` callbacks and rebuilds of the affected widgets.
    pub(crate) fn apply_focus_changes(&mut self) {
        // Callbacks may request focus again; settle a few rounds at most.
        for _ in 0..4 {
            let notifications = self.focus.apply_changes();
            if notifications.is_empty() {
                return;
            }
            for notification in notifications {
                if let Some(element) = notification.element {
                    self.mark_needs_build(element);
                }
                if let Some((callback, value)) = notification.callback {
                    let mut cx = EventCx::new(self);
                    callback(&mut cx, value);
                }
            }
        }
    }

    /// The global rectangle of a focus node's widget.
    pub(crate) fn focus_rect(&self, id: FocusId) -> Option<Rect> {
        let element = self.focus.data(id)?.element?;
        let render = self.render_object_of(element)?;
        crate::geometry::global_rect(&self.render, render)
    }

    /// Focus cleanup for an unmounted element: nodes it attached are
    /// detached (focus moves per Flutter's rules), nodes it created are
    /// dropped.
    pub(crate) fn focus_element_unmounted(&mut self, element: ElementId) {
        let attached: Vec<FocusId> = self
            .focus
            .nodes
            .iter()
            .filter(|(_, n)| n.element == Some(element))
            .map(|(k, _)| k)
            .collect();
        for id in attached {
            self.focus.detach(id);
            if let Some(data) = self.focus.data_mut(id) {
                data.element = None;
            }
        }
        let created: Vec<FocusId> = self
            .focus
            .nodes
            .iter()
            .filter(|(_, n)| n.creator == Some(element))
            .map(|(k, _)| k)
            .collect();
        for id in created {
            self.focus.remove(id);
        }
    }
}

impl EventCx<'_> {
    /// The node with primary focus.
    pub fn primary_focus(&self) -> Option<FocusHandle> {
        self.owner().primary_focus()
    }
}
