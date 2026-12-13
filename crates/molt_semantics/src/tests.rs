//! Tests of the builder, compile step and owner together.

use molt_core::{Affine, Offset, Rect, TextDirection};

use crate::*;

const ROOT_KEY: SourceKey = 1;

fn el(key: SourceKey, x: f64, y: f64, w: f64, h: f64) -> SemanticsElement {
    SemanticsElement::new(key, Rect::from_ltwh(0.0, 0.0, w, h)).with_offset(Offset::new(x, y))
}

fn text(key: SourceKey, x: f64, y: f64, label: &str) -> SemanticsElement {
    el(key, x, y, 50.0, 20.0).with_config(SemanticsConfiguration::new().with_label(label))
}

fn button_config() -> SemanticsConfiguration {
    SemanticsConfiguration::new()
        .boundary()
        .with_flag(SemanticsFlag::IsButton)
        .with_action(SemanticsAction::Tap)
}

fn root_with(direction: Option<TextDirection>) -> SemanticsElement {
    let mut config = SemanticsConfiguration::new();
    config.text_direction = direction;
    SemanticsElement::new(ROOT_KEY, Rect::from_ltwh(0.0, 0.0, 800.0, 600.0)).with_config(config)
}

/// Builds an input with an LTR root of 800x600; `f` adds the children.
fn build(f: impl FnOnce(&mut SemanticsTreeBuilder)) -> SemanticsInput {
    build_with_root(root_with(Some(TextDirection::Ltr)), f)
}

fn build_with_root(root: SemanticsElement, f: impl FnOnce(&mut SemanticsTreeBuilder)) -> SemanticsInput {
    let mut b = SemanticsTreeBuilder::new();
    b.push(root);
    f(&mut b);
    b.pop();
    b.finish().unwrap()
}

fn owner_for(input: &SemanticsInput) -> SemanticsOwner {
    let mut owner = SemanticsOwner::new();
    owner.update(input);
    owner
}

fn sources(owner: &SemanticsOwner, ids: &[NodeId]) -> Vec<SourceKey> {
    ids.iter().map(|id| owner.node(*id).unwrap().source()).collect()
}

fn id_of(owner: &SemanticsOwner, key: SourceKey) -> NodeId {
    owner.node_by_source(key).unwrap().id()
}

fn button_with_text() -> SemanticsInput {
    build(|b| {
        b.push(el(2, 10.0, 10.0, 100.0, 40.0).with_config(button_config()));
        b.leaf(text(3, 0.0, 0.0, "OK"));
        b.pop();
    })
}

#[test]
fn button_with_text_child_becomes_one_node() {
    let mut owner = owner_for(&button_with_text());
    assert_eq!(owner.len(), 2);
    let update = owner.flush();
    assert_eq!(update.ids(), [NodeId::ROOT, NodeId(1)]);
    let root = update.node(NodeId::ROOT).unwrap();
    assert_eq!(root.children_in_traversal_order, [NodeId(1)]);
    assert_eq!(root.data.rect, Rect::from_ltwh(0.0, 0.0, 800.0, 600.0));
    let button = update.node(NodeId(1)).unwrap();
    assert_eq!(button.data.label, "OK");
    assert_eq!(button.data.flags, SemanticsFlag::IsButton.into());
    assert_eq!(button.data.actions, SemanticsAction::Tap.into());
    assert_eq!(button.data.rect, Rect::from_ltwh(0.0, 0.0, 100.0, 40.0));
    assert_eq!(button.data.transform, Affine::translate(Offset::new(10.0, 10.0)));
    assert!(button.children_in_traversal_order.is_empty());
    let dispatch = owner
        .perform_action(NodeId(1), SemanticsAction::Tap, ActionArgs::None)
        .unwrap();
    assert_eq!(
        dispatch,
        ActionDispatch {
            source: 2,
            node: NodeId(1),
            action: SemanticsAction::Tap,
            args: ActionArgs::None
        }
    );
    assert_eq!(
        owner.perform_action(NodeId(1), SemanticsAction::LongPress, ActionArgs::None),
        None
    );
    assert_eq!(
        owner.perform_action(NodeId(99), SemanticsAction::Tap, ActionArgs::None),
        None
    );
}

#[test]
fn children_of_root_are_always_explicit() {
    let owner = owner_for(&build(|b| {
        b.leaf(text(2, 0.0, 0.0, "a"));
        b.leaf(text(3, 0.0, 30.0, "b"));
    }));
    assert_eq!(sources(&owner, &owner.children(NodeId::ROOT)), [2, 3]);
    assert_eq!(owner.node(NodeId::ROOT).unwrap().label(), "");
}

#[test]
fn non_boundary_labels_merge_into_annotated_ancestor() {
    // Container boundary > plain wrapper > two texts: both texts merge into
    // the container's node, joined in paint order.
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 200.0, 100.0).with_config(SemanticsConfiguration::new().boundary()));
        b.push(el(3, 0.0, 0.0, 200.0, 100.0));
        b.leaf(text(4, 0.0, 0.0, "Hello"));
        b.leaf(text(5, 0.0, 30.0, "World"));
        b.pop();
        b.pop();
    }));
    assert_eq!(owner.len(), 2);
    let node = owner.node_by_source(2).unwrap();
    assert_eq!(node.label(), "Hello\nWorld");
    assert!(
        owner
            .tree()
            .children(owner.semantics_id(node.id()).unwrap())
            .next()
            .is_none()
    );
}

#[test]
fn incompatible_siblings_become_their_own_nodes() {
    let tap = |key, y| {
        el(key, 0.0, y, 100.0, 20.0).with_config(
            SemanticsConfiguration::new()
                .with_action(SemanticsAction::Tap)
                .with_label(format!("item {key}")),
        )
    };
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 200.0, 100.0).with_config(SemanticsConfiguration::new().boundary()));
        b.leaf(tap(3, 0.0));
        b.leaf(tap(4, 40.0));
        b.leaf(text(5, 0.0, 80.0, "caption"));
        b.pop();
    }));
    let container = id_of(&owner, 2);
    // The two tappable items conflict and get nodes; the caption merges up.
    assert_eq!(sources(&owner, &owner.children(container)), [3, 4]);
    assert_eq!(owner.node(container).unwrap().label(), "caption");
}

#[test]
fn child_incompatible_with_parent_becomes_explicit() {
    // A tappable boundary with a tappable child: the child cannot merge.
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 200.0, 100.0).with_config(button_config()));
        b.leaf(
            el(3, 0.0, 0.0, 50.0, 50.0).with_config(
                SemanticsConfiguration::new()
                    .with_action(SemanticsAction::Tap)
                    .with_label("inner"),
            ),
        );
        b.pop();
    }));
    let outer = id_of(&owner, 2);
    assert_eq!(sources(&owner, &owner.children(outer)), [3]);
    assert_eq!(owner.node(outer).unwrap().label(), "");
}

#[test]
fn merge_semantics_folds_descendant_nodes() {
    let merge = SemanticsConfiguration {
        is_semantic_boundary: true,
        is_merging_semantics_of_descendants: true,
        ..Default::default()
    };
    let checkbox = SemanticsConfiguration::new()
        .boundary()
        .with_flag(SemanticsFlag::HasCheckedState)
        .with_flag(SemanticsFlag::IsChecked)
        .with_action(SemanticsAction::Tap);
    let mut owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 300.0, 50.0).with_config(merge));
        b.leaf(text(3, 0.0, 0.0, "Remember me"));
        b.leaf(el(4, 250.0, 0.0, 40.0, 40.0).with_config(checkbox));
        b.pop();
    }));
    assert_eq!(owner.len(), 3);
    let merged = id_of(&owner, 2);
    let check = id_of(&owner, 4);
    assert!(owner.node(check).unwrap().is_merged_into_parent());
    assert!(owner.node(merged).unwrap().merge_all_descendants_into_this_node());
    assert!(!owner.is_visible(check));

    let update = owner.flush();
    // The checkbox node exists but is never sent.
    assert_eq!(update.ids(), [NodeId::ROOT, merged]);
    let node = update.node(merged).unwrap();
    assert_eq!(node.data.label, "Remember me");
    assert_eq!(
        node.data.flags,
        SemanticsFlag::HasCheckedState | SemanticsFlag::IsChecked
    );
    assert_eq!(node.data.actions, SemanticsAction::Tap.into());
    assert!(node.children_in_traversal_order.is_empty());
    assert!(node.children_in_hit_test_order.is_empty());

    // The tap on the merged node goes to the checkbox that registered it.
    let dispatch = owner
        .perform_action(merged, SemanticsAction::Tap, ActionArgs::None)
        .unwrap();
    assert_eq!((dispatch.source, dispatch.node), (4, check));
    assert_eq!(owner.find_by_label("Remember me"), Some(merged));
    // The point inside the checkbox resolves to the merged node.
    assert_eq!(owner.node_at_point(Offset::new(260.0, 10.0)), Some(merged));
}

#[test]
fn merged_node_routes_each_action_to_first_registrant_in_preorder() {
    let merge = SemanticsConfiguration {
        is_semantic_boundary: true,
        is_merging_semantics_of_descendants: true,
        ..Default::default()
    };
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 300.0, 100.0).with_config(merge));
        b.push(el(3, 0.0, 0.0, 100.0, 40.0).with_config(button_config()));
        b.leaf(
            el(4, 0.0, 0.0, 50.0, 20.0).with_config(
                SemanticsConfiguration::new()
                    .boundary()
                    .with_action(SemanticsAction::LongPress),
            ),
        );
        b.pop();
        b.leaf(el(5, 0.0, 50.0, 100.0, 40.0).with_config(button_config()));
        b.pop();
    }));
    let merged = id_of(&owner, 2);
    let route = |a| {
        owner
            .perform_action(merged, a, ActionArgs::None)
            .map(|d| d.source)
    };
    assert_eq!(route(SemanticsAction::Tap), Some(3));
    assert_eq!(route(SemanticsAction::LongPress), Some(4));
    assert_eq!(route(SemanticsAction::Increase), None);
    // ShowOnScreen falls back to the node's own source.
    assert_eq!(route(SemanticsAction::ShowOnScreen), Some(2));
    // Data folds the descendants: both buttons share the flag.
    let data = owner.data(merged).unwrap();
    assert_eq!(data.actions, SemanticsAction::Tap | SemanticsAction::LongPress);
    assert_eq!(data.flags, SemanticsFlag::IsButton.into());
}

#[test]
fn non_boundary_action_routes_to_its_source() {
    // The tap handler sits on a non-boundary child (GestureDetector under
    // a Semantics container): the merged node routes the tap there.
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 100.0, 40.0).with_config(SemanticsConfiguration::new().boundary()));
        b.leaf(
            el(3, 0.0, 0.0, 100.0, 40.0).with_config(
                SemanticsConfiguration::new()
                    .with_action(SemanticsAction::Tap)
                    .with_label("Go"),
            ),
        );
        b.pop();
    }));
    let node = id_of(&owner, 2);
    assert_eq!(owner.len(), 2);
    let d = owner
        .perform_action(node, SemanticsAction::Tap, ActionArgs::None)
        .unwrap();
    assert_eq!((d.source, d.node), (3, node));
}

#[test]
fn custom_actions_get_ids_and_route() {
    let mut config = button_config();
    config.add_custom_action(CustomSemanticsAction::new("Archive"));
    let mut owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 100.0, 40.0).with_config(config));
        b.leaf(text(3, 0.0, 0.0, "Mail"));
        b.pop();
    }));
    let update = owner.flush();
    assert_eq!(
        update.custom_actions,
        [CustomActionUpdate {
            id: 0,
            action: CustomSemanticsAction::new("Archive")
        }]
    );
    let node = id_of(&owner, 2);
    assert_eq!(update.node(node).unwrap().data.custom_action_ids, [0]);
    let d = owner
        .perform_action(node, SemanticsAction::CustomAction, ActionArgs::CustomAction(0))
        .unwrap();
    assert_eq!(d.source, 2);
    assert_eq!(
        owner.perform_action(node, SemanticsAction::CustomAction, ActionArgs::CustomAction(7)),
        None
    );
    assert_eq!(
        owner.perform_action(node, SemanticsAction::CustomAction, ActionArgs::None),
        None
    );
    // Sent once.
    assert!(owner.flush().custom_actions.is_empty());
}

#[test]
fn exclude_semantics_drops_descendants() {
    let owner = owner_for(&build(|b| {
        b.push(el(2, 10.0, 10.0, 100.0, 40.0).with_config(button_config()));
        b.push(el(3, 0.0, 0.0, 100.0, 40.0).excluding_descendants());
        b.leaf(text(4, 0.0, 0.0, "Hidden label"));
        b.leaf(el(5, 0.0, 0.0, 10.0, 10.0).with_config(button_config()));
        b.pop();
        b.pop();
    }));
    assert_eq!(owner.len(), 2);
    let button = owner.node_by_source(2).unwrap();
    assert_eq!(button.label(), "");
    assert!(owner.node_by_source(5).is_none());
}

#[test]
fn explicit_child_nodes_keep_children_separate() {
    let list = SemanticsConfiguration {
        is_semantic_boundary: true,
        explicit_child_nodes: true,
        label: "Inbox".into(),
        ..Default::default()
    };
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 300.0, 300.0).with_config(list));
        b.leaf(text(3, 0.0, 0.0, "first"));
        b.leaf(text(4, 0.0, 50.0, "second"));
        b.pop();
    }));
    let list = id_of(&owner, 2);
    assert_eq!(owner.node(list).unwrap().label(), "Inbox");
    let kids = owner.children(list);
    assert_eq!(sources(&owner, &kids), [3, 4]);
    assert_eq!(owner.node(kids[1]).unwrap().label(), "second");
}

#[test]
fn blocking_drops_previously_painted_siblings() {
    let barrier = SemanticsConfiguration {
        is_semantic_boundary: true,
        is_blocking_semantics_of_previously_painted_nodes: true,
        label: "Dialog".into(),
        ..Default::default()
    };
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 800.0, 600.0).with_config(SemanticsConfiguration::new().boundary()));
        b.leaf(text(3, 0.0, 0.0, "behind 1"));
        b.leaf(el(4, 0.0, 100.0, 100.0, 40.0).with_config(button_config()));
        b.leaf(el(5, 100.0, 100.0, 400.0, 300.0).with_config(barrier));
        b.leaf(text(6, 0.0, 500.0, "after"));
        b.pop();
    }));
    let stack = id_of(&owner, 2);
    assert_eq!(sources(&owner, &owner.children(stack)), [5]);
    // The text after the barrier merges into the stack's node; the one
    // before it is gone.
    assert_eq!(owner.node(stack).unwrap().label(), "after");
    assert!(owner.node_by_source(4).is_none());
}

#[test]
fn blocking_propagates_through_non_boundary_parents() {
    let barrier = SemanticsConfiguration {
        is_semantic_boundary: true,
        is_blocking_semantics_of_previously_painted_nodes: true,
        label: "Dialog".into(),
        ..Default::default()
    };
    let owner = owner_for(&build(|b| {
        b.leaf(el(2, 0.0, 0.0, 100.0, 40.0).with_config(button_config()));
        // A plain wrapper around the barrier: it drops its own previous
        // siblings too, because it is not a boundary.
        b.push(el(3, 0.0, 0.0, 800.0, 600.0));
        b.leaf(el(4, 100.0, 100.0, 400.0, 300.0).with_config(barrier));
        b.pop();
    }));
    assert_eq!(sources(&owner, &owner.children(NodeId::ROOT)), [4]);
}

#[test]
fn blocked_user_actions_are_not_offered() {
    let ignore = SemanticsConfiguration {
        is_blocking_user_actions: true,
        ..Default::default()
    };
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 300.0, 300.0).with_config(ignore));
        b.push(el(3, 0.0, 0.0, 100.0, 40.0).with_config(button_config()));
        b.leaf(text(4, 0.0, 0.0, "Disabled"));
        b.pop();
        b.pop();
    }));
    let button = id_of(&owner, 3);
    let node = owner.node(button).unwrap();
    assert_eq!(node.label(), "Disabled");
    assert!(node.actions().is_empty());
    assert_eq!(
        owner.perform_action(button, SemanticsAction::Tap, ActionArgs::None),
        None
    );
}

#[test]
fn clipping_marks_hidden_and_drops_offscreen() {
    // A viewport that paints 100x100 but keeps semantics for 100x200 (its
    // cache extent).
    let viewport = el(2, 0.0, 0.0, 100.0, 100.0)
        .with_config(SemanticsConfiguration::new().boundary().with_label("list"))
        .with_paint_clip(Rect::from_ltwh(0.0, 0.0, 100.0, 100.0))
        .with_semantics_clip(Rect::from_ltwh(0.0, 0.0, 100.0, 200.0));
    let item = |key, y| {
        el(key, 0.0, y, 100.0, 60.0).with_config(SemanticsConfiguration::new().boundary().with_label("item"))
    };
    let owner = owner_for(&build(|b| {
        b.push(viewport);
        b.leaf(item(3, 0.0)); // fully visible
        b.leaf(item(4, 60.0)); // partly painted
        b.leaf(item(5, 120.0)); // in the cache extent only
        b.leaf(item(6, 250.0)); // outside both clips
        b.pop();
    }));
    let vp = id_of(&owner, 2);
    assert_eq!(sources(&owner, &owner.children(vp)), [3, 4, 5]);
    let n3 = owner.node_by_source(3).unwrap();
    let n4 = owner.node_by_source(4).unwrap();
    let n5 = owner.node_by_source(5).unwrap();
    assert!(!n3.is_hidden());
    assert!(!n4.is_hidden());
    assert_eq!(n4.rect(), Rect::from_ltwh(0.0, 0.0, 100.0, 40.0));
    assert!(n5.is_hidden());
    assert_eq!(n5.rect(), Rect::from_ltwh(0.0, 0.0, 100.0, 60.0));
    assert!(owner.node_by_source(6).is_none());
    // Hidden nodes are skipped by node_at_point.
    assert_eq!(owner.node_at_point(Offset::new(50.0, 130.0)), Some(NodeId::ROOT));
}

#[test]
fn paint_clip_alone_drops_clipped_nodes() {
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 100.0, 100.0).with_paint_clip(Rect::from_ltwh(0.0, 0.0, 100.0, 100.0)));
        b.leaf(text(3, 0.0, 10.0, "in"));
        b.leaf(text(4, 0.0, 200.0, "out"));
        b.pop();
    }));
    assert_eq!(sources(&owner, &owner.children(NodeId::ROOT)), [3]);
}

#[test]
fn zero_size_node_is_dropped() {
    let owner = owner_for(&build(|b| {
        b.leaf(el(2, 0.0, 0.0, 0.0, 0.0).with_config(SemanticsConfiguration::new().with_label("empty")));
    }));
    assert_eq!(owner.len(), 1);
}

#[test]
fn tags_reach_descendant_nodes() {
    let tag = SemanticsTag::new_static("pinned");
    let viewport = SemanticsConfiguration {
        is_semantic_boundary: true,
        tags_for_children: vec![tag.clone()],
        ..Default::default()
    };
    let owner = owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 100.0, 100.0).with_config(viewport));
        b.leaf(
            text(3, 0.0, 0.0, "header").with_config(SemanticsConfiguration::new().boundary().with_label("h")),
        );
        b.pop();
    }));
    assert_eq!(owner.node_by_source(2).unwrap().tags(), &[] as &[SemanticsTag]);
    assert_eq!(
        owner.node_by_source(3).unwrap().tags(),
        std::slice::from_ref(&tag)
    );
    assert_eq!(owner.data(id_of(&owner, 3)).unwrap().tags, [tag]);
}

fn three_texts(order: [(SourceKey, f64); 3]) -> SemanticsInput {
    build(|b| {
        for (key, x) in order {
            b.leaf(text(key, x, 0.0, &format!("t{key}")));
        }
    })
}

#[test]
fn ids_are_stable_when_children_are_reordered() {
    let mut owner = owner_for(&three_texts([(10, 0.0), (11, 100.0), (12, 200.0)]));
    let first = owner.flush();
    assert_eq!(first.ids(), [NodeId(0), NodeId(1), NodeId(2), NodeId(3)]);
    let ids: Vec<NodeId> = [10, 11, 12].iter().map(|&k| id_of(&owner, k)).collect();

    // Same geometry, different paint order.
    owner.update(&three_texts([(12, 200.0), (10, 0.0), (11, 100.0)]));
    let again: Vec<NodeId> = [10, 11, 12].iter().map(|&k| id_of(&owner, k)).collect();
    assert_eq!(ids, again);
    let second = owner.flush();
    // Only the root's child list changed.
    assert_eq!(second.ids(), [NodeId::ROOT]);
    assert!(second.removed.is_empty());
    let root = second.node(NodeId::ROOT).unwrap();
    assert_eq!(
        root.children_in_traversal_order,
        [NodeId(1), NodeId(2), NodeId(3)]
    );
    assert_eq!(root.children_in_hit_test_order, [NodeId(2), NodeId(1), NodeId(3)]);
}

#[test]
fn node_keeps_id_when_moving_to_another_parent() {
    let group = |key| el(key, 0.0, 0.0, 400.0, 100.0).with_config(SemanticsConfiguration::new().boundary());
    let input = |in_first: bool| {
        build(|b| {
            b.push(group(2));
            if in_first {
                b.leaf(el(4, 0.0, 0.0, 50.0, 50.0).with_config(button_config().with_label("x")));
            }
            b.pop();
            b.push(group(3).with_offset(Offset::new(0.0, 200.0)));
            if !in_first {
                b.leaf(el(4, 0.0, 0.0, 50.0, 50.0).with_config(button_config().with_label("x")));
            }
            b.pop();
        })
    };
    let mut owner = owner_for(&input(true));
    owner.flush();
    let moved = id_of(&owner, 4);
    owner.update(&input(false));
    assert_eq!(id_of(&owner, 4), moved);
    assert_eq!(owner.parent(moved), Some(id_of(&owner, 3)));
    let update = owner.flush();
    // Both groups changed their children; the button itself did not change.
    assert_eq!(update.ids(), [id_of(&owner, 2), id_of(&owner, 3)]);
    assert!(update.removed.is_empty());
}

#[test]
fn flush_reports_exactly_changes_and_removals() {
    let frame1 = build(|b| {
        b.leaf(text(10, 0.0, 0.0, "a"));
        b.leaf(text(11, 0.0, 50.0, "b"));
        b.leaf(text(12, 0.0, 100.0, "c"));
    });
    let frame2 = build(|b| {
        b.leaf(text(10, 0.0, 0.0, "a changed"));
        b.leaf(text(12, 0.0, 100.0, "c"));
        b.leaf(text(13, 0.0, 150.0, "d"));
    });
    let mut owner = owner_for(&frame1);
    let first = owner.flush();
    assert_eq!(first.nodes.len(), 4);
    assert!(first.removed.is_empty());

    owner.update(&frame2);
    let second = owner.flush();
    assert_eq!(second.ids(), [NodeId::ROOT, NodeId(1), NodeId(4)]);
    assert_eq!(second.removed, [NodeId(2)]);
    assert_eq!(second.node(NodeId(1)).unwrap().data.label, "a changed");
    assert_eq!(second.node(NodeId(4)).unwrap().data.label, "d");
    assert_eq!(
        second.node(NodeId::ROOT).unwrap().children_in_traversal_order,
        [NodeId(1), NodeId(3), NodeId(4)]
    );

    // Nothing changed since.
    assert!(owner.flush().is_empty());
    owner.update(&frame2);
    assert!(owner.flush().is_empty());
    // The removed id is not handed out again.
    assert!(owner.node(NodeId(2)).is_none());
}

#[test]
fn becoming_merged_removes_the_node_from_the_platform() {
    let inner = |b: &mut SemanticsTreeBuilder| {
        b.leaf(text(3, 0.0, 0.0, "label"));
        b.leaf(el(4, 60.0, 0.0, 40.0, 40.0).with_config(button_config()));
    };
    let plain = build(|b| {
        b.push(el(2, 0.0, 0.0, 200.0, 50.0).with_config(SemanticsConfiguration::new().boundary()));
        inner(b);
        b.pop();
    });
    let merging = build(|b| {
        b.push(el(2, 0.0, 0.0, 200.0, 50.0).with_config(SemanticsConfiguration {
            is_semantic_boundary: true,
            is_merging_semantics_of_descendants: true,
            ..Default::default()
        }));
        inner(b);
        b.pop();
    });
    let mut owner = owner_for(&plain);
    owner.flush();
    let group = id_of(&owner, 2);
    let button = id_of(&owner, 4);
    owner.update(&merging);
    let update = owner.flush();
    assert_eq!(update.ids(), [group]);
    assert_eq!(update.removed, [button]);
    assert_eq!(
        update.node(group).unwrap().data.actions,
        SemanticsAction::Tap.into()
    );
    // And back: the button is sent again with the same id.
    owner.update(&plain);
    let update = owner.flush();
    assert_eq!(update.ids(), [group, button]);
    assert!(update.removed.is_empty());
}

#[test]
fn change_in_merged_descendant_updates_merging_node() {
    let input = |label: &str| {
        build(|b| {
            b.push(el(2, 0.0, 0.0, 200.0, 50.0).with_config(SemanticsConfiguration {
                is_semantic_boundary: true,
                is_merging_semantics_of_descendants: true,
                ..Default::default()
            }));
            b.leaf(el(3, 0.0, 0.0, 40.0, 40.0).with_config(button_config().with_label(label)));
            b.pop();
        })
    };
    let mut owner = owner_for(&input("one"));
    owner.flush();
    owner.update(&input("two"));
    let update = owner.flush();
    let group = id_of(&owner, 2);
    assert_eq!(update.ids(), [group]);
    assert_eq!(update.node(group).unwrap().data.label, "two");
}

#[test]
fn duplicate_keys_do_not_panic() {
    let input = build(|b| {
        b.leaf(text(5, 0.0, 0.0, "a"));
        b.leaf(text(5, 0.0, 50.0, "b"));
    });
    let mut owner = owner_for(&input);
    assert_eq!(owner.len(), 3);
    owner.flush();
    owner.update(&input);
    // The first occurrence keeps its node; the second is recreated.
    assert_eq!(id_of(&owner, 5), NodeId(1));
    let update = owner.flush();
    assert_eq!(update.removed, [NodeId(2)]);
    assert_eq!(update.ids(), [NodeId::ROOT, NodeId(3)]);
}

fn grid(direction: TextDirection, sort_keys: bool) -> SemanticsInput {
    // Cells of a 3x3 grid, painted in a scrambled order.
    let paint_order: [u8; 9] = [4, 0, 8, 2, 6, 1, 7, 3, 5];
    build_with_root(root_with(Some(direction)), |b| {
        for idx in paint_order {
            let (row, col) = (idx / 3, idx % 3);
            let mut config = SemanticsConfiguration::new().with_label(format!("cell {idx}"));
            if sort_keys {
                config.sort_key = Some(OrdinalSortKey::new(f64::from(8 - idx)));
            }
            b.leaf(
                el(
                    100 + u64::from(idx),
                    f64::from(col) * 100.0,
                    f64::from(row) * 100.0,
                    80.0,
                    80.0,
                )
                .with_config(config),
            );
        }
    })
}

#[test]
fn grid_traversal_ltr() {
    let mut owner = owner_for(&grid(TextDirection::Ltr, false));
    let order = owner.traversal_children(NodeId::ROOT);
    assert_eq!(
        sources(&owner, &order),
        [100, 101, 102, 103, 104, 105, 106, 107, 108]
    );
    let update = owner.flush();
    assert_eq!(
        update.node(NodeId::ROOT).unwrap().children_in_traversal_order,
        order
    );
    // Hit test order is reverse paint order.
    let hit = &update.node(NodeId::ROOT).unwrap().children_in_hit_test_order;
    assert_eq!(
        sources(&owner, hit),
        [105, 103, 107, 101, 106, 102, 108, 100, 104]
    );
}

#[test]
fn grid_traversal_rtl() {
    let owner = owner_for(&grid(TextDirection::Rtl, false));
    let order = owner.traversal_children(NodeId::ROOT);
    assert_eq!(
        sources(&owner, &order),
        [102, 101, 100, 105, 104, 103, 108, 107, 106]
    );
}

#[test]
fn grid_traversal_with_sort_keys() {
    let owner = owner_for(&grid(TextDirection::Ltr, true));
    let order = owner.traversal_children(NodeId::ROOT);
    assert_eq!(
        sources(&owner, &order),
        [108, 107, 106, 105, 104, 103, 102, 101, 100]
    );
}

#[test]
fn sort_keys_only_sort_within_compatible_runs() {
    // Geometric order: a, b, c, d. Only b and c have keys; they swap.
    let keyed = |key, x, order| {
        text(key, x, 0.0, "k").with_config(
            SemanticsConfiguration::new()
                .with_label("k")
                .with_sort_key(OrdinalSortKey::new(order)),
        )
    };
    let owner = owner_for(&build(|b| {
        b.leaf(text(2, 0.0, 0.0, "a"));
        b.leaf(keyed(3, 100.0, 2.0));
        b.leaf(keyed(4, 200.0, 1.0));
        b.leaf(text(5, 300.0, 0.0, "d"));
    }));
    assert_eq!(
        sources(&owner, &owner.traversal_children(NodeId::ROOT)),
        [2, 4, 3, 5]
    );
}

#[test]
fn traversal_without_text_direction_keeps_paint_order() {
    let owner = owner_for(&build_with_root(root_with(None), |b| {
        b.leaf(text(2, 300.0, 0.0, "right"));
        b.leaf(text(3, 0.0, 0.0, "left"));
    }));
    assert_eq!(sources(&owner, &owner.traversal_children(NodeId::ROOT)), [2, 3]);
}

#[test]
fn node_at_point_through_translated_and_scaled_subtree() {
    // A group translated by (100, 100) and scaled 2x; a button at (10, 10)
    // of size 20x20 in group coordinates covers (120, 120)-(160, 160).
    let group = SemanticsElement::new(2, Rect::from_ltwh(0.0, 0.0, 100.0, 100.0))
        .with_transform(Affine::translate(Offset::new(100.0, 100.0)) * Affine::scale(2.0, 2.0))
        .with_config(SemanticsConfiguration::new().boundary().with_label("group"));
    let owner = owner_for(&build(|b| {
        b.push(group);
        b.leaf(el(3, 10.0, 10.0, 20.0, 20.0).with_config(button_config().with_label("btn")));
        b.leaf(el(4, 60.0, 60.0, 20.0, 20.0).with_config(button_config().with_label("other")));
        b.pop();
    }));
    let group = id_of(&owner, 2);
    let button = id_of(&owner, 3);
    assert_eq!(owner.node_at_point(Offset::new(130.0, 130.0)), Some(button));
    assert_eq!(owner.node_at_point(Offset::new(159.0, 121.0)), Some(button));
    assert_eq!(owner.node_at_point(Offset::new(161.0, 130.0)), Some(group));
    assert_eq!(
        owner.node_at_point(Offset::new(225.0, 225.0)),
        Some(id_of(&owner, 4))
    );
    assert_eq!(owner.node_at_point(Offset::new(50.0, 50.0)), Some(NodeId::ROOT));
    assert_eq!(owner.node_at_point(Offset::new(900.0, 50.0)), None);
    assert_eq!(
        owner.global_rect(button),
        Some(Rect::from_ltrb(120.0, 120.0, 160.0, 160.0))
    );
    assert_eq!(owner.ancestors(button), [group, NodeId::ROOT]);
}

#[test]
fn root_transform_scales_platform_coordinates() {
    let root = root_with(Some(TextDirection::Ltr)).with_transform(Affine::scale(2.0, 2.0));
    let owner = owner_for(&build_with_root(root, |b| {
        b.leaf(el(2, 10.0, 10.0, 20.0, 20.0).with_config(button_config()));
    }));
    assert_eq!(owner.node_at_point(Offset::new(25.0, 25.0)), Some(NodeId(1)));
    assert_eq!(owner.node_at_point(Offset::new(15.0, 15.0)), Some(NodeId::ROOT));
    assert_eq!(
        owner.global_rect(NodeId(1)),
        Some(Rect::from_ltrb(20.0, 20.0, 60.0, 60.0))
    );
}

#[test]
fn transform_is_relative_to_parent_node_through_plain_elements() {
    let owner = owner_for(&build(|b| {
        b.push(el(2, 100.0, 0.0, 400.0, 400.0).with_config(SemanticsConfiguration::new().boundary()));
        b.push(el(3, 10.0, 20.0, 300.0, 300.0)); // plain padding
        b.leaf(el(4, 5.0, 5.0, 50.0, 50.0).with_config(button_config()));
        b.pop();
        b.pop();
    }));
    let node = owner.node_by_source(4).unwrap();
    assert_eq!(node.transform(), Affine::translate(Offset::new(15.0, 25.0)));
    assert_eq!(
        owner.global_rect(node.id()),
        Some(Rect::from_ltwh(115.0, 25.0, 50.0, 50.0))
    );
}

#[test]
fn rtl_label_joins_through_the_builder() {
    let owner = owner_for(&build(|b| {
        b.push(
            el(2, 0.0, 0.0, 200.0, 50.0).with_config(
                SemanticsConfiguration::new()
                    .boundary()
                    .with_text_direction(TextDirection::Ltr)
                    .with_label("Name"),
            ),
        );
        b.leaf(
            el(3, 0.0, 0.0, 100.0, 20.0).with_config(
                SemanticsConfiguration::new()
                    .with_text_direction(TextDirection::Rtl)
                    .with_label("דנה"),
            ),
        );
        b.pop();
    }));
    assert_eq!(
        owner.node_by_source(2).unwrap().label(),
        "Name\n\u{202B}דנה\u{202C}"
    );
}

#[test]
fn debug_dump_snapshot() {
    let merge = SemanticsConfiguration {
        is_semantic_boundary: true,
        is_merging_semantics_of_descendants: true,
        ..Default::default()
    };
    let mut slider = SemanticsConfiguration::new()
        .boundary()
        .with_flag(SemanticsFlag::IsSlider)
        .with_action(SemanticsAction::Increase)
        .with_action(SemanticsAction::Decrease)
        .with_value("50%");
    slider.increased_value = "60%".into();
    let owner = owner_for(&build(|b| {
        b.push(el(2, 10.0, 10.0, 100.0, 40.0).with_config(button_config()));
        b.leaf(text(3, 0.0, 0.0, "OK"));
        b.pop();
        b.push(
            SemanticsElement::new(4, Rect::from_ltwh(0.0, 0.0, 100.0, 50.0))
                .with_transform(Affine::scale(2.0, 2.0))
                .with_config(merge),
        );
        b.leaf(text(5, 0.0, 0.0, "Volume"));
        b.leaf(el(6, 0.0, 25.0, 100.0, 20.0).with_config(slider));
        b.pop();
    }));
    let expected = "\
SemanticsNode#0
 │ Rect.fromLTRB(0.0, 0.0, 800.0, 600.0)
 │ textDirection: ltr
 │
 ├─SemanticsNode#1
 │   Rect.fromLTRB(10.0, 10.0, 110.0, 50.0)
 │   actions: tap
 │   flags: isButton
 │   label: \"OK\"
 │
 └─SemanticsNode#2
   │ Rect.fromLTRB(0.0, 0.0, 100.0, 50.0) scaled by 2.0x
   │ merge boundary
   │ label: \"Volume\"
   │
   └─SemanticsNode#3
       Rect.fromLTRB(0.0, 25.0, 100.0, 45.0)
       merged up
       actions: decrease, increase
       flags: isSlider
       value: \"50%\"
       increasedValue: \"60%\"
";
    assert_eq!(owner.debug_dump(), expected);
    assert_eq!(SemanticsOwner::new().debug_dump(), "<no semantics tree>\n");
}

#[test]
fn properties_feed_the_builder() {
    let props = SemanticsProperties {
        container: true,
        toggled: Some(true),
        label: Some("Wi-Fi".into()),
        actions: SemanticsAction::Tap.into(),
        ..Default::default()
    };
    let mut owner = owner_for(&build(|b| {
        b.leaf(el(2, 0.0, 0.0, 200.0, 40.0).with_config(props.to_configuration()));
    }));
    let update = owner.flush();
    let data = &update.node(NodeId(1)).unwrap().data;
    assert!(data.has_flag(SemanticsFlag::HasToggledState));
    assert!(data.has_flag(SemanticsFlag::IsToggled));
    assert!(data.has_action(SemanticsAction::Tap));
    assert_eq!(data.label, "Wi-Fi");
}

#[test]
fn root_key_change_keeps_root_id() {
    let mut owner = owner_for(&button_with_text());
    owner.flush();
    let other_root = SemanticsElement::new(77, Rect::from_ltwh(0.0, 0.0, 800.0, 600.0))
        .with_config(SemanticsConfiguration::new().with_text_direction(TextDirection::Ltr));
    owner.update(&build_with_root(other_root, |b| {
        b.push(el(2, 10.0, 10.0, 100.0, 40.0).with_config(button_config()));
        b.leaf(text(3, 0.0, 0.0, "OK"));
        b.pop();
    }));
    assert_eq!(owner.node_by_source(77).unwrap().id(), NodeId::ROOT);
    assert_eq!(id_of(&owner, 2), NodeId(1));
}

// ---- scroll indices ----

fn indexed(key: SourceKey, y: f64, index: usize, hidden: bool) -> SemanticsElement {
    let mut config = SemanticsConfiguration::new()
        .boundary()
        .with_label(format!("item {index}"))
        .with_index_in_parent(index);
    if hidden {
        config = config.with_flag(SemanticsFlag::IsHidden);
    }
    el(key, 0.0, y, 100.0, 20.0).with_config(config)
}

/// Root > a scroll container from `config` > items 3, 4 and 5 (item 3
/// hidden).
fn scrollable(config: SemanticsConfiguration) -> SemanticsOwner {
    owner_for(&build(|b| {
        b.push(el(2, 0.0, 0.0, 100.0, 60.0).with_config(config.boundary()));
        b.leaf(indexed(3, 0.0, 3, true));
        b.leaf(indexed(4, 20.0, 4, false));
        b.leaf(indexed(5, 40.0, 5, false));
        b.pop();
    }))
}

fn scroll_config() -> SemanticsConfiguration {
    let mut config = SemanticsConfiguration::new();
    config.scroll_position = Some(0.0);
    config.scroll_child_count = Some(30);
    config
}

#[test]
fn scroll_index_is_the_first_visible_child_index() {
    let owner = scrollable(scroll_config());
    let scroll = owner.node(id_of(&owner, 2)).unwrap();
    assert_eq!(scroll.scroll_index(), Some(4), "{}", owner.debug_dump());
    assert_eq!(scroll.scroll_child_count(), Some(30));
    let data = owner.data(id_of(&owner, 2)).unwrap();
    assert_eq!((data.scroll_index, data.scroll_child_count), (Some(4), Some(30)));
    for key in 3..=5 {
        let index = usize::try_from(key).unwrap();
        assert_eq!(
            owner.node(id_of(&owner, key)).unwrap().index_in_parent(),
            Some(index)
        );
        assert_eq!(
            owner.data(id_of(&owner, key)).unwrap().index_in_parent,
            Some(index)
        );
    }
    assert!(owner.debug_dump().contains("indexInParent: 4"));
}

#[test]
fn explicit_scroll_index_and_implicit_scrolling() {
    let mut config = scroll_config();
    config.scroll_index = Some(9);
    let owner = scrollable(config);
    assert_eq!(owner.node(id_of(&owner, 2)).unwrap().scroll_index(), Some(9));

    // A container with implicit scrolling is a scroll container too.
    let mut config = SemanticsConfiguration::new();
    config.set_has_implicit_scrolling(true);
    assert!(config.has_implicit_scrolling() && config.is_scroll_container());
    let owner = scrollable(config);
    let data = owner.data(id_of(&owner, 2)).unwrap();
    assert!(data.has_flag(SemanticsFlag::HasImplicitScrolling));
    assert_eq!(data.scroll_index, Some(4));

    // Any other container gets no scroll index.
    let owner = scrollable(SemanticsConfiguration::new().with_label("plain"));
    assert_eq!(owner.node(id_of(&owner, 2)).unwrap().scroll_index(), None);
}

#[test]
fn index_in_parent_merges_into_the_enclosing_node() {
    let owner = owner_for(&build(|b| {
        b.push(
            el(2, 0.0, 0.0, 100.0, 20.0)
                .with_config(SemanticsConfiguration::new().boundary().with_label("row")),
        );
        b.leaf(
            el(3, 0.0, 0.0, 100.0, 20.0).with_config(SemanticsConfiguration::new().with_index_in_parent(7)),
        );
        b.pop();
    }));
    assert_eq!(owner.len(), 2, "{}", owner.debug_dump());
    assert_eq!(owner.data(id_of(&owner, 2)).unwrap().index_in_parent, Some(7));

    // The parent's own index wins, as in Flutter's absorb.
    let mut parent = SemanticsConfiguration::new().with_index_in_parent(1);
    parent.absorb(&SemanticsConfiguration::new().with_index_in_parent(2));
    assert_eq!(parent.index_in_parent, Some(1));
    let mut parent = SemanticsConfiguration::new();
    assert!(!parent.has_been_annotated());
    parent.absorb(&SemanticsConfiguration::new().with_index_in_parent(2));
    assert_eq!(parent.index_in_parent, Some(2));
    assert!(parent.has_been_annotated());
}
