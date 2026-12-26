//! [`SemanticsOwner`]: the semantics tree, its platform ids, and diffing.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use molt_core::tree::Tree;
use molt_core::{Affine, Offset, Rect, TextDirection};

use crate::builder::{SemanticsInput, SourceKey};
use crate::compile::{CompiledNode, compile};
use crate::flags::{SemanticsAction, SemanticsFlag};
use crate::node::{
    ActionDispatch, CustomActionUpdate, NodeId, SemanticsData, SemanticsId, SemanticsNode,
    SemanticsNodeUpdate, SemanticsUpdate,
};
use crate::sort::{SortItem, traversal_order};
use crate::types::{ActionArgs, CustomSemanticsAction, SemanticsTag};

/// Owns the semantics tree.
///
/// Mirrors Flutter's `SemanticsOwner`, with the compile step of
/// `PipelineOwner.flushSemantics` folded in.
///
/// # Per frame
///
/// 1. After layout and paint, the render layer walks its tree in paint
///    order and records one [`SemanticsElement`](crate::SemanticsElement)
///    per render object into a [`SemanticsTreeBuilder`](crate::SemanticsTreeBuilder)
///    (`push` on enter, `pop` on leave), then calls `finish`.
/// 2. It passes the result to [`update`](Self::update). The owner compiles
///    it (merging, explicit nodes, blocking, clipping), reuses nodes whose
///    source key it saw before, creates and removes the rest, and marks
///    what changed.
/// 3. It calls [`flush`](Self::flush) and hands the [`SemanticsUpdate`] to
///    the platform bridge.
///
/// When the platform asks for an action, call
/// [`perform_action`](Self::perform_action) and deliver the action to the
/// returned source object.
#[derive(Debug, Default)]
pub struct SemanticsOwner {
    tree: Tree<SemanticsId, SemanticsNode>,
    root: Option<SemanticsId>,
    by_id: HashMap<NodeId, SemanticsId>,
    by_source: HashMap<SourceKey, SemanticsId>,
    next_id: u64,
    dirty: Vec<SemanticsId>,
    pending_removed: Vec<NodeId>,
    known: HashSet<NodeId>,
    custom_actions: Vec<CustomSemanticsAction>,
    custom_sent: usize,
}

impl SemanticsOwner {
    /// An owner with no tree.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            ..Self::default()
        }
    }

    /// Replaces the tree with the one described by `input`.
    ///
    /// The whole input is compiled every time; only nodes whose data
    /// actually changed are marked dirty, so [`flush`](Self::flush) stays
    /// minimal. Nodes are matched by [`SourceKey`]: a node produced by the
    /// same key as last time keeps its [`NodeId`], wherever it moved. The
    /// root node is always [`NodeId::ROOT`], whatever the root element's
    /// key. If a key occurs twice in one input, the second occurrence gets
    /// a fresh node that is not matched in later frames.
    pub fn update(&mut self, input: &SemanticsInput) {
        let compiled = compile(input);
        if compiled.is_empty() {
            return;
        }
        let children: Vec<Vec<usize>> = compiled.iter().map(|c| c.children.clone()).collect();
        let mut sids: Vec<SemanticsId> = Vec::with_capacity(compiled.len());
        let mut used_keys: HashSet<SourceKey> = HashSet::new();
        let mut visited: HashSet<SemanticsId> = HashSet::new();
        for (i, c) in compiled.into_iter().enumerate() {
            for action in &c.config.custom_actions {
                self.register_custom_action(action);
            }
            let first_use = used_keys.insert(c.key);
            let existing = if i == 0 {
                self.root
            } else if first_use {
                self.by_source
                    .get(&c.key)
                    .copied()
                    .filter(|s| Some(*s) != self.root && !visited.contains(s))
            } else {
                None
            };
            let sid = match existing.filter(|s| self.tree.contains(*s)) {
                Some(sid) => {
                    self.apply(sid, c);
                    sid
                }
                None => self.create(i == 0, first_use, c),
            };
            visited.insert(sid);
            sids.push(sid);
        }

        // Re-link children where a list changed.
        let mut changed: Vec<(SemanticsId, Vec<SemanticsId>)> = Vec::new();
        for (i, &sid) in sids.iter().enumerate() {
            let new: Vec<SemanticsId> = children
                .get(i)
                .map(|list| list.iter().filter_map(|&c| sids.get(c).copied()).collect())
                .unwrap_or_default();
            if !self.tree.children(sid).eq(new.iter().copied()) {
                changed.push((sid, new));
            }
        }
        for (sid, _) in &changed {
            let current: Vec<SemanticsId> = self.tree.children(*sid).collect();
            for c in current {
                // Cannot fail: `c` is a live child.
                let _ = self.tree.detach(c);
            }
            self.mark_dirty(*sid);
        }
        for (sid, new) in changed {
            for c in new {
                if self.tree.parent(c).is_some() {
                    let _ = self.tree.detach(c);
                }
                // Cannot fail: both are live, `c` is detached and not an ancestor of `sid`.
                let _ = self.tree.append_child(sid, c);
            }
        }

        // Remove nodes that were not produced this time.
        let stale: Vec<SemanticsId> = self
            .tree
            .iter()
            .map(|(k, _)| k)
            .filter(|k| !visited.contains(k))
            .collect();
        for &k in &stale {
            let _ = self.tree.detach(k);
        }
        for k in stale {
            if let Ok(node) = self.tree.remove(k) {
                self.by_id.remove(&node.id);
                if self.by_source.get(&node.source) == Some(&k) {
                    self.by_source.remove(&node.source);
                }
                self.pending_removed.push(node.id);
            }
        }
    }

    fn create(&mut self, is_root: bool, register: bool, c: CompiledNode) -> SemanticsId {
        let id = if is_root {
            NodeId::ROOT
        } else {
            let id = NodeId(self.next_id.max(1));
            self.next_id = id.0.saturating_add(1);
            id
        };
        let source = c.key;
        let sid = self.tree.insert(SemanticsNode {
            id,
            source,
            rect: c.rect,
            transform: c.transform,
            config: c.config,
            tags: c.tags,
            merged_into_parent: c.merged_into_parent,
            handlers: c.handlers,
            dirty: true,
        });
        self.dirty.push(sid);
        self.by_id.insert(id, sid);
        if is_root {
            self.root = Some(sid);
        } else if register {
            self.by_source.insert(source, sid);
        }
        sid
    }

    fn apply(&mut self, sid: SemanticsId, c: CompiledNode) {
        let Some(node) = self.tree.get_mut(sid) else {
            return;
        };
        let became_merged = !node.merged_into_parent && c.merged_into_parent;
        let changed = node.source != c.key
            || node.rect != c.rect
            || node.transform != c.transform
            || node.config != c.config
            || node.tags != c.tags
            || node.merged_into_parent != c.merged_into_parent
            || node.handlers != c.handlers;
        node.source = c.key;
        node.rect = c.rect;
        node.transform = c.transform;
        node.config = c.config;
        node.tags = c.tags;
        node.merged_into_parent = c.merged_into_parent;
        node.handlers = c.handlers;
        let id = node.id;
        if became_merged {
            self.pending_removed.push(id);
        }
        if changed {
            self.mark_dirty(sid);
        }
    }

    fn mark_dirty(&mut self, sid: SemanticsId) {
        if let Some(node) = self.tree.get_mut(sid)
            && !node.dirty
        {
            node.dirty = true;
            self.dirty.push(sid);
        }
    }

    fn register_custom_action(&mut self, action: &CustomSemanticsAction) -> Option<u32> {
        if let Some(i) = self.custom_actions.iter().position(|a| a == action) {
            return u32::try_from(i).ok();
        }
        let id = u32::try_from(self.custom_actions.len()).ok()?;
        self.custom_actions.push(action.clone());
        Some(id)
    }

    fn custom_action_id(&self, action: &CustomSemanticsAction) -> Option<u32> {
        self.custom_actions
            .iter()
            .position(|a| a == action)
            .and_then(|i| u32::try_from(i).ok())
    }

    /// Everything that changed since the last flush.
    ///
    /// Dirty nodes merged into an ancestor are reported through that
    /// ancestor. A second flush with no [`update`](Self::update) in between
    /// is empty.
    pub fn flush(&mut self) -> SemanticsUpdate {
        let dirty = std::mem::take(&mut self.dirty);
        let mut seen = HashSet::new();
        let mut send = Vec::new();
        for sid in dirty {
            let Some(node) = self.tree.get_mut(sid) else {
                continue;
            };
            node.dirty = false;
            let target = if node.merged_into_parent {
                self.tree
                    .ancestors(sid)
                    .find(|a| self.tree.get(*a).is_some_and(|n| !n.merged_into_parent))
            } else {
                Some(sid)
            };
            if let Some(t) = target
                && self.is_attached(t)
                && seen.insert(t)
            {
                send.push(t);
            }
        }
        let mut nodes: Vec<(usize, SemanticsNodeUpdate)> = send
            .into_iter()
            .filter_map(|sid| Some((self.tree.depth(sid), self.node_update(sid)?)))
            .collect();
        nodes.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        for (_, n) in &nodes {
            self.known.insert(n.id);
        }
        let mut removed: Vec<NodeId> = std::mem::take(&mut self.pending_removed)
            .into_iter()
            .filter(|id| self.known.contains(id) && !self.is_visible(*id))
            .collect();
        removed.sort_unstable();
        removed.dedup();
        for id in &removed {
            self.known.remove(id);
        }
        let custom_actions = self
            .custom_actions
            .iter()
            .enumerate()
            .skip(self.custom_sent)
            .filter_map(|(i, a)| {
                Some(CustomActionUpdate {
                    id: u32::try_from(i).ok()?,
                    action: a.clone(),
                })
            })
            .collect();
        self.custom_sent = self.custom_actions.len();
        SemanticsUpdate {
            nodes: nodes.into_iter().map(|(_, n)| n).collect(),
            removed,
            custom_actions,
        }
    }

    fn is_attached(&self, sid: SemanticsId) -> bool {
        self.root.is_some() && self.tree.contains(sid) && self.tree.root_of(sid) == self.root
    }

    /// Whether the platform should know node `id`: it exists, is attached
    /// to the root and is not merged into an ancestor.
    pub fn is_visible(&self, id: NodeId) -> bool {
        self.by_id.get(&id).is_some_and(|&sid| {
            self.is_attached(sid) && self.tree.get(sid).is_some_and(|n| !n.merged_into_parent)
        })
    }

    fn node_update(&self, sid: SemanticsId) -> Option<SemanticsNodeUpdate> {
        let node = self.tree.get(sid)?;
        let data = self.data_of(sid)?;
        let (traversal, hit_test) =
            if node.merge_all_descendants_into_this_node() || self.tree.child_count(sid) == 0 {
                (Vec::new(), Vec::new())
            } else {
                (
                    self.traversal_order_of(sid)
                        .into_iter()
                        .filter_map(|k| self.id_of(k))
                        .collect(),
                    self.tree
                        .children(sid)
                        .rev()
                        .filter_map(|k| self.id_of(k))
                        .collect(),
                )
            };
        Some(SemanticsNodeUpdate {
            id: node.id,
            data,
            children_in_traversal_order: traversal,
            children_in_hit_test_order: hit_test,
        })
    }

    fn id_of(&self, sid: SemanticsId) -> Option<NodeId> {
        self.tree.get(sid).map(|n| n.id)
    }

    fn data_of(&self, sid: SemanticsId) -> Option<SemanticsData> {
        let node = self.tree.get(sid)?;
        let mut config = node.config.clone();
        let mut tags = node.tags.clone();
        if node.merge_all_descendants_into_this_node() {
            for d in self.tree.descendants(sid).skip(1) {
                if let Some(dn) = self.tree.get(d) {
                    config.absorb(&dn.config);
                    tags.extend(dn.tags.iter().cloned());
                }
            }
        }
        tags.sort();
        tags.dedup();
        let mut data = SemanticsData::from_config(&config);
        data.tags = tags;
        let mut ids: Vec<u32> = config
            .custom_actions
            .iter()
            .filter_map(|a| self.custom_action_id(a))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        data.custom_action_ids = ids;
        data.rect = node.rect;
        data.transform = node.transform;
        Some(data)
    }

    fn inherited_text_direction(&self, sid: SemanticsId) -> Option<TextDirection> {
        std::iter::once(sid)
            .chain(self.tree.ancestors(sid))
            .find_map(|k| self.tree.get(k).and_then(|n| n.config.text_direction))
    }

    fn traversal_order_of(&self, sid: SemanticsId) -> Vec<SemanticsId> {
        let kids: Vec<(SemanticsId, &SemanticsNode)> = self
            .tree
            .children(sid)
            .filter_map(|k| Some((k, self.tree.get(k)?)))
            .collect();
        let items: Vec<SortItem<'_>> = kids
            .iter()
            .map(|(_, n)| SortItem {
                rect: n.rect,
                transform: n.transform,
                sort_key: n.config.sort_key.as_ref(),
            })
            .collect();
        traversal_order(&items, self.inherited_text_direction(sid))
            .into_iter()
            .filter_map(|i| kids.get(i).map(|(k, _)| *k))
            .collect()
    }

    /// Resolves which source object should handle `action` sent by the
    /// platform to node `id`.
    ///
    /// Returns `None` for an unknown node or an action nobody handles. When
    /// the node itself does not handle the action and it takes part in
    /// merging, its descendants are searched in pre-order and the first
    /// that handles it wins (Flutter's `_getSemanticsActionHandlerForId`).
    /// For [`SemanticsAction::CustomAction`], `args` must be
    /// [`ActionArgs::CustomAction`] with an id from
    /// [`SemanticsUpdate::custom_actions`]. An unhandled
    /// [`SemanticsAction::ShowOnScreen`] goes to the node's own source, as
    /// Flutter's default `showOnScreen` does.
    pub fn perform_action(
        &self,
        id: NodeId,
        action: SemanticsAction,
        args: ActionArgs,
    ) -> Option<ActionDispatch> {
        let sid = *self.by_id.get(&id)?;
        let node = self.tree.get(sid)?;
        let custom = if action == SemanticsAction::CustomAction {
            let ActionArgs::CustomAction(cid) = &args else {
                return None;
            };
            Some(self.custom_actions.get(usize::try_from(*cid).ok()?)?)
        } else {
            None
        };
        let handler = |n: &SemanticsNode| match custom {
            Some(c) => n.handlers.custom_handler(c),
            None => n.handlers.handler(action),
        };
        let mut found = handler(node).map(|k| (k, node.id));
        if found.is_none() && node.is_part_of_node_merging() {
            found = self
                .tree
                .descendants(sid)
                .skip(1)
                .filter_map(|d| self.tree.get(d))
                .find_map(|d| handler(d).map(|k| (k, d.id)));
        }
        if found.is_none() && action == SemanticsAction::ShowOnScreen {
            found = Some((node.source, node.id));
        }
        found.map(|(source, node)| ActionDispatch {
            source,
            node,
            action,
            args,
        })
    }

    // Queries.

    /// The arena holding the nodes. Children are in paint order.
    pub fn tree(&self) -> &Tree<SemanticsId, SemanticsNode> {
        &self.tree
    }

    /// The root's arena key, once a tree was built.
    pub fn root(&self) -> Option<SemanticsId> {
        self.root
    }

    /// Number of nodes, including ones merged into an ancestor.
    pub fn len(&self) -> usize {
        self.tree.len()
    }

    /// Whether there are no nodes.
    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }

    /// The arena key of node `id`.
    pub fn semantics_id(&self, id: NodeId) -> Option<SemanticsId> {
        self.by_id.get(&id).copied()
    }

    /// Node `id`.
    pub fn node(&self, id: NodeId) -> Option<&SemanticsNode> {
        self.tree.get(*self.by_id.get(&id)?)
    }

    /// The node produced by source object `key`.
    pub fn node_by_source(&self, key: SourceKey) -> Option<&SemanticsNode> {
        let root = self
            .root
            .and_then(|r| self.tree.get(r))
            .filter(|r| r.source == key);
        root.or_else(|| self.tree.get(*self.by_source.get(&key)?))
    }

    /// The parent of node `id`.
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.id_of(self.tree.parent(self.semantics_id(id)?)?)
    }

    /// The children of node `id`, in paint order.
    pub fn children(&self, id: NodeId) -> Vec<NodeId> {
        self.semantics_id(id)
            .map(|sid| self.tree.children(sid).filter_map(|k| self.id_of(k)).collect())
            .unwrap_or_default()
    }

    /// The children of node `id`, in traversal order (merged children too).
    pub fn traversal_children(&self, id: NodeId) -> Vec<NodeId> {
        self.semantics_id(id)
            .map(|sid| {
                self.traversal_order_of(sid)
                    .into_iter()
                    .filter_map(|k| self.id_of(k))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The ancestors of node `id`, nearest first.
    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        self.semantics_id(id)
            .map(|sid| self.tree.ancestors(sid).filter_map(|k| self.id_of(k)).collect())
            .unwrap_or_default()
    }

    /// The data the platform sees for node `id`, merged descendants folded in.
    pub fn data(&self, id: NodeId) -> Option<SemanticsData> {
        self.data_of(self.semantics_id(id)?)
    }

    /// The first visible node in pre-order whose (merged) label is `label`.
    pub fn find_by_label(&self, label: &str) -> Option<NodeId> {
        let root = self.root?;
        self.tree
            .descendants(root)
            .filter(|&k| self.tree.get(k).is_some_and(|n| !n.merged_into_parent))
            .find(|&k| self.data_of(k).is_some_and(|d| d.label == label))
            .and_then(|k| self.id_of(k))
    }

    /// Maps node `id`'s coordinates to the coordinates the root's transform
    /// maps into (the platform's).
    pub fn global_transform(&self, id: NodeId) -> Option<Affine> {
        let sid = self.semantics_id(id)?;
        let mut t = Affine::IDENTITY;
        for k in std::iter::once(sid).chain(self.tree.ancestors(sid)) {
            t = self.tree.get(k)?.transform * t;
        }
        Some(t)
    }

    /// The bounding box of node `id` in platform coordinates.
    pub fn global_rect(&self, id: NodeId) -> Option<Rect> {
        let node = self.node(id)?;
        Some(self.global_transform(id)?.transform_rect_bbox(node.rect))
    }

    /// The front-most visible node under `point`, given in platform
    /// coordinates (the space the root's transform maps into).
    ///
    /// For explore-by-touch. Walks down from the root, testing children in
    /// hit-test order (front to back) and skipping hidden nodes and nodes
    /// merged into an ancestor. A node none of whose children contain the
    /// point is the answer. `None` if the point is outside the root or a
    /// transform on the way is not invertible.
    pub fn node_at_point(&self, point: Offset) -> Option<NodeId> {
        let mut current = self.root?;
        let root = self.tree.get(current)?;
        let mut local = root.transform.inverse()?.transform_point(point);
        if !root.rect.contains(local) {
            return None;
        }
        loop {
            let node = self.tree.get(current)?;
            if node.merge_all_descendants_into_this_node() {
                return Some(node.id);
            }
            let next = self.tree.children(current).rev().find_map(|c| {
                let child = self.tree.get(c)?;
                if child.merged_into_parent || child.is_hidden() {
                    return None;
                }
                let p = child.transform.inverse()?.transform_point(local);
                child.rect.contains(p).then_some((c, p))
            });
            match next {
                Some((c, p)) => {
                    current = c;
                    local = p;
                }
                None => return Some(node.id),
            }
        }
    }

    /// A text dump of the tree in traversal order, like Flutter's
    /// `debugDumpSemanticsTree`. Shows every node, including ones merged
    /// into an ancestor, with the node's own properties.
    pub fn debug_dump(&self) -> String {
        enum Item {
            Node(SemanticsId, String, String),
            Line(String),
        }
        let mut out = String::new();
        let Some(root) = self.root else {
            out.push_str("<no semantics tree>\n");
            return out;
        };
        let mut stack = vec![Item::Node(root, String::new(), " ".to_owned())];
        while let Some(item) = stack.pop() {
            let (sid, header, prefix) = match item {
                Item::Line(line) => {
                    let _ = writeln!(out, "{line}");
                    continue;
                }
                Item::Node(sid, header, prefix) => (sid, header, prefix),
            };
            let Some(node) = self.tree.get(sid) else { continue };
            let kids = self.traversal_order_of(sid);
            let _ = writeln!(out, "{header}SemanticsNode#{}", node.id);
            let prop_prefix = format!("{prefix}{}", if kids.is_empty() { "  " } else { "│ " });
            for line in describe(node) {
                let _ = writeln!(out, "{}", format!("{prop_prefix}{line}").trim_end());
            }
            if !kids.is_empty() {
                let _ = writeln!(out, "{}", format!("{prefix}│").trim_end());
            }
            let count = kids.len();
            for (i, k) in kids.into_iter().enumerate().rev() {
                let last = i + 1 == count;
                if !last {
                    // A connector line between sibling subtrees.
                    stack.push(Item::Line(format!("{prefix}│")));
                }
                stack.push(Item::Node(
                    k,
                    format!("{prefix}{}", if last { "└─" } else { "├─" }),
                    format!("{prefix}{}", if last { "  " } else { "│ " }),
                ));
            }
        }
        out
    }
}

fn fmt_rect(r: Rect) -> String {
    format!(
        "Rect.fromLTRB({:.1}, {:.1}, {:.1}, {:.1})",
        r.left, r.top, r.right, r.bottom
    )
}

/// The property lines of one node, after Flutter's `debugFillProperties`.
#[allow(clippy::too_many_lines)]
fn describe(node: &SemanticsNode) -> Vec<String> {
    let mut lines = Vec::new();
    let t = node.transform;
    let [a, b, c, d, e, f] = t.coeffs();
    if let Some(offset) = t.is_translation() {
        lines.push(fmt_rect(node.rect.shift(offset)));
    } else if a == d && b == 0.0 && c == 0.0 && e == 0.0 && f == 0.0 {
        lines.push(format!("{} scaled by {a:.1}x", fmt_rect(node.rect)));
    } else {
        lines.push(format!(
            "{} with transform [{a:.1}, {b:.1}, {c:.1}, {d:.1}, {e:.1}, {f:.1}]",
            fmt_rect(node.rect)
        ));
    }
    if node.merge_all_descendants_into_this_node() {
        lines.push("merge boundary".to_owned());
    }
    if node.merged_into_parent {
        lines.push("merged up".to_owned());
    }
    let cfg = &node.config;
    if !node.tags.is_empty() {
        let tags: Vec<&str> = node.tags.iter().map(SemanticsTag::name).collect();
        lines.push(format!("tags: {}", tags.join(", ")));
    }
    let mut actions: Vec<&str> = node.actions().iter().map(SemanticsAction::name).collect();
    actions.sort_unstable();
    if !actions.is_empty() {
        lines.push(format!("actions: {}", actions.join(", ")));
    }
    let custom: Vec<&str> = cfg
        .custom_actions
        .iter()
        .map(|a| {
            if a.label.is_empty() {
                a.hint.as_str()
            } else {
                a.label.as_str()
            }
        })
        .collect();
    if !custom.is_empty() {
        lines.push(format!("customActions: {}", custom.join(", ")));
    }
    let flags: Vec<&str> = cfg.flags.iter().map(SemanticsFlag::name).collect();
    if !flags.is_empty() {
        lines.push(format!("flags: {}", flags.join(", ")));
    }
    for (name, value) in [
        ("identifier", &cfg.identifier),
        ("label", &cfg.label),
        ("value", &cfg.value),
        ("increasedValue", &cfg.increased_value),
        ("decreasedValue", &cfg.decreased_value),
        ("hint", &cfg.hint),
        ("tooltip", &cfg.tooltip),
    ] {
        if !value.is_empty() {
            lines.push(format!("{name}: {value:?}"));
        }
    }
    if let Some(dir) = cfg.text_direction {
        lines.push(format!(
            "textDirection: {}",
            match dir {
                TextDirection::Ltr => "ltr",
                TextDirection::Rtl => "rtl",
            }
        ));
    }
    if cfg.role != crate::types::SemanticsRole::None {
        lines.push(format!("role: {}", cfg.role.name()));
    }
    if let Some(key) = &cfg.sort_key {
        match &key.name {
            Some(name) => lines.push(format!(
                "sortKey: OrdinalSortKey(name: {name:?}, order: {:.1})",
                key.order
            )),
            None => lines.push(format!("sortKey: OrdinalSortKey(order: {:.1})", key.order)),
        }
    }
    if let Some(sel) = cfg.text_selection {
        lines.push(format!("text selection: [{}, {}]", sel.base, sel.extent));
    }
    if let Some(n) = cfg.scroll_child_count {
        lines.push(format!("scrollChildren: {n}"));
    }
    if let Some(n) = cfg.scroll_index {
        lines.push(format!("scrollIndex: {n}"));
    }
    if let Some(n) = cfg.index_in_parent {
        lines.push(format!("indexInParent: {n}"));
    }
    for (name, value) in [
        ("scrollExtentMin", cfg.scroll_extent_min),
        ("scrollPosition", cfg.scroll_position),
        ("scrollExtentMax", cfg.scroll_extent_max),
    ] {
        if let Some(v) = value {
            lines.push(format!("{name}: {v:.1}"));
        }
    }
    if cfg.heading_level != 0 {
        lines.push(format!("headingLevel: {}", cfg.heading_level));
    }
    lines
}
