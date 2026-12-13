//! Semantics nodes and the plain data sent to the platform.

use std::fmt;

use molt_core::{Affine, Rect, TextDirection};

use crate::builder::SourceKey;
use crate::config::SemanticsConfiguration;
use crate::flags::{SemanticsAction, SemanticsActions, SemanticsFlag, SemanticsFlags};
use crate::types::{CustomSemanticsAction, SemanticsRole, SemanticsTag, TextSelection};

molt_core::slotmap::new_key_type! {
    /// Arena key of a node in [`SemanticsOwner::tree`](crate::SemanticsOwner::tree).
    /// Internal to this process; the platform sees [`NodeId`]s.
    pub struct SemanticsId;
}

/// The id the platform knows a node by.
///
/// The root is always `NodeId(0)`. Other ids count up from 1 and are never
/// handed out twice by one owner, so a platform cannot confuse a new node
/// with one that was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

impl NodeId {
    /// The root node's id.
    pub const ROOT: Self = Self(0);
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Which source objects handle a node's actions.
///
/// Flutter stores callbacks on the node. molt stores the key of the source
/// object that registered each action instead, and returns it from
/// [`SemanticsOwner::perform_action`](crate::SemanticsOwner::perform_action).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Handlers {
    pub actions: Vec<(SemanticsAction, SourceKey)>,
    pub custom: Vec<(CustomSemanticsAction, SourceKey)>,
}

impl Handlers {
    /// The handlers `config` registers for `key`.
    pub fn own(config: &SemanticsConfiguration, key: SourceKey) -> Self {
        let actions = config.effective_actions();
        let custom = if actions.contains(SemanticsAction::CustomAction) {
            config.custom_actions.iter().map(|a| (a.clone(), key)).collect()
        } else {
            Vec::new()
        };
        Self {
            actions: actions.iter().map(|a| (a, key)).collect(),
            custom,
        }
    }

    /// Adds `child`'s handlers. A child's handler replaces an existing one
    /// for the same action, as Flutter's `_actions.addAll` does.
    pub fn absorb(&mut self, child: Self) {
        for (action, key) in child.actions {
            match self.actions.iter_mut().find(|(a, _)| *a == action) {
                Some(entry) => entry.1 = key,
                None => self.actions.push((action, key)),
            }
        }
        for (action, key) in child.custom {
            match self.custom.iter_mut().find(|(a, _)| *a == action) {
                Some(entry) => entry.1 = key,
                None => self.custom.push((action, key)),
            }
        }
    }

    pub fn handler(&self, action: SemanticsAction) -> Option<SourceKey> {
        self.actions.iter().find(|(a, _)| *a == action).map(|(_, k)| *k)
    }

    pub fn custom_handler(&self, action: &CustomSemanticsAction) -> Option<SourceKey> {
        self.custom.iter().find(|(a, _)| a == action).map(|(_, k)| *k)
    }
}

/// One node of the semantics tree.
///
/// Read-only outside the crate; the owner rebuilds nodes from each
/// [`SemanticsInput`](crate::SemanticsInput). Children live in the owner's
/// [`Tree`](molt_core::tree::Tree), in paint order.
#[derive(Clone, Debug)]
pub struct SemanticsNode {
    pub(crate) id: NodeId,
    pub(crate) source: SourceKey,
    pub(crate) rect: Rect,
    pub(crate) transform: Affine,
    pub(crate) config: SemanticsConfiguration,
    pub(crate) tags: Vec<SemanticsTag>,
    pub(crate) merged_into_parent: bool,
    pub(crate) handlers: Handlers,
    pub(crate) dirty: bool,
}

impl SemanticsNode {
    /// The platform id.
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// The source object whose element produced this node.
    pub fn source(&self) -> SourceKey {
        self.source
    }

    /// Bounds in the node's own coordinates, after clipping.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// Maps the node's coordinates into its parent node's coordinates.
    pub fn transform(&self) -> Affine {
        self.transform
    }

    /// The node's own configuration, with the configurations merged into
    /// it at build time. Descendants merged by
    /// [`is_merging_semantics_of_descendants`](SemanticsConfiguration::is_merging_semantics_of_descendants)
    /// are not included; see [`SemanticsOwner::data`](crate::SemanticsOwner::data).
    pub fn config(&self) -> &SemanticsConfiguration {
        &self.config
    }

    /// The label.
    pub fn label(&self) -> &str {
        &self.config.label
    }

    /// The flags.
    pub fn flags(&self) -> SemanticsFlags {
        self.config.flags
    }

    /// The index among the children of the enclosing scrollable, Flutter's
    /// `SemanticsNode.indexInParent`.
    pub fn index_in_parent(&self) -> Option<usize> {
        self.config.index_in_parent
    }

    /// The index of the first visible child of this scrollable, Flutter's
    /// `SemanticsNode.scrollIndex`.
    pub fn scroll_index(&self) -> Option<usize> {
        self.config.scroll_index
    }

    /// How many children this scrollable has, built or not, Flutter's
    /// `SemanticsNode.scrollChildCount`.
    pub fn scroll_child_count(&self) -> Option<usize> {
        self.config.scroll_child_count
    }

    /// The actions offered.
    pub fn actions(&self) -> SemanticsActions {
        self.config.effective_actions()
    }

    /// Tags from ancestors' `tags_for_children`, sorted.
    pub fn tags(&self) -> &[SemanticsTag] {
        &self.tags
    }

    /// Whether this node is merged into an ancestor and not sent on its own.
    pub fn is_merged_into_parent(&self) -> bool {
        self.merged_into_parent
    }

    /// Whether this node presents all descendants as itself.
    pub fn merge_all_descendants_into_this_node(&self) -> bool {
        self.config.is_merging_semantics_of_descendants
    }

    /// Either of the two above.
    pub fn is_part_of_node_merging(&self) -> bool {
        self.merged_into_parent || self.merge_all_descendants_into_this_node()
    }

    /// Whether the node is hidden (clipped or off screen).
    pub fn is_hidden(&self) -> bool {
        self.config.flags.contains(SemanticsFlag::IsHidden)
    }

    /// Whether the node changed since the last flush.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
}

/// The content of one node as the platform sees it, with merged
/// descendants folded in. Mirrors Flutter's `SemanticsData`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticsData {
    /// Flags.
    pub flags: SemanticsFlags,
    /// Actions.
    pub actions: SemanticsActions,
    /// Label.
    pub label: String,
    /// Value.
    pub value: String,
    /// Increased value.
    pub increased_value: String,
    /// Decreased value.
    pub decreased_value: String,
    /// Hint.
    pub hint: String,
    /// Tooltip.
    pub tooltip: String,
    /// Identifier.
    pub identifier: String,
    /// Text direction of the strings.
    pub text_direction: Option<TextDirection>,
    /// Text selection.
    pub text_selection: Option<TextSelection>,
    /// Scroll position.
    pub scroll_position: Option<f64>,
    /// Largest scroll position.
    pub scroll_extent_max: Option<f64>,
    /// Smallest scroll position.
    pub scroll_extent_min: Option<f64>,
    /// Scroll child count.
    pub scroll_child_count: Option<usize>,
    /// Scroll index.
    pub scroll_index: Option<usize>,
    /// Index among the children of the enclosing scrollable.
    pub index_in_parent: Option<usize>,
    /// Current value length.
    pub current_value_length: Option<usize>,
    /// Max value length.
    pub max_value_length: Option<usize>,
    /// Heading level, 0 for none.
    pub heading_level: u8,
    /// Role.
    pub role: SemanticsRole,
    /// Link target.
    pub link_url: Option<String>,
    /// Tags, sorted.
    pub tags: Vec<SemanticsTag>,
    /// Ids of the custom actions, sorted. See [`SemanticsUpdate::custom_actions`].
    pub custom_action_ids: Vec<u32>,
    /// Bounds in the node's coordinates.
    pub rect: Rect,
    /// Node to parent coordinates.
    pub transform: Affine,
}

impl SemanticsData {
    pub(crate) fn from_config(config: &SemanticsConfiguration) -> Self {
        Self {
            flags: config.flags,
            actions: config.effective_actions(),
            label: config.label.clone(),
            value: config.value.clone(),
            increased_value: config.increased_value.clone(),
            decreased_value: config.decreased_value.clone(),
            hint: config.hint.clone(),
            tooltip: config.tooltip.clone(),
            identifier: config.identifier.clone(),
            text_direction: config.text_direction,
            text_selection: config.text_selection,
            scroll_position: config.scroll_position,
            scroll_extent_max: config.scroll_extent_max,
            scroll_extent_min: config.scroll_extent_min,
            scroll_child_count: config.scroll_child_count,
            scroll_index: config.scroll_index,
            index_in_parent: config.index_in_parent,
            current_value_length: config.current_value_length,
            max_value_length: config.max_value_length,
            heading_level: config.heading_level,
            role: config.role,
            link_url: config.link_url.clone(),
            tags: Vec::new(),
            custom_action_ids: Vec::new(),
            rect: Rect::ZERO,
            transform: Affine::IDENTITY,
        }
    }

    /// Whether `flag` is set.
    pub fn has_flag(&self, flag: SemanticsFlag) -> bool {
        self.flags.contains(flag)
    }

    /// Whether `action` is offered.
    pub fn has_action(&self, action: SemanticsAction) -> bool {
        self.actions.contains(action)
    }
}

/// One changed node in a [`SemanticsUpdate`].
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticsNodeUpdate {
    /// The node.
    pub id: NodeId,
    /// Its content and geometry.
    pub data: SemanticsData,
    /// Children in the order a screen reader visits them. Empty for a node
    /// that merges its descendants.
    pub children_in_traversal_order: Vec<NodeId>,
    /// Children front to back (reverse paint order), for hit testing.
    pub children_in_hit_test_order: Vec<NodeId>,
}

/// The definition of a custom action, sent once per id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomActionUpdate {
    /// The id used in [`SemanticsData::custom_action_ids`] and in
    /// [`ActionArgs::CustomAction`](crate::ActionArgs::CustomAction).
    pub id: u32,
    /// The action.
    pub action: CustomSemanticsAction,
}

/// What changed since the previous [`flush`](crate::SemanticsOwner::flush).
///
/// Plain data, ready for a platform bridge. A node that is new or whose
/// content, geometry or children changed is in `nodes`, shallowest first.
/// Ids the platform knew that no longer exist (or are now merged into an
/// ancestor) are in `removed`, ascending.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticsUpdate {
    /// Changed nodes, sorted by depth, then id.
    pub nodes: Vec<SemanticsNodeUpdate>,
    /// Removed ids, ascending.
    pub removed: Vec<NodeId>,
    /// Custom actions not sent before.
    pub custom_actions: Vec<CustomActionUpdate>,
}

impl SemanticsUpdate {
    /// Whether nothing changed.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.removed.is_empty() && self.custom_actions.is_empty()
    }

    /// The update for node `id`, if it is in this update.
    pub fn node(&self, id: NodeId) -> Option<&SemanticsNodeUpdate> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The ids of the changed nodes, in update order.
    pub fn ids(&self) -> Vec<NodeId> {
        self.nodes.iter().map(|n| n.id).collect()
    }
}

/// Where an action should go, returned by
/// [`SemanticsOwner::perform_action`](crate::SemanticsOwner::perform_action).
#[derive(Clone, Debug, PartialEq)]
pub struct ActionDispatch {
    /// The source object that registered the action.
    pub source: SourceKey,
    /// The node that registered it (may differ from the node the platform
    /// named, when that node merges its descendants).
    pub node: NodeId,
    /// The action.
    pub action: SemanticsAction,
    /// The platform's argument, passed through.
    pub args: crate::types::ActionArgs,
}
