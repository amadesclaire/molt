//! Semantics to AccessKit: the pure half of the accessibility bridge.
//!
//! [`AccessKitTree`] turns the [`SemanticsUpdate`]s that
//! [`AppRunner::semantics_update`](crate::AppRunner::semantics_update)
//! returns into AccessKit [`TreeUpdate`]s, and [`semantics_action`] turns an
//! AccessKit [`ActionRequest`] back into a semantics action for
//! [`AppRunner::perform_semantics_action`](crate::AppRunner::perform_semantics_action).
//! Nothing here knows about windows, so the conversion is tested headless;
//! the winit adapter lives in the window binding.
//!
//! # Tree shape
//!
//! AccessKit needs a root even when the app has no semantics, so the tree
//! has a synthetic [`Role::Window`] root, [`WINDOW_NODE`], labelled with the
//! window title. Its only child is the semantics root. Semantics node `n`
//! is AccessKit node `n + 1` ([`accesskit_id`]). The window node carries
//! the scale factor as its transform, so semantics geometry stays in
//! logical pixels and AccessKit sees physical pixels, as `accesskit_winit`
//! expects.
//!
//! # What maps to what
//!
//! - Role: an explicit [`SemanticsRole`] first, then the flags (text field,
//!   slider, switch, checkbox or radio button, link, button, heading,
//!   image), then scrolling (a [`Role::ScrollView`]), then a [`Role::Label`]
//!   for a leaf with a label and no actions, else a generic container.
//! - Name, value, description, tooltip: `label`, `value`, `hint`,
//!   `tooltip`.
//! - Bounds and transform: the node's `rect` and its transform to the
//!   parent.
//! - States: checked and mixed, toggled, selected, disabled, expanded,
//!   hidden, read only, required, live region, focus.
//! - Text direction, heading level, link URL, scroll position and extent
//!   (horizontal when the node scrolls left or right only).
//! - Actions: see [`accesskit_action`]. Custom actions keep their ids.

use std::collections::HashMap;

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AkNodeId, Role, Toggled, TreeInfo, TreeUpdate,
};
use molt_core::{Affine, Offset, Rect, TextDirection};
use molt_semantics::{
    ActionArgs, CustomSemanticsAction, NodeId, SemanticsAction, SemanticsData, SemanticsFlag, SemanticsRole,
    SemanticsUpdate, TextSelection,
};

/// The AccessKit id of the synthetic window root.
pub const WINDOW_NODE: AkNodeId = AkNodeId(0);

/// The toolkit name reported to AccessKit.
const TOOLKIT_NAME: &str = "molt";

/// The AccessKit id of semantics node `id`.
pub fn accesskit_id(id: NodeId) -> AkNodeId {
    AkNodeId(id.0.saturating_add(1))
}

/// The semantics node of AccessKit node `id`, or `None` for the window
/// root.
pub fn semantics_id(id: AkNodeId) -> Option<NodeId> {
    id.0.checked_sub(1).map(NodeId)
}

/// A mirror of the platform's accessibility tree, kept up to date from
/// [`SemanticsUpdate`]s.
///
/// Every converted node is cached, so a full tree (what AccessKit asks for
/// when a screen reader starts) can be produced at any time with
/// [`full_update`](Self::full_update), while each frame only sends what
/// changed ([`apply`](Self::apply)).
#[derive(Clone, Debug)]
pub struct AccessKitTree {
    nodes: HashMap<NodeId, Node>,
    custom_actions: HashMap<u32, CustomSemanticsAction>,
    focus: Option<NodeId>,
    title: String,
    scale_factor: f64,
    window_dirty: bool,
}

impl AccessKitTree {
    /// An empty tree whose window root is labelled `title`.
    pub fn new(title: impl Into<String>, scale_factor: f64) -> Self {
        Self {
            nodes: HashMap::new(),
            custom_actions: HashMap::new(),
            focus: None,
            title: title.into(),
            scale_factor,
            window_dirty: true,
        }
    }

    /// Number of semantics nodes mirrored, not counting the window root.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether no semantics node is mirrored.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The converted node for semantics node `id`.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// The semantics node that has input focus, if any.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    /// Changes the window title, the window root's label. The next
    /// [`apply`](Self::apply) sends the root again.
    pub fn set_title(&mut self, title: &str) {
        if self.title != title {
            title.clone_into(&mut self.title);
            self.window_dirty = true;
        }
    }

    /// Changes the scale factor, the window root's transform. The next
    /// [`apply`](Self::apply) sends the root again.
    pub fn set_scale_factor(&mut self, scale_factor: f64) {
        if self.scale_factor != scale_factor {
            self.scale_factor = scale_factor;
            self.window_dirty = true;
        }
    }

    /// Forgets every node, for example when the platform turned
    /// accessibility off. The next update must then be a full one.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.custom_actions.clear();
        self.focus = None;
        self.window_dirty = true;
    }

    /// Mirrors `update` and returns the incremental AccessKit update: every
    /// changed node, converted, plus the window root when it changed.
    /// Removed nodes are dropped from the mirror; AccessKit drops them too
    /// because their parents, which are in the update, no longer list them.
    pub fn apply(&mut self, update: &SemanticsUpdate) -> TreeUpdate {
        for custom in &update.custom_actions {
            self.custom_actions.insert(custom.id, custom.action.clone());
        }
        let had_root = self.nodes.contains_key(&NodeId::ROOT);
        for &id in &update.removed {
            self.nodes.remove(&id);
            if self.focus == Some(id) {
                self.focus = None;
            }
        }
        let mut nodes = Vec::with_capacity(update.nodes.len() + 1);
        for changed in &update.nodes {
            let node = convert_node(
                &changed.data,
                &changed.children_in_traversal_order,
                &self.custom_actions,
            );
            if changed.data.has_flag(SemanticsFlag::IsFocused) {
                self.focus = Some(changed.id);
            } else if self.focus == Some(changed.id) {
                self.focus = None;
            }
            self.nodes.insert(changed.id, node.clone());
            nodes.push((accesskit_id(changed.id), node));
        }
        if had_root != self.nodes.contains_key(&NodeId::ROOT) {
            self.window_dirty = true;
        }
        let include_tree = self.window_dirty;
        if std::mem::take(&mut self.window_dirty) {
            nodes.insert(0, (WINDOW_NODE, self.window_node()));
        }
        TreeUpdate {
            nodes,
            tree: include_tree.then(Self::tree_info),
            tree_id: accesskit::TreeId::ROOT,
            focus: self.focus_id(),
        }
    }

    /// The whole tree as one update, for the platform's first request.
    /// Nodes are in id order after the window root.
    pub fn full_update(&self) -> TreeUpdate {
        let mut ids: Vec<NodeId> = self.nodes.keys().copied().collect();
        ids.sort_unstable();
        let mut nodes = Vec::with_capacity(ids.len() + 1);
        nodes.push((WINDOW_NODE, self.window_node()));
        for id in ids {
            if let Some(node) = self.nodes.get(&id) {
                nodes.push((accesskit_id(id), node.clone()));
            }
        }
        TreeUpdate {
            nodes,
            tree: Some(Self::tree_info()),
            tree_id: accesskit::TreeId::ROOT,
            focus: self.focus_id(),
        }
    }

    fn tree_info() -> TreeInfo {
        TreeInfo {
            root: WINDOW_NODE,
            toolkit_name: Some(TOOLKIT_NAME.to_owned()),
            toolkit_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        }
    }

    fn focus_id(&self) -> AkNodeId {
        self.focus
            .filter(|id| self.nodes.contains_key(id))
            .map_or(WINDOW_NODE, accesskit_id)
    }

    fn window_node(&self) -> Node {
        let mut node = Node::new(Role::Window);
        if !self.title.is_empty() {
            node.set_label(self.title.clone());
        }
        if self.scale_factor != 1.0 {
            node.set_transform(accesskit::Affine::scale(self.scale_factor));
        }
        if self.nodes.contains_key(&NodeId::ROOT) {
            node.set_children(vec![accesskit_id(NodeId::ROOT)]);
        }
        node
    }
}

/// The AccessKit node for semantics `data` with `children` (in traversal
/// order). `custom_actions` resolves custom action ids to their labels.
pub fn convert_node<S: std::hash::BuildHasher>(
    data: &SemanticsData,
    children: &[NodeId],
    custom_actions: &HashMap<u32, CustomSemanticsAction, S>,
) -> Node {
    let mut node = Node::new(role_of(data, children.is_empty()));
    node.set_children(children.iter().copied().map(accesskit_id).collect::<Vec<_>>());
    node.set_bounds(to_rect(data.rect));
    if !data.transform.is_identity() {
        node.set_transform(to_affine(data.transform));
    }
    set_strings(&mut node, data);
    set_states(&mut node, data);
    set_scroll(&mut node, data);
    for action in data.actions.iter() {
        if let Some(action) = accesskit_action(action) {
            node.add_action(action);
        }
    }
    if data.has_flag(SemanticsFlag::IsFocusable) {
        node.add_action(Action::Focus);
    }
    for &id in &data.custom_action_ids {
        let Some(custom) = custom_actions.get(&id) else {
            continue;
        };
        let Ok(id) = i32::try_from(id) else {
            continue;
        };
        let description = if custom.label.is_empty() {
            custom.hint.clone()
        } else {
            custom.label.clone()
        };
        node.push_custom_action(accesskit::CustomAction { id, description });
    }
    node
}

fn set_strings(node: &mut Node, data: &SemanticsData) {
    if !data.label.is_empty() {
        node.set_label(data.label.clone());
    }
    if !data.value.is_empty() {
        node.set_value(data.value.clone());
    }
    if !data.hint.is_empty() {
        node.set_description(data.hint.clone());
    }
    if !data.tooltip.is_empty() {
        node.set_tooltip(data.tooltip.clone());
    }
    if !data.identifier.is_empty() {
        node.set_author_id(data.identifier.clone());
    }
    if let Some(url) = &data.link_url {
        node.set_url(url.clone());
    }
    if data.heading_level > 0 {
        node.set_level(usize::from(data.heading_level));
    }
    if let Some(direction) = data.text_direction {
        node.set_text_direction(match direction {
            TextDirection::Ltr => accesskit::TextDirection::LeftToRight,
            TextDirection::Rtl => accesskit::TextDirection::RightToLeft,
        });
    }
}

fn set_states(node: &mut Node, data: &SemanticsData) {
    let has = |flag| data.has_flag(flag);
    if has(SemanticsFlag::HasCheckedState) {
        node.set_toggled(if has(SemanticsFlag::IsCheckStateMixed) {
            Toggled::Mixed
        } else {
            Toggled::from(has(SemanticsFlag::IsChecked))
        });
    } else if has(SemanticsFlag::HasToggledState) {
        node.set_toggled(Toggled::from(has(SemanticsFlag::IsToggled)));
    }
    if has(SemanticsFlag::HasSelectedState) || has(SemanticsFlag::IsSelected) {
        node.set_selected(has(SemanticsFlag::IsSelected));
    }
    if has(SemanticsFlag::HasEnabledState) && !has(SemanticsFlag::IsEnabled) {
        node.set_disabled();
    }
    if has(SemanticsFlag::HasExpandedState) {
        node.set_expanded(has(SemanticsFlag::IsExpanded));
    }
    if has(SemanticsFlag::IsHidden) {
        node.set_hidden();
    }
    if has(SemanticsFlag::IsReadOnly) {
        node.set_read_only();
    }
    if has(SemanticsFlag::HasRequiredState) && has(SemanticsFlag::IsRequired) {
        node.set_required();
    }
    if has(SemanticsFlag::IsLiveRegion) {
        node.set_live(accesskit::Live::Polite);
    }
}

fn set_scroll(node: &mut Node, data: &SemanticsData) {
    let horizontal = (data.has_action(SemanticsAction::ScrollLeft)
        || data.has_action(SemanticsAction::ScrollRight))
        && !(data.has_action(SemanticsAction::ScrollUp) || data.has_action(SemanticsAction::ScrollDown));
    if let Some(position) = data.scroll_position {
        if horizontal {
            node.set_scroll_x(position);
        } else {
            node.set_scroll_y(position);
        }
    }
    if let Some(min) = data.scroll_extent_min {
        if horizontal {
            node.set_scroll_x_min(min);
        } else {
            node.set_scroll_y_min(min);
        }
    }
    if let Some(max) = data.scroll_extent_max {
        if horizontal {
            node.set_scroll_x_max(max);
        } else {
            node.set_scroll_y_max(max);
        }
    }
    if let Some(count) = data.scroll_child_count {
        node.set_size_of_set(count);
    }
}

/// Whether `data` describes something that scrolls.
fn scrolls(data: &SemanticsData) -> bool {
    data.scroll_position.is_some()
        || data.has_flag(SemanticsFlag::HasImplicitScrolling)
        || [
            SemanticsAction::ScrollUp,
            SemanticsAction::ScrollDown,
            SemanticsAction::ScrollLeft,
            SemanticsAction::ScrollRight,
        ]
        .into_iter()
        .any(|a| data.has_action(a))
}

/// The AccessKit role for semantics `data`. `leaf` says whether the node
/// has no children, which makes a labelled node without actions a
/// [`Role::Label`] (static text).
pub fn role_of(data: &SemanticsData, leaf: bool) -> Role {
    if let Some(role) = explicit_role(data.role) {
        return role;
    }
    let has = |flag| data.has_flag(flag);
    if has(SemanticsFlag::IsTextField) {
        return if has(SemanticsFlag::IsObscured) {
            Role::PasswordInput
        } else if has(SemanticsFlag::IsMultiline) {
            Role::MultilineTextInput
        } else {
            Role::TextInput
        };
    }
    if has(SemanticsFlag::IsSlider) {
        return Role::Slider;
    }
    if has(SemanticsFlag::HasToggledState) {
        return Role::Switch;
    }
    if has(SemanticsFlag::HasCheckedState) {
        return if has(SemanticsFlag::IsInMutuallyExclusiveGroup) {
            Role::RadioButton
        } else {
            Role::CheckBox
        };
    }
    if has(SemanticsFlag::IsLink) {
        return Role::Link;
    }
    if has(SemanticsFlag::IsButton) {
        return Role::Button;
    }
    if has(SemanticsFlag::IsHeader) || data.heading_level > 0 {
        return Role::Heading;
    }
    if has(SemanticsFlag::IsImage) {
        return Role::Image;
    }
    if scrolls(data) {
        return Role::ScrollView;
    }
    if leaf && !data.label.is_empty() && data.actions.iter().next().is_none() {
        return Role::Label;
    }
    Role::GenericContainer
}

/// The AccessKit role of an explicit semantics role, if there is one.
fn explicit_role(role: SemanticsRole) -> Option<Role> {
    Some(match role {
        SemanticsRole::None => return None,
        SemanticsRole::Tab => Role::Tab,
        SemanticsRole::TabBar => Role::TabList,
        SemanticsRole::TabPanel => Role::TabPanel,
        SemanticsRole::Dialog => Role::Dialog,
        SemanticsRole::AlertDialog => Role::AlertDialog,
        SemanticsRole::Table => Role::Table,
        SemanticsRole::Cell => Role::Cell,
        SemanticsRole::Row => Role::Row,
        SemanticsRole::ColumnHeader => Role::ColumnHeader,
        SemanticsRole::DragHandle => Role::Splitter,
        SemanticsRole::SpinButton => Role::SpinButton,
        SemanticsRole::ComboBox => Role::ComboBox,
        SemanticsRole::MenuBar => Role::MenuBar,
        SemanticsRole::Menu => Role::Menu,
        SemanticsRole::MenuItem => Role::MenuItem,
        SemanticsRole::MenuItemCheckbox => Role::MenuItemCheckBox,
        SemanticsRole::MenuItemRadio => Role::MenuItemRadio,
        SemanticsRole::List => Role::List,
        SemanticsRole::ListItem => Role::ListItem,
        SemanticsRole::Form => Role::Form,
        SemanticsRole::Tooltip => Role::Tooltip,
        SemanticsRole::LoadingSpinner | SemanticsRole::ProgressBar => Role::ProgressIndicator,
        SemanticsRole::HotKey => Role::Keyboard,
        SemanticsRole::RadioGroup => Role::RadioGroup,
        SemanticsRole::Status => Role::Status,
        SemanticsRole::Alert => Role::Alert,
        SemanticsRole::Complementary => Role::Complementary,
        SemanticsRole::ContentInfo => Role::ContentInfo,
        SemanticsRole::Main => Role::Main,
        SemanticsRole::Navigation => Role::Navigation,
        SemanticsRole::Region => Role::Region,
    })
}

/// The AccessKit action offered for a semantics action. Actions with no
/// AccessKit counterpart (copy, cut, paste, dismiss, cursor movement,
/// accessibility focus notifications) return `None`.
pub fn accesskit_action(action: SemanticsAction) -> Option<Action> {
    Some(match action {
        SemanticsAction::Tap => Action::Click,
        SemanticsAction::LongPress => Action::ShowContextMenu,
        SemanticsAction::ScrollLeft => Action::ScrollLeft,
        SemanticsAction::ScrollRight => Action::ScrollRight,
        SemanticsAction::ScrollUp => Action::ScrollUp,
        SemanticsAction::ScrollDown => Action::ScrollDown,
        SemanticsAction::Increase => Action::Increment,
        SemanticsAction::Decrease => Action::Decrement,
        SemanticsAction::ShowOnScreen => Action::ScrollIntoView,
        SemanticsAction::SetSelection => Action::SetTextSelection,
        SemanticsAction::SetText => Action::SetValue,
        SemanticsAction::Focus => Action::Focus,
        SemanticsAction::ScrollToOffset => Action::SetScrollOffset,
        SemanticsAction::Expand => Action::Expand,
        SemanticsAction::Collapse => Action::Collapse,
        SemanticsAction::CustomAction => Action::CustomAction,
        _ => return None,
    })
}

/// The semantics action an AccessKit request asks for: the target node,
/// the action and its argument. `None` for the window root, for actions
/// molt has no counterpart for (blur, tooltips, sequential focus start),
/// and for requests whose data does not fit the action.
pub fn semantics_action(request: &ActionRequest) -> Option<(NodeId, SemanticsAction, ActionArgs)> {
    let node = semantics_id(request.target_node)?;
    let (action, args) = match (request.action, &request.data) {
        (Action::Click, _) => (SemanticsAction::Tap, ActionArgs::None),
        (Action::ShowContextMenu, _) => (SemanticsAction::LongPress, ActionArgs::None),
        (Action::Focus, _) => (SemanticsAction::Focus, ActionArgs::None),
        (Action::Expand, _) => (SemanticsAction::Expand, ActionArgs::None),
        (Action::Collapse, _) => (SemanticsAction::Collapse, ActionArgs::None),
        (Action::Increment, _) => (SemanticsAction::Increase, ActionArgs::None),
        (Action::Decrement, _) => (SemanticsAction::Decrease, ActionArgs::None),
        (Action::ScrollUp, _) => (SemanticsAction::ScrollUp, ActionArgs::None),
        (Action::ScrollDown, _) => (SemanticsAction::ScrollDown, ActionArgs::None),
        (Action::ScrollLeft, _) => (SemanticsAction::ScrollLeft, ActionArgs::None),
        (Action::ScrollRight, _) => (SemanticsAction::ScrollRight, ActionArgs::None),
        (Action::ScrollIntoView, _) => (SemanticsAction::ShowOnScreen, ActionArgs::None),
        (Action::SetValue, Some(ActionData::Value(text))) => {
            (SemanticsAction::SetText, ActionArgs::SetText(text.to_string()))
        }
        (Action::SetScrollOffset, Some(ActionData::SetScrollOffset(point))) => (
            SemanticsAction::ScrollToOffset,
            ActionArgs::ScrollToOffset(Offset::new(point.x, point.y)),
        ),
        (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => (
            SemanticsAction::SetSelection,
            ActionArgs::SetSelection(TextSelection::new(
                selection.anchor.character_index,
                selection.focus.character_index,
            )),
        ),
        (Action::CustomAction, Some(ActionData::CustomAction(id))) => (
            SemanticsAction::CustomAction,
            ActionArgs::CustomAction(u32::try_from(*id).ok()?),
        ),
        _ => return None,
    };
    Some((node, action, args))
}

fn to_rect(rect: Rect) -> accesskit::Rect {
    accesskit::Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}

fn to_affine(transform: Affine) -> accesskit::Affine {
    accesskit::Affine::new(transform.coeffs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use molt_semantics::{SemanticsActions, SemanticsFlags};

    fn data() -> SemanticsData {
        SemanticsData {
            rect: Rect::from_ltwh(0.0, 0.0, 10.0, 10.0),
            transform: Affine::IDENTITY,
            ..SemanticsData::default()
        }
    }

    fn with_flags(flags: &[SemanticsFlag]) -> SemanticsData {
        let mut d = data();
        let mut set = SemanticsFlags::default();
        for &f in flags {
            set.insert(f);
        }
        d.flags = set;
        d
    }

    #[test]
    fn roles_follow_flags() {
        use SemanticsFlag as F;
        let cases: &[(&[SemanticsFlag], Role)] = &[
            (&[F::IsTextField], Role::TextInput),
            (&[F::IsTextField, F::IsMultiline], Role::MultilineTextInput),
            (&[F::IsTextField, F::IsObscured], Role::PasswordInput),
            (&[F::IsSlider], Role::Slider),
            (&[F::HasToggledState], Role::Switch),
            (&[F::HasCheckedState], Role::CheckBox),
            (
                &[F::HasCheckedState, F::IsInMutuallyExclusiveGroup],
                Role::RadioButton,
            ),
            (&[F::IsLink], Role::Link),
            (&[F::IsButton], Role::Button),
            (&[F::IsHeader], Role::Heading),
            (&[F::IsImage], Role::Image),
            (&[F::HasImplicitScrolling], Role::ScrollView),
            (&[], Role::GenericContainer),
        ];
        for (flags, role) in cases {
            assert_eq!(role_of(&with_flags(flags), true), *role, "{flags:?}");
        }
        let mut list = data();
        list.role = SemanticsRole::List;
        assert_eq!(role_of(&list, false), Role::List);
        let mut text = data();
        text.label = "hi".into();
        assert_eq!(role_of(&text, true), Role::Label);
        assert_eq!(role_of(&text, false), Role::GenericContainer);
    }

    #[test]
    fn states_and_strings() {
        use SemanticsFlag as F;
        let mut d = with_flags(&[
            F::HasCheckedState,
            F::IsChecked,
            F::HasEnabledState,
            F::HasExpandedState,
            F::IsExpanded,
            F::IsHidden,
            F::IsSelected,
        ]);
        d.label = "Accept".into();
        d.value = "on".into();
        d.hint = "double tap".into();
        d.tooltip = "tip".into();
        d.text_direction = Some(TextDirection::Rtl);
        let node = convert_node(&d, &[], &HashMap::new());
        assert_eq!(node.role(), Role::CheckBox);
        assert_eq!(node.toggled(), Some(Toggled::True));
        assert!(node.is_disabled());
        assert_eq!(node.is_expanded(), Some(true));
        assert!(node.is_hidden());
        assert_eq!(node.is_selected(), Some(true));
        assert_eq!(node.label(), Some("Accept"));
        assert_eq!(node.value(), Some("on"));
        assert_eq!(node.description(), Some("double tap"));
        assert_eq!(node.tooltip(), Some("tip"));
        assert_eq!(node.text_direction(), Some(accesskit::TextDirection::RightToLeft));
    }

    #[test]
    fn horizontal_scroll_and_actions() {
        let mut d = data();
        let mut actions = SemanticsActions::default();
        actions.insert(SemanticsAction::ScrollLeft);
        actions.insert(SemanticsAction::Tap);
        actions.insert(SemanticsAction::Copy);
        d.actions = actions;
        d.scroll_position = Some(12.0);
        d.scroll_extent_max = Some(100.0);
        let node = convert_node(&d, &[NodeId(3)], &HashMap::new());
        assert_eq!(node.role(), Role::ScrollView);
        assert_eq!(node.scroll_x(), Some(12.0));
        assert_eq!(node.scroll_x_max(), Some(100.0));
        assert_eq!(node.scroll_y(), None);
        assert!(node.supports_action(Action::ScrollLeft));
        assert!(node.supports_action(Action::Click));
        assert_eq!(node.children(), &[AkNodeId(4)]);
    }

    #[test]
    fn requests_map_back() {
        let request = |action, data| ActionRequest {
            action,
            target_tree: accesskit::TreeId::ROOT,
            target_node: AkNodeId(5),
            data,
        };
        assert_eq!(
            semantics_action(&request(Action::Click, None)),
            Some((NodeId(4), SemanticsAction::Tap, ActionArgs::None))
        );
        assert_eq!(
            semantics_action(&request(Action::SetValue, Some(ActionData::Value("x".into())))),
            Some((
                NodeId(4),
                SemanticsAction::SetText,
                ActionArgs::SetText("x".into())
            ))
        );
        assert_eq!(
            semantics_action(&request(Action::CustomAction, Some(ActionData::CustomAction(2)))),
            Some((
                NodeId(4),
                SemanticsAction::CustomAction,
                ActionArgs::CustomAction(2)
            ))
        );
        assert_eq!(semantics_action(&request(Action::SetValue, None)), None);
        assert_eq!(semantics_action(&request(Action::Blur, None)), None);
        let mut root = request(Action::Click, None);
        root.target_node = WINDOW_NODE;
        assert_eq!(semantics_action(&root), None);
    }
}
