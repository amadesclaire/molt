//! Tests for [`RenderTree::build_semantics`], [`RenderTree::flush_semantics`]
//! and the semantics hooks of the built-in render objects. Results are
//! checked through [`SemanticsOwner`], as the platform bridge sees them.

use molt_core::{Affine, AxisDirection, BoxConstraints, Clip, Color, EdgeInsets, Offset, Rect, Size};
use molt_semantics::{
    ActionArgs, NodeId, SemanticsAction, SemanticsActions, SemanticsFlag, SemanticsOwner, SemanticsProperties,
};

use crate::{
    Dirty, RenderAbsorbPointer, RenderBlockSemantics, RenderClipRect, RenderColoredBox, RenderConstrainedBox,
    RenderExcludeSemantics, RenderFlex, RenderId, RenderIgnorePointer, RenderIndexedSemantics,
    RenderIndexedStack, RenderMergeSemantics, RenderObject, RenderOffstage, RenderOpacity, RenderPadding,
    RenderSemanticsAnnotations, RenderShrinkWrappingViewport, RenderSingleChildViewport,
    RenderSliverFixedExtentList, RenderSliverToBoxAdapter, RenderStack, RenderTransform, RenderTree,
    RenderViewport, SemanticsError, SliverChildRequests, SliverMultiBoxParentData,
};

fn tight(w: f64, h: f64) -> BoxConstraints {
    BoxConstraints::tight(Size::new(w, h))
}

fn props(label: &str) -> SemanticsProperties {
    SemanticsProperties {
        label: Some(label.into()),
        ..SemanticsProperties::default()
    }
}

/// A box of exactly `w` x `h` (within its constraints).
fn sized(t: &mut RenderTree, w: f64, h: f64) -> RenderId {
    t.insert(RenderConstrainedBox::new(tight(w, h)))
}

/// `object` with a `w` x `h` box child. Returns the object and the box.
fn around(t: &mut RenderTree, object: impl RenderObject, w: f64, h: f64) -> (RenderId, RenderId) {
    let id = t.insert(object);
    let b = sized(t, w, h);
    t.append_child(id, b).unwrap();
    (id, b)
}

/// A container annotation labelled `label` around a `w` x `h` box.
fn node(t: &mut RenderTree, label: &str, w: f64, h: f64) -> (RenderId, RenderId) {
    around(
        t,
        RenderSemanticsAnnotations::new(props(label)).with_container(true),
        w,
        h,
    )
}

fn append_all(t: &mut RenderTree, parent: RenderId, children: &[RenderId]) {
    for &c in children {
        t.append_child(parent, c).unwrap();
    }
}

/// A column holding `children`, set as the root and laid out at 300 x 200.
fn column_root(t: &mut RenderTree, children: &[RenderId]) -> RenderId {
    let col = t.insert(RenderFlex::new(molt_core::Axis::Vertical));
    append_all(t, col, children);
    t.set_root(col).unwrap();
    t.layout(col, tight(300.0, 200.0)).unwrap();
    col
}

/// Builds the semantics of the root into a fresh owner.
fn owner_of(t: &mut RenderTree) -> SemanticsOwner {
    let mut owner = SemanticsOwner::new();
    assert!(t.flush_semantics(&mut owner).is_some());
    owner
}

fn id_of(owner: &SemanticsOwner, label: &str) -> NodeId {
    owner
        .find_by_label(label)
        .unwrap_or_else(|| panic!("no node labelled {label:?}:\n{}", owner.debug_dump()))
}

fn rect_of(owner: &SemanticsOwner, label: &str) -> Rect {
    owner.global_rect(id_of(owner, label)).unwrap()
}

/// Number of nodes the platform sees (not merged into an ancestor).
fn visible_count(owner: &SemanticsOwner) -> usize {
    owner
        .tree()
        .descendants(owner.root().unwrap())
        .filter(|&k| owner.tree().get(k).is_some_and(|n| !n.is_merged_into_parent()))
        .count()
}

/// `padding(10) > column > [A (container), B (container), C (plain)]`.
fn padded_column() -> (RenderTree, RenderId, [RenderId; 3], [RenderId; 3]) {
    let mut t = RenderTree::new();
    let pad = t.insert(RenderPadding::new(EdgeInsets::all(10.0)));
    let col = t.insert(RenderFlex::new(molt_core::Axis::Vertical));
    t.append_child(pad, col).unwrap();
    let (a, a_box) = node(&mut t, "A", 100.0, 20.0);
    let (b, b_box) = node(&mut t, "B", 100.0, 30.0);
    let (c, c_box) = around(&mut t, RenderSemanticsAnnotations::new(props("C")), 50.0, 10.0);
    append_all(&mut t, col, &[a, b, c]);
    t.set_root(pad).unwrap();
    t.layout(pad, tight(300.0, 200.0)).unwrap();
    (t, pad, [a, b, c], [a_box, b_box, c_box])
}

#[test]
fn padding_flex_annotations() {
    let (mut t, pad, [a, b, _], _) = padded_column();
    let input = t.build_semantics(pad, Affine::IDENTITY).unwrap();
    // padding, column, three annotations, three boxes.
    assert_eq!(input.elements().len(), 8);
    assert_eq!(input.elements()[0].key, RenderTree::semantics_key(pad));
    assert_eq!(input.elements()[2].key, RenderTree::semantics_key(a));
    assert_eq!(
        input.elements()[1].transform,
        Affine::translate(Offset::new(10.0, 10.0))
    );

    let owner = owner_of(&mut t);
    // The root, A, B and C. C is no boundary, but the root says nothing
    // itself, so molt_semantics gives C a node of its own.
    assert_eq!(owner.len(), 4, "{}", owner.debug_dump());
    assert_eq!(owner.data(NodeId::ROOT).unwrap().label, "");
    assert_eq!(rect_of(&owner, "C"), Rect::from_ltwh(125.0, 60.0, 50.0, 10.0));
    assert_eq!(rect_of(&owner, "A"), Rect::from_ltwh(100.0, 10.0, 100.0, 20.0));
    assert_eq!(rect_of(&owner, "B"), Rect::from_ltwh(100.0, 30.0, 100.0, 30.0));
    assert_eq!(
        owner.global_rect(NodeId::ROOT),
        Some(Rect::from_ltwh(0.0, 0.0, 300.0, 200.0))
    );
    assert_eq!(
        owner.node(id_of(&owner, "B")).unwrap().source(),
        RenderTree::semantics_key(b)
    );
}

#[test]
fn transforms_scale_the_rects() {
    let mut t = RenderTree::new();
    let pad = t.insert(RenderPadding::new(EdgeInsets::all(10.0)));
    let transform = t.insert(RenderTransform::new(Affine::scale(2.0, 2.0)));
    let align = t.insert(crate::RenderPositionedBox::new(molt_core::Alignment::TOP_LEFT));
    let (s, _) = node(&mut t, "S", 10.0, 10.0);
    t.append_child(pad, transform).unwrap();
    t.append_child(transform, align).unwrap();
    t.append_child(align, s).unwrap();
    t.set_root(pad).unwrap();
    t.layout(pad, tight(100.0, 100.0)).unwrap();
    let mut owner = owner_of(&mut t);
    assert_eq!(rect_of(&owner, "S"), Rect::from_ltwh(10.0, 10.0, 20.0, 20.0));

    // The root transform maps into platform coordinates.
    t.set_semantics_transform(Affine::scale(3.0, 3.0));
    assert!(t.needs_semantics_update());
    assert!(t.flush_semantics(&mut owner).is_some());
    assert_eq!(rect_of(&owner, "S"), Rect::from_ltwh(30.0, 30.0, 60.0, 60.0));
    t.set_semantics_transform(Affine::scale(3.0, 3.0));
    assert!(
        !t.needs_semantics_update(),
        "setting the same transform marks nothing"
    );
}

/// A downward viewport, 200 x 200 at `offset`, with six adapters around
/// 100 high labelled boxes.
fn scrolled_list(offset: f64) -> (RenderTree, RenderId, Vec<RenderId>) {
    let mut t = RenderTree::new();
    let viewport = t.insert(RenderViewport::new(AxisDirection::Down).with_offset(offset));
    let mut items = Vec::new();
    for i in 0..6 {
        let adapter = t.insert(RenderSliverToBoxAdapter::new());
        let (item, _) = node(&mut t, &format!("item {i}"), 200.0, 100.0);
        t.append_child(adapter, item).unwrap();
        t.append_child(viewport, adapter).unwrap();
        items.push(item);
    }
    t.set_root(viewport).unwrap();
    t.layout(viewport, tight(200.0, 200.0)).unwrap();
    (t, viewport, items)
}

#[test]
fn scrolled_viewport_rects_hidden_and_dropped() {
    let (mut t, _, _) = scrolled_list(50.0);
    let owner = owner_of(&mut t);
    // Content offsets 0..500 are in the cache area (250 past the 200 high
    // viewport scrolled by 50), so items 0 to 4 are kept, item 5 is not.
    assert_eq!(owner.len(), 6, "{}", owner.debug_dump());
    assert!(owner.find_by_label("item 5").is_none());
    assert_eq!(
        rect_of(&owner, "item 1"),
        Rect::from_ltwh(0.0, 50.0, 200.0, 100.0)
    );
    // Clipped by the viewport.
    assert_eq!(rect_of(&owner, "item 0"), Rect::from_ltwh(0.0, 0.0, 200.0, 50.0));
    assert_eq!(
        rect_of(&owner, "item 2"),
        Rect::from_ltwh(0.0, 150.0, 200.0, 50.0)
    );
    for (label, hidden) in [
        ("item 0", false),
        ("item 2", false),
        ("item 3", true),
        ("item 4", true),
    ] {
        let data = owner.data(id_of(&owner, label)).unwrap();
        assert_eq!(data.has_flag(SemanticsFlag::IsHidden), hidden, "{label}");
    }

    // The viewport is the scrollable node.
    let root = owner.data(NodeId::ROOT).unwrap();
    assert_eq!(root.scroll_position, Some(50.0));
    assert_eq!(root.scroll_extent_min, Some(0.0));
    assert_eq!(root.scroll_extent_max, Some(400.0));
    assert!(root.has_action(SemanticsAction::ScrollUp));
    assert!(root.has_action(SemanticsAction::ScrollDown));

    // At the top only scrolling toward later content is offered.
    let (mut t, _, _) = scrolled_list(0.0);
    let owner = owner_of(&mut t);
    let root = owner.data(NodeId::ROOT).unwrap();
    assert!(root.has_action(SemanticsAction::ScrollUp));
    assert!(!root.has_action(SemanticsAction::ScrollDown));
}

#[test]
fn shrink_wrapping_viewport() {
    let mut t = RenderTree::new();
    let viewport = t.insert(RenderShrinkWrappingViewport::new(AxisDirection::Right).with_offset(30.0));
    for i in 0..3 {
        let adapter = t.insert(RenderSliverToBoxAdapter::new());
        let (item, _) = node(&mut t, &format!("col {i}"), 100.0, 40.0);
        t.append_child(adapter, item).unwrap();
        t.append_child(viewport, adapter).unwrap();
    }
    t.set_root(viewport).unwrap();
    t.layout(viewport, BoxConstraints::new(0.0, 150.0, 40.0, 40.0))
        .unwrap();
    let owner = owner_of(&mut t);
    assert_eq!(rect_of(&owner, "col 1"), Rect::from_ltwh(70.0, 0.0, 80.0, 40.0));
    assert_eq!(rect_of(&owner, "col 0"), Rect::from_ltwh(0.0, 0.0, 70.0, 40.0));
    let col2 = owner.data(id_of(&owner, "col 2")).unwrap();
    assert!(col2.has_flag(SemanticsFlag::IsHidden));
    let root = owner.data(NodeId::ROOT).unwrap();
    assert_eq!(root.scroll_position, Some(30.0));
    assert_eq!(root.scroll_extent_max, Some(150.0));
    // Rightward: earlier content is revealed by scrolling right.
    assert!(root.has_action(SemanticsAction::ScrollRight));
    assert!(root.has_action(SemanticsAction::ScrollLeft));
}

#[test]
fn lazy_list_child_in_cache_area_is_hidden() {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let viewport = t.insert(RenderViewport::new(AxisDirection::Down).with_offset(0.0));
    let list = t.insert(RenderSliverFixedExtentList::new(100.0, Some(20)));
    t.append_child(viewport, list).unwrap();
    t.set_root(viewport).unwrap();
    t.layout(viewport, tight(200.0, 200.0)).unwrap();
    // Play the widget layer: build the children the list asks for.
    let request = t
        .service_mut::<SliverChildRequests>()
        .unwrap()
        .remove(list)
        .unwrap();
    let mut items = Vec::new();
    for i in request.first_needed..=request.last_needed {
        let (item, _) = node(&mut t, &format!("row {i}"), 200.0, 100.0);
        t.set_parent_data(item, SliverMultiBoxParentData::new(i));
        t.append_child(list, item).unwrap();
        items.push(item);
    }
    t.flush_layout().unwrap();
    // 200 visible plus 250 cache: rows 0 to 4.
    assert_eq!(items.len(), 5);
    let owner = owner_of(&mut t);
    assert_eq!(
        rect_of(&owner, "row 1"),
        Rect::from_ltwh(0.0, 100.0, 200.0, 100.0)
    );
    let row1 = owner.data(id_of(&owner, "row 1")).unwrap();
    assert!(!row1.has_flag(SemanticsFlag::IsHidden));
    let row3 = owner.data(id_of(&owner, "row 3")).unwrap();
    assert!(row3.has_flag(SemanticsFlag::IsHidden));
}

#[test]
fn single_child_viewport_hides_scrolled_out_content() {
    let mut t = RenderTree::new();
    let viewport = t.insert(RenderSingleChildViewport::new(AxisDirection::Down).with_offset(100.0));
    let col = t.insert(RenderFlex::new(molt_core::Axis::Vertical));
    let rows: Vec<RenderId> = (0..5)
        .map(|i| node(&mut t, &format!("r{i}"), 50.0, 100.0).0)
        .collect();
    append_all(&mut t, col, &rows);
    t.append_child(viewport, col).unwrap();
    t.set_root(viewport).unwrap();
    t.layout(viewport, BoxConstraints::loose(Size::new(50.0, 200.0)))
        .unwrap();
    let owner = owner_of(&mut t);
    // Every row is kept (the semantics clip covers the whole child); the
    // ones outside the viewport are hidden.
    for (label, hidden) in [
        ("r0", true),
        ("r1", false),
        ("r2", false),
        ("r3", true),
        ("r4", true),
    ] {
        let data = owner.data(id_of(&owner, label)).unwrap();
        assert_eq!(data.has_flag(SemanticsFlag::IsHidden), hidden, "{label}");
    }
    assert_eq!(rect_of(&owner, "r1"), Rect::from_ltwh(0.0, 0.0, 50.0, 100.0));
    let root = owner.data(NodeId::ROOT).unwrap();
    assert_eq!(root.scroll_position, Some(100.0));
    assert_eq!(root.scroll_extent_max, Some(300.0));
}

#[test]
fn clip_drops_content_outside() {
    for (clip, present) in [(Clip::HardEdge, false), (Clip::None, true)] {
        let mut t = RenderTree::new();
        let root = t.insert(RenderClipRect::new(clip));
        let shift = t.insert(RenderTransform::new(Affine::translate(Offset::new(500.0, 0.0))));
        let (gone, _) = node(&mut t, "gone", 50.0, 50.0);
        t.append_child(root, shift).unwrap();
        t.append_child(shift, gone).unwrap();
        t.set_root(root).unwrap();
        t.layout(root, tight(100.0, 100.0)).unwrap();
        let owner = owner_of(&mut t);
        assert_eq!(owner.find_by_label("gone").is_some(), present, "{clip:?}");
    }
}

#[test]
fn merge_semantics() {
    let mut t = RenderTree::new();
    let merge = t.insert(RenderMergeSemantics::new());
    let inner = t.insert(RenderFlex::new(molt_core::Axis::Vertical));
    let (a, _) = node(&mut t, "a", 10.0, 10.0);
    let (b, _) = node(&mut t, "b", 10.0, 10.0);
    append_all(&mut t, inner, &[a, b]);
    t.append_child(merge, inner).unwrap();
    column_root(&mut t, &[merge]);
    let owner = owner_of(&mut t);
    assert_eq!(owner.len(), 4);
    assert_eq!(visible_count(&owner), 2);
    let merged = id_of(&owner, "a\nb");
    assert_eq!(
        owner.node(merged).unwrap().source(),
        RenderTree::semantics_key(merge)
    );
    assert!(
        owner
            .node_by_source(RenderTree::semantics_key(a))
            .unwrap()
            .is_merged_into_parent()
    );
}

#[test]
fn exclude_semantics() {
    let mut t = RenderTree::new();
    let (exclude, _) = around(&mut t, RenderExcludeSemantics::new(true), 10.0, 10.0);
    t.detach(t.first_child(exclude).unwrap()).unwrap();
    let (x, _) = node(&mut t, "x", 10.0, 10.0);
    t.append_child(exclude, x).unwrap();
    let (keep, _) = around(&mut t, RenderExcludeSemantics::new(false), 10.0, 10.0);
    t.detach(t.first_child(keep).unwrap()).unwrap();
    let (y, _) = node(&mut t, "y", 10.0, 10.0);
    t.append_child(keep, y).unwrap();
    // An annotation that excludes its descendants keeps its own label.
    let outer = t.insert(
        RenderSemanticsAnnotations::new(props("outer"))
            .with_container(true)
            .with_exclude_semantics(true),
    );
    let (inner, _) = node(&mut t, "inner", 10.0, 10.0);
    t.append_child(outer, inner).unwrap();
    column_root(&mut t, &[exclude, keep, outer]);
    let owner = owner_of(&mut t);
    assert!(owner.find_by_label("x").is_none());
    assert!(owner.find_by_label("y").is_some());
    assert!(owner.find_by_label("outer").is_some());
    assert!(owner.find_by_label("inner").is_none());
    assert_eq!(owner.len(), 3);
}

#[test]
fn block_semantics() {
    let mut t = RenderTree::new();
    let (before, _) = node(&mut t, "before", 10.0, 10.0);
    let block = t.insert(RenderBlockSemantics::new(true));
    let (barrier, _) = node(&mut t, "barrier", 10.0, 10.0);
    t.append_child(block, barrier).unwrap();
    let (after, _) = node(&mut t, "after", 10.0, 10.0);
    let root = column_root(&mut t, &[before, block, after]);
    let mut owner = owner_of(&mut t);
    assert!(owner.find_by_label("before").is_none());
    assert!(owner.find_by_label("barrier").is_some());
    assert!(owner.find_by_label("after").is_some());

    t.update_semantics_only::<RenderBlockSemantics>(block, |b| b.blocking = false);
    assert!(t.flush_semantics(&mut owner).is_some());
    assert!(owner.find_by_label("before").is_some());
    let _ = root;
}

#[test]
fn offstage_opacity_and_indexed_stack() {
    let mut t = RenderTree::new();
    let off = t.insert(RenderOffstage::new(true));
    let (hidden, _) = node(&mut t, "off", 10.0, 10.0);
    t.append_child(off, hidden).unwrap();
    let on = t.insert(RenderOffstage::new(false));
    let (shown, _) = node(&mut t, "on", 10.0, 10.0);
    t.append_child(on, shown).unwrap();

    let faded = t.insert(RenderOpacity::new(0.0));
    let (f, _) = node(&mut t, "faded", 10.0, 10.0);
    t.append_child(faded, f).unwrap();
    let kept = t.insert(RenderOpacity::new(0.0).with_always_include_semantics(true));
    let (k, _) = node(&mut t, "kept", 10.0, 10.0);
    t.append_child(kept, k).unwrap();
    let half = t.insert(RenderOpacity::new(0.5));
    let (h, _) = node(&mut t, "half", 10.0, 10.0);
    t.append_child(half, h).unwrap();

    let indexed = t.insert(RenderIndexedStack::new(RenderStack::default(), Some(1)));
    let stacked: Vec<RenderId> = ["s0", "s1", "s2"]
        .iter()
        .map(|l| node(&mut t, l, 10.0, 10.0).0)
        .collect();
    append_all(&mut t, indexed, &stacked);

    column_root(&mut t, &[off, on, faded, kept, half, indexed]);
    let owner = owner_of(&mut t);
    let present = |l: &str| owner.find_by_label(l).is_some();
    assert!(!present("off"));
    assert!(present("on"));
    assert!(!present("faded"));
    assert!(present("kept"));
    assert!(present("half"));
    assert!(!present("s0"));
    assert!(present("s1"));
    assert!(!present("s2"));
    assert_eq!(owner.len(), 5);
}

#[test]
fn ignore_and_absorb_pointer_block_actions() {
    let tap = SemanticsProperties {
        label: Some("button".into()),
        actions: SemanticsActions::EMPTY.with(SemanticsAction::Tap),
        ..SemanticsProperties::default()
    };
    for blocking in [false, true] {
        let mut t = RenderTree::new();
        let ignore = t.insert(RenderIgnorePointer::new(blocking));
        let (button, _) = around(
            &mut t,
            RenderSemanticsAnnotations::new(tap.clone()).with_container(true),
            10.0,
            10.0,
        );
        t.append_child(ignore, button).unwrap();
        let absorb = t.insert(RenderAbsorbPointer::new(blocking));
        let (other, _) = around(
            &mut t,
            RenderSemanticsAnnotations::new(SemanticsProperties {
                label: Some("other".into()),
                ..tap.clone()
            })
            .with_container(true),
            10.0,
            10.0,
        );
        t.append_child(absorb, other).unwrap();
        column_root(&mut t, &[ignore, absorb]);
        let owner = owner_of(&mut t);
        for label in ["button", "other"] {
            let data = owner.data(id_of(&owner, label)).unwrap();
            assert_eq!(
                data.has_action(SemanticsAction::Tap),
                !blocking,
                "{label} {blocking}"
            );
        }
    }
}

#[test]
fn flush_reports_only_changes() {
    let (mut t, _, [a, b, _], [a_box, _, _]) = padded_column();
    let mut owner = SemanticsOwner::new();
    let first = t.flush_semantics(&mut owner).unwrap();
    assert_eq!(first.nodes.len(), 4);
    let a_id = id_of(&owner, "A");
    let b_id = id_of(&owner, "B");

    // Nothing changed.
    assert!(!t.needs_semantics_update());
    assert!(t.flush_semantics(&mut owner).is_none());

    // A paint-only change marks the tree, but no node changed.
    let root = t.root().unwrap();
    t.update_paint_only::<RenderPadding>(root, |_| {});
    assert!(t.needs_semantics_update());
    assert!(t.flush_semantics(&mut owner).is_none());
    assert!(!t.needs_semantics_update());

    // A label change through `update_with`.
    assert!(t.update_with::<RenderSemanticsAnnotations>(a, |o| {
        o.properties.label = Some("A2".into());
        Dirty::Paint
    }));
    let update = t.flush_semantics(&mut owner).unwrap();
    assert_eq!(update.ids(), [a_id]);
    assert_eq!(update.nodes[0].data.label, "A2");
    assert_eq!(id_of(&owner, "A2"), a_id, "the id is stable");

    // `Dirty::None` marks nothing.
    t.update_with::<RenderSemanticsAnnotations>(a, |o| {
        o.properties.label = Some("silent".into());
        Dirty::None
    });
    assert!(t.flush_semantics(&mut owner).is_none());
    t.update_with::<RenderSemanticsAnnotations>(a, |o| {
        o.properties.label = Some("A2".into());
        Dirty::None
    });

    // A semantics-only change.
    assert!(t.update_semantics_only::<RenderSemanticsAnnotations>(b, |o| {
        o.properties.hint = Some("press".into());
    }));
    let update = t.flush_semantics(&mut owner).unwrap();
    assert_eq!(update.ids(), [b_id]);
    assert_eq!(update.nodes[0].data.hint, "press");
    assert!(!t.update_semantics_only::<RenderPadding>(b, |_| {}), "wrong type");
    assert!(!t.needs_semantics_update());

    // A layout change that grows A and moves the nodes below it.
    t.update::<RenderConstrainedBox>(a_box, |c| c.additional_constraints = tight(100.0, 40.0));
    assert!(t.flush_semantics(&mut owner).is_none(), "needs layout first");
    assert!(t.needs_semantics_update(), "still marked");
    t.flush_layout().unwrap();
    let update = t.flush_semantics(&mut owner).unwrap();
    let mut ids = update.ids();
    ids.sort_unstable();
    let c_id = id_of(&owner, "C");
    let mut expected = vec![a_id, b_id, c_id];
    expected.sort_unstable();
    assert_eq!(ids, expected, "A grew, B and C moved, the root did not change");
    assert_eq!(rect_of(&owner, "B"), Rect::from_ltwh(100.0, 50.0, 100.0, 30.0));
    assert_eq!(id_of(&owner, "A2"), a_id);
    assert_eq!(id_of(&owner, "B"), b_id);
}

#[test]
fn marking_and_errors() {
    let mut t = RenderTree::new();
    let mut owner = SemanticsOwner::new();
    assert!(t.needs_semantics_update(), "starts marked");
    assert!(t.flush_semantics(&mut owner).is_none(), "no root");

    let (root, _) = node(&mut t, "only", 10.0, 10.0);
    assert_eq!(
        t.build_semantics(root, Affine::IDENTITY),
        Err(SemanticsError::NeedsLayout(root))
    );
    t.set_root(root).unwrap();
    t.layout(root, tight(10.0, 10.0)).unwrap();
    assert!(t.flush_semantics(&mut owner).is_some());
    assert!(!t.needs_semantics_update());
    t.mark_needs_semantics_update(root);
    assert!(t.needs_semantics_update());
    assert!(
        t.flush_semantics(&mut owner).is_none(),
        "rebuilt, nothing changed"
    );

    let dead = t.insert(RenderColoredBox::new(Color::RED));
    t.remove_subtree(dead).unwrap();
    t.mark_needs_semantics_update(dead);
    t.mark_needs_paint(dead);
    assert!(!t.needs_semantics_update(), "stale ids are ignored");
    assert_eq!(
        t.build_semantics(dead, Affine::IDENTITY),
        Err(SemanticsError::MissingNode(dead))
    );
    assert_eq!(
        SemanticsError::NeedsLayout(root).to_string(),
        format!("render node {root:?} needs layout")
    );
}

#[test]
fn action_target_maps_back_to_live_objects() {
    let tap = SemanticsProperties {
        label: Some("button".into()),
        actions: SemanticsActions::EMPTY.with(SemanticsAction::Tap),
        ..SemanticsProperties::default()
    };
    let mut t = RenderTree::new();
    let (button, _) = around(
        &mut t,
        RenderSemanticsAnnotations::new(tap).with_container(true),
        10.0,
        10.0,
    );
    let (indexed, _) = around(&mut t, RenderIndexedSemantics::new(3), 10.0, 10.0);
    let col = column_root(&mut t, &[button, indexed]);
    let mut owner = owner_of(&mut t);
    let node = id_of(&owner, "button");
    let dispatch = owner
        .perform_action(node, SemanticsAction::Tap, ActionArgs::None)
        .unwrap();
    assert_eq!(t.semantics_action_target(&dispatch), Some(button));
    // The indexed box is a node of its own.
    assert!(owner.node_by_source(RenderTree::semantics_key(indexed)).is_some());

    // Once the object is gone, the stale dispatch maps to nothing, even if
    // its slot is reused.
    t.remove_subtree(button).unwrap();
    let reused = t.insert(RenderColoredBox::new(Color::RED));
    assert_ne!(RenderTree::semantics_key(reused), dispatch.source);
    assert_eq!(t.semantics_action_target(&dispatch), None);
    t.flush_layout().unwrap();
    let update = t.flush_semantics(&mut owner).unwrap();
    assert_eq!(update.removed, [node]);
    let _ = col;
}

#[test]
fn deep_chain_builds() {
    // Layout recurses, so the chain is laid out on a big stack, like the
    // deep paint test. The semantics walk keeps its own stack.
    const DEPTH: usize = 2_000;
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(|| {
            let mut t = RenderTree::new();
            let root = t.insert(RenderPadding::new(EdgeInsets::all(0.0)));
            let mut deepest = root;
            for _ in 1..DEPTH {
                let p = t.insert(RenderPadding::new(EdgeInsets::all(0.0)));
                t.append_child(deepest, p).unwrap();
                deepest = p;
            }
            let (leaf, _) = node(&mut t, "leaf", 10.0, 10.0);
            t.append_child(deepest, leaf).unwrap();
            t.set_root(root).unwrap();
            t.layout(root, tight(100.0, 100.0)).unwrap();
            let input = t.build_semantics(root, Affine::IDENTITY).unwrap();
            let owner = owner_of(&mut t);
            (input.elements().len(), owner.len())
        })
        .unwrap();
    assert_eq!(handle.join().unwrap(), (DEPTH + 2, 2));
}
