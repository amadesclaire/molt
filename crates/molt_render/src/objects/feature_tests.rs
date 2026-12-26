//! Tests for the transform API, the centered viewport, the persistent
//! header, the sliver proxies, keep-alive, leader and follower, and the
//! scroll semantics.

use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_2;

use molt_core::{
    Affine, Alignment, AxisDirection, BoxConstraints, Color, EdgeInsets, Offset, Rect, ScrollDirection, Size,
};
use molt_paint::{DisplayList, DrawOp};
use molt_semantics::{NodeId, SemanticsFlag, SemanticsOwner, SemanticsProperties};

use crate::test_support::{Counter, Probe, Stack, counter};
use crate::{
    LayerLink, PersistentHeaderMode, RenderConstrainedBox, RenderFollowerLayer, RenderId,
    RenderIndexedSemantics, RenderLeaderLayer, RenderObject, RenderPadding, RenderRepaintBoundary,
    RenderSemanticsAnnotations, RenderSingleChildViewport, RenderSliverFixedExtentList,
    RenderSliverIgnorePointer, RenderSliverList, RenderSliverOffstage, RenderSliverOpacity,
    RenderSliverPersistentHeader, RenderSliverToBoxAdapter, RenderTransform, RenderTree, RenderViewport,
    SemanticsError, SliverChildRequests, SliverGeometry, SliverMultiBoxParentData,
};
use molt_core::GrowthDirection;

fn tight(w: f64, h: f64) -> BoxConstraints {
    BoxConstraints::tight(Size::new(w, h))
}

fn loose(w: f64, h: f64) -> BoxConstraints {
    BoxConstraints::loose(Size::new(w, h))
}

fn probe(t: &mut RenderTree, w: f64, h: f64) -> RenderId {
    t.insert(Probe::new(Size::new(w, h), Color::RED, counter()))
}

fn counted_probe(t: &mut RenderTree, w: f64, h: f64, paints: &Counter) -> RenderId {
    t.insert(Probe::new(Size::new(w, h), Color::BLUE, paints.clone()))
}

fn chain(t: &mut RenderTree, ids: &[RenderId]) {
    for pair in ids.windows(2) {
        t.append_child(pair[0], pair[1]).unwrap();
    }
}

#[track_caller]
fn assert_near(a: Offset, b: Offset) {
    assert!(
        (a.dx - b.dx).abs() < 1e-9 && (a.dy - b.dy).abs() < 1e-9,
        "{a:?} != {b:?}"
    );
}

#[track_caller]
fn assert_rect_near(a: Rect, b: Rect) {
    assert_near(a.top_left(), b.top_left());
    assert_near(a.bottom_right(), b.bottom_right());
}

fn geometry(t: &RenderTree, id: RenderId) -> SliverGeometry {
    t.sliver_geometry(id).unwrap()
}

/// The rects drawn, in absolute coordinates (translations only).
fn drawn(list: &DisplayList) -> Vec<Rect> {
    fn walk(list: &DisplayList, base: Offset, rects: &mut Vec<Rect>) {
        let mut current = base;
        let mut saved = Vec::new();
        for op in list.ops() {
            match op {
                DrawOp::Save | DrawOp::SaveLayer { .. } => saved.push(current),
                DrawOp::Restore => current = saved.pop().unwrap(),
                DrawOp::Transform(t) => current += t.is_translation().unwrap(),
                DrawOp::ClipRect(_) => {}
                DrawOp::DrawRect { rect, .. } => rects.push(rect.shift(current)),
                DrawOp::DrawDisplayList(inner) => walk(inner, current, rects),
                other => panic!("unexpected op {other:?}"),
            }
        }
    }
    let mut rects = Vec::new();
    walk(list, Offset::ZERO, &mut rects);
    rects
}

// ---- the transform API ----

/// padding (10, 20) > rotate 90 degrees about the center > scale 0.5 >
/// padding (5, 5) > 10 x 10 probe, laid out loose. Returns the root, the
/// rotation, the scale and the probe.
fn rotated_tree() -> (RenderTree, RenderId, RenderId, RenderId, RenderId) {
    let mut t = RenderTree::new();
    let root = t.insert(RenderPadding::new(EdgeInsets::ltrb(10.0, 20.0, 0.0, 0.0)));
    let rotate = t.insert(RenderTransform::new(Affine::rotate(FRAC_PI_2)).with_alignment(Alignment::CENTER));
    let scale = t.insert(RenderTransform::new(Affine::scale(0.5, 0.5)));
    let pad = t.insert(RenderPadding::new(EdgeInsets::all(5.0)));
    let p = probe(&mut t, 10.0, 10.0);
    chain(&mut t, &[root, rotate, scale, pad, p]);
    t.set_root(root).unwrap();
    t.layout(root, loose(200.0, 200.0)).unwrap();
    (t, root, rotate, scale, p)
}

#[test]
fn nested_transforms_with_rotation_map_points() {
    let (t, root, rotate, scale, p) = rotated_tree();
    assert_eq!(t.size(rotate), Some(Size::new(20.0, 20.0)));
    // By hand: probe (2, 4) > padding (7, 9) > scale (3.5, 4.5) > rotate
    // about (10, 10): (10, 10) + R(-6.5, -5.5) = (15.5, 3.5) > padding
    // (25.5, 23.5).
    let local = Offset::new(2.0, 4.0);
    assert_near(t.local_to_global(p, local), Offset::new(25.5, 23.5));
    assert_near(
        t.transform_to_ancestor(p, Some(rotate)).transform_point(local),
        Offset::new(15.5, 3.5),
    );
    assert_near(
        t.transform_to_ancestor(p, Some(scale)).transform_point(local),
        Offset::new(3.5, 4.5),
    );
    // To itself: identity. To a non-ancestor or None: global.
    assert!(t.transform_to_ancestor(p, Some(p)).is_identity());
    assert_near(
        t.transform_to_ancestor(scale, None).transform_point(Offset::ZERO),
        t.local_to_global(scale, Offset::ZERO),
    );
    assert_eq!(
        t.transform_to_ancestor(root, Some(p)),
        t.transform_to_ancestor(root, None)
    );
    assert_near(t.global_to_local(p, Offset::new(25.5, 23.5)).unwrap(), local);
    // The probe's box: x 12.5..17.5, y 2.5..7.5 inside the rotation.
    assert_rect_near(t.global_rect(p).unwrap(), Rect::from_ltrb(22.5, 22.5, 27.5, 27.5));
    assert_eq!(t.global_rect(root), Some(Rect::from_ltwh(0.0, 0.0, 30.0, 40.0)));
    // The parent's hook.
    assert_eq!(t.child_paint_transform(root), None);
    assert_eq!(
        t.child_paint_transform(scale).unwrap(),
        t.transform_to_ancestor(scale, Some(rotate))
    );
}

#[test]
fn hit_test_entries_carry_global_to_local_transforms() {
    let (t, root, rotate, scale, p) = rotated_tree();
    let global = Offset::new(25.5, 23.5);
    let hit = t.hit_test(root, global);
    assert_eq!(hit.target(), Some(p));
    assert_eq!(hit.path()[hit.path().len() - 1], root);
    for (entry, transform) in hit.entries_with_transforms() {
        assert_near(transform.transform_point(global), entry.local_position);
        let expected = t.global_to_local(entry.id, global).unwrap();
        assert_near(entry.local_position, expected);
    }
    assert_near(hit.entries[0].local_position, Offset::new(2.0, 4.0));
    assert_near(
        hit.transform_of(rotate).unwrap().transform_point(global),
        Offset::new(15.5, 3.5),
    );
    assert_near(
        hit.transform_of(scale).unwrap().transform_point(global),
        Offset::new(3.5, 4.5),
    );
    assert_eq!(
        hit.transform_of(root).unwrap().is_translation(),
        Some(Offset::ZERO)
    );
    assert_eq!(hit.transform(0), hit.transform_of(p));
    assert_eq!(hit.transform(99), None);
    // Outside the rotated content: nothing.
    assert!(t.hit_test(root, Offset::new(12.0, 22.0)).is_empty());
}

#[test]
fn degenerate_transforms_have_no_inverse() {
    let mut t = RenderTree::new();
    let flat = t.insert(RenderTransform::new(Affine::scale(0.0, 1.0)));
    let p = probe(&mut t, 10.0, 10.0);
    chain(&mut t, &[flat, p]);
    t.layout(flat, loose(100.0, 100.0)).unwrap();
    assert_eq!(t.global_to_local(p, Offset::new(1.0, 1.0)), None);
    assert_eq!(t.local_to_global(p, Offset::new(7.0, 3.0)), Offset::new(0.0, 3.0));
    assert_ne!(t.hit_test(flat, Offset::new(0.0, 3.0)).target(), Some(p));
    // Stale ids.
    t.remove_subtree(p).unwrap();
    assert_eq!(t.global_rect(p), None);
    assert!(t.transform_to_ancestor(p, None).is_identity());
}

#[test]
fn scrolled_viewports_map_points() {
    let mut t = RenderTree::new();
    let root = t.insert(RenderPadding::new(EdgeInsets::ltrb(3.0, 4.0, 0.0, 0.0)));
    let v = t.insert(RenderViewport::new(AxisDirection::Down).with_offset(50.0));
    t.append_child(root, v).unwrap();
    let mut boxes = Vec::new();
    for extent in [80.0, 150.0] {
        let s = t.insert(RenderSliverToBoxAdapter::new());
        let b = probe(&mut t, 100.0, extent);
        chain(&mut t, &[v, s, b]);
        boxes.push(b);
    }
    t.layout(root, tight(103.0, 204.0)).unwrap();
    // The second box starts at 80 - 50 below the viewport's top.
    assert_eq!(
        t.local_to_global(boxes[1], Offset::new(5.0, 5.0)),
        Offset::new(8.0, 39.0)
    );
    assert_eq!(
        t.global_to_local(boxes[0], Offset::new(8.0, 9.0)),
        Some(Offset::new(5.0, 55.0))
    );
    assert_eq!(
        t.global_rect(boxes[1]),
        Some(Rect::from_ltwh(3.0, 34.0, 100.0, 150.0))
    );
    let hit = t.hit_test(root, Offset::new(8.0, 39.0));
    assert_eq!(hit.target(), Some(boxes[1]));
    assert_eq!(
        hit.transform(0).unwrap().transform_point(Offset::new(8.0, 39.0)),
        Offset::new(5.0, 5.0)
    );

    // A single child viewport scrolls by paint alone: the transform follows.
    let mut t = RenderTree::new();
    let v = t.insert(RenderSingleChildViewport::new(AxisDirection::Down).with_offset(30.0));
    let b = probe(&mut t, 100.0, 500.0);
    chain(&mut t, &[v, b]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(
        t.local_to_global(b, Offset::new(1.0, 40.0)),
        Offset::new(1.0, 10.0)
    );
    assert!(RenderSingleChildViewport::set_offset(&mut t, v, 100.0));
    assert_eq!(
        t.local_to_global(b, Offset::new(1.0, 140.0)),
        Offset::new(1.0, 40.0)
    );
    let hit = t.hit_test(v, Offset::new(1.0, 40.0));
    assert_eq!(hit.entries[0].local_position, Offset::new(1.0, 140.0));
    assert_eq!(
        hit.transform(0).unwrap().transform_point(Offset::new(1.0, 40.0)),
        Offset::new(1.0, 140.0)
    );
}

#[test]
fn debug_dump_prints_transforms() {
    let (t, root, _, _, _) = rotated_tree();
    let dump = t.debug_dump(root);
    let lines: Vec<&str> = dump.lines().collect();
    // Each node shows the transform its parent paints it with, when that is
    // more than its offset: the rotation about (10, 10), then the scale.
    assert!(!lines[0].contains("transform="), "{dump}");
    assert!(!lines[1].contains("transform="), "{dump}");
    assert!(lines[2].contains(" transform=[0, 1, -1, 0, 20, 0] "), "{dump}");
    assert!(lines[3].contains(" transform=[0.5, 0, 0, 0.5, 0, 0] "), "{dump}");
    assert!(!lines[4].contains("transform="), "{dump}");
}

// ---- the centered viewport ----

/// A 100 x 200 downward viewport of adapters around probes of `extents`,
/// centered on the sliver at `center`.
fn centered(extents: &[f64], center: usize) -> (RenderTree, RenderId, Vec<RenderId>, Vec<RenderId>) {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::new(AxisDirection::Down));
    let mut slivers = Vec::new();
    let mut boxes = Vec::new();
    for &e in extents {
        let s = t.insert(RenderSliverToBoxAdapter::new());
        let b = probe(&mut t, 100.0, e);
        chain(&mut t, &[v, s, b]);
        slivers.push(s);
        boxes.push(b);
    }
    let center = slivers[center];
    t.update::<RenderViewport>(v, |vp| vp.center = Some(center));
    t.layout(v, tight(100.0, 200.0)).unwrap();
    (t, v, slivers, boxes)
}

fn vp(t: &RenderTree, id: RenderId) -> &RenderViewport {
    t.object::<RenderViewport>(id).unwrap()
}

#[test]
fn centered_viewport_geometry() {
    let (mut t, v, s, b) = centered(&[60.0, 40.0, 80.0, 150.0], 2);
    // At offset 0 the center sits at the top and the slivers before it are
    // above the viewport.
    assert_eq!(vp(&t, v).min_scroll_extent(), -100.0);
    assert_eq!(vp(&t, v).max_scroll_extent(), 30.0);
    let paint: Vec<f64> = s.iter().map(|&id| geometry(&t, id).paint_extent).collect();
    assert_eq!(paint, [0.0, 0.0, 80.0, 120.0]);
    assert_eq!(t.local_to_global(b[2], Offset::ZERO), Offset::ZERO);
    assert_eq!(t.local_to_global(b[3], Offset::ZERO), Offset::new(0.0, 80.0));

    // Scrolled 50 back: the reverse slivers grow upward from the center.
    RenderViewport::set_offset(&mut t, v, -50.0);
    t.flush_layout().unwrap();
    let paint: Vec<f64> = s.iter().map(|&id| geometry(&t, id).paint_extent).collect();
    assert_eq!(paint, [10.0, 40.0, 80.0, 70.0]);
    let tops: Vec<f64> = b
        .iter()
        .map(|&id| t.local_to_global(id, Offset::ZERO).dy)
        .collect();
    assert_eq!(tops, [-50.0, 10.0, 50.0, 130.0]);
    assert_eq!(t.sliver_constraints(s[1]).unwrap().scroll_offset, 0.0);
    // A's leading (bottom) edge is still inside the viewport.
    assert_eq!(t.sliver_constraints(s[0]).unwrap().scroll_offset, 0.0);
    assert_eq!(t.sliver_constraints(s[0]).unwrap().remaining_paint_extent, 10.0);
    let c0 = t.sliver_constraints(s[0]).unwrap();
    assert_eq!(c0.axis_direction, AxisDirection::Down);
    assert_eq!(c0.growth_direction, GrowthDirection::Reverse);
    assert_eq!(
        t.sliver_constraints(s[3]).unwrap().growth_direction,
        GrowthDirection::Forward
    );

    // Paint order: before the center first to last, then the end down to
    // the center, so the center is on top.
    let rects = drawn(&t.paint(v).unwrap());
    assert_eq!(
        rects,
        [
            Rect::from_ltwh(0.0, -50.0, 100.0, 60.0),
            Rect::from_ltwh(0.0, 10.0, 100.0, 40.0),
            Rect::from_ltwh(0.0, 130.0, 100.0, 150.0),
            Rect::from_ltwh(0.0, 50.0, 100.0, 80.0),
        ]
    );
    // Hit testing reaches the reverse slivers.
    let hit = t.hit_test(v, Offset::new(5.0, 5.0));
    assert_eq!(hit.target(), Some(b[0]));
    assert_eq!(hit.entries[0].local_position, Offset::new(5.0, 55.0));
    assert_eq!(
        t.hit_test(v, Offset::new(5.0, 20.0)).entries[0].local_position,
        Offset::new(5.0, 10.0)
    );
    assert_eq!(t.hit_test(v, Offset::new(5.0, 140.0)).target(), Some(b[3]));

    // Revealing: the forward sliver at its scroll offset, the reverse one
    // at the negative offset that puts its leading (top) edge at the top.
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, s[3], 0.0), Some(80.0));
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, s[0], 0.0), Some(-100.0));
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, b[1], 0.0), Some(-40.0));
}

#[test]
fn centered_viewport_with_anchor() {
    let (mut t, v, s, b) = centered(&[60.0, 40.0, 80.0, 150.0], 2);
    t.update::<RenderViewport>(v, |vp| vp.anchor = 0.5);
    t.flush_layout().unwrap();
    // The center starts half way down: everything before it just fits.
    let tops: Vec<f64> = b
        .iter()
        .map(|&id| t.local_to_global(id, Offset::ZERO).dy)
        .collect();
    assert_eq!(tops, [0.0, 60.0, 100.0, 180.0]);
    assert_eq!(geometry(&t, s[3]).paint_extent, 20.0);
    // min(0, -100 + 200 * 0.5) and max(0, 230 - 200 * 0.5).
    assert_eq!(vp(&t, v).min_scroll_extent(), 0.0);
    assert_eq!(vp(&t, v).max_scroll_extent(), 130.0);
    // Revealing accounts for the anchor, for slivers and boxes alike.
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, s[2], 0.0), Some(100.0));
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, b[2], 0.0), Some(100.0));
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, s[0], 0.0), Some(0.0));
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, b[0], 0.0), Some(0.0));

    // Center on the first sliver: nothing before it, the plain viewport.
    let (t, v, _, b) = centered(&[60.0, 40.0], 0);
    assert_eq!(vp(&t, v).min_scroll_extent(), 0.0);
    assert_eq!(t.local_to_global(b[1], Offset::ZERO), Offset::new(0.0, 60.0));

    // Center on the last sliver: all content before it.
    let (mut t, v, s, b) = centered(&[60.0, 40.0, 30.0], 2);
    assert_eq!(vp(&t, v).min_scroll_extent(), -100.0);
    assert_eq!(vp(&t, v).max_scroll_extent(), 0.0);
    RenderViewport::set_offset(&mut t, v, -100.0);
    t.flush_layout().unwrap();
    let tops: Vec<f64> = b
        .iter()
        .map(|&id| t.local_to_global(id, Offset::ZERO).dy)
        .collect();
    assert_eq!(tops, [0.0, 60.0, 100.0]);
    assert!(geometry(&t, s[0]).visible);
}

#[test]
fn a_stale_center_falls_back_to_the_first_sliver() {
    let (mut t, v, s, b) = centered(&[60.0, 40.0], 1);
    t.remove_subtree(s[1]).unwrap();
    t.flush_layout().unwrap();
    assert_eq!(vp(&t, v).min_scroll_extent(), 0.0);
    assert_eq!(t.local_to_global(b[0], Offset::ZERO), Offset::ZERO);
}

// ---- the persistent header ----

/// A 100 x 200 downward viewport holding a header of `mode` (40 to 100)
/// around a probe, then a 1000 long adapter. Returns the viewport, the
/// header, its probe, the adapter and its probe.
fn header_setup(
    mode: PersistentHeaderMode,
) -> (RenderTree, RenderId, RenderId, RenderId, RenderId, RenderId) {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::new(AxisDirection::Down));
    let h = t.insert(RenderSliverPersistentHeader::new(mode, 40.0, 100.0));
    let hb = probe(&mut t, 0.0, 0.0);
    chain(&mut t, &[v, h, hb]);
    let s = t.insert(RenderSliverToBoxAdapter::new());
    let sb = probe(&mut t, 100.0, 1000.0);
    chain(&mut t, &[v, s, sb]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    (t, v, h, hb, s, sb)
}

fn header(t: &RenderTree, id: RenderId) -> &RenderSliverPersistentHeader {
    t.object::<RenderSliverPersistentHeader>(id).unwrap()
}

fn scroll(t: &mut RenderTree, v: RenderId, offset: f64, direction: ScrollDirection) {
    t.update::<RenderViewport>(v, |vp| vp.user_scroll_direction = direction);
    RenderViewport::set_offset(t, v, offset);
    t.flush_layout().unwrap();
}

fn top(t: &RenderTree, id: RenderId) -> f64 {
    t.local_to_global(id, Offset::ZERO).dy
}

#[test]
fn scrolling_header_shrinks_then_leaves() {
    let (mut t, v, h, hb, s, sb) = header_setup(PersistentHeaderMode::Scrolling);
    assert_eq!(t.size(hb), Some(Size::new(100.0, 100.0)));
    assert_eq!(geometry(&t, h).scroll_extent, 100.0);
    assert_eq!(top(&t, sb), 100.0);
    scroll(&mut t, v, 30.0, ScrollDirection::Reverse);
    assert_eq!(header(&t, h).shrink_offset(), 30.0);
    assert_eq!(
        t.size(hb),
        Some(Size::new(100.0, 70.0)),
        "laid out tight at the current extent"
    );
    assert_eq!((top(&t, hb), top(&t, sb)), (0.0, 70.0));
    scroll(&mut t, v, 80.0, ScrollDirection::Reverse);
    assert_eq!(header(&t, h).shrink_offset(), 80.0);
    assert_eq!(header(&t, h).child_extent(), 40.0);
    assert_eq!(geometry(&t, h).paint_extent, 20.0);
    assert_eq!(header(&t, h).child_main_axis_position(), -20.0);
    assert_eq!((top(&t, hb), top(&t, sb)), (-20.0, 20.0));
    assert!(!header(&t, h).overlaps_content());
    scroll(&mut t, v, 150.0, ScrollDirection::Reverse);
    assert!(!geometry(&t, h).visible);
    assert_eq!(t.hit_test(v, Offset::new(5.0, 5.0)).target(), Some(sb));
    assert_eq!(geometry(&t, s).paint_extent, 200.0);
}

#[test]
fn pinned_header_stays_and_obstructs() {
    let (mut t, v, h, hb, s, sb) = header_setup(PersistentHeaderMode::Pinned);
    scroll(&mut t, v, 80.0, ScrollDirection::Reverse);
    let g = geometry(&t, h);
    assert_eq!(
        (g.layout_extent, g.paint_extent, g.max_scroll_obstruction_extent),
        (20.0, 40.0, 40.0)
    );
    assert_eq!(t.sliver_constraints(s).unwrap().overlap, 20.0);
    // Flutter's overlapsContent: whether the header itself is overlapped.
    assert!(!header(&t, h).overlaps_content());
    assert_eq!((top(&t, hb), top(&t, sb)), (0.0, 20.0));
    scroll(&mut t, v, 300.0, ScrollDirection::Reverse);
    let g = geometry(&t, h);
    assert_eq!((g.layout_extent, g.paint_extent), (0.0, 40.0));
    assert_eq!(t.sliver_constraints(s).unwrap().overlap, 40.0);
    assert_eq!(top(&t, hb), 0.0);
    assert_eq!(top(&t, sb), -200.0);
    // The header paints over the list and is hit first.
    assert_eq!(t.hit_test(v, Offset::new(5.0, 10.0)).target(), Some(hb));
    assert_eq!(t.hit_test(v, Offset::new(5.0, 50.0)).target(), Some(sb));
    let rects = drawn(&t.paint(v).unwrap());
    assert_eq!(rects.last(), Some(&Rect::from_ltwh(0.0, 0.0, 100.0, 40.0)));
    assert_eq!(
        RenderViewport::max_scroll_obstruction_extent_before(&t, v, s),
        Some(40.0)
    );
    assert_eq!(
        RenderViewport::max_scroll_obstruction_extent_before(&t, v, h),
        Some(0.0)
    );
    // Revealing the list's top accounts for the pinned header.
    assert_eq!(RenderViewport::offset_to_reveal(&t, v, sb, 0.0), Some(60.0));
}

#[test]
fn floating_header_reappears_on_reverse_scroll() {
    let (mut t, v, h, hb, _, sb) = header_setup(PersistentHeaderMode::Floating);
    scroll(&mut t, v, 200.0, ScrollDirection::Reverse);
    assert!(!geometry(&t, h).visible);
    assert_eq!(header(&t, h).shrink_offset(), 100.0);
    // Scrolling back 30: the header slides in by 30 at its minimum size.
    scroll(&mut t, v, 170.0, ScrollDirection::Forward);
    assert_eq!(geometry(&t, h).paint_extent, 30.0);
    assert_eq!(geometry(&t, h).layout_extent, 0.0);
    assert_eq!(header(&t, h).shrink_offset(), 70.0);
    assert_eq!(header(&t, h).child_extent(), 40.0);
    assert_eq!(top(&t, hb), -10.0);
    assert!(header(&t, h).overlaps_content());
    assert_eq!(top(&t, sb), -70.0);
    // 50 more: it grows.
    scroll(&mut t, v, 120.0, ScrollDirection::Forward);
    assert_eq!(geometry(&t, h).paint_extent, 80.0);
    assert_eq!(t.size(hb), Some(Size::new(100.0, 80.0)));
    assert_eq!(top(&t, hb), 0.0);
    // Scrolling on toward the end shrinks it again, without expanding.
    scroll(&mut t, v, 140.0, ScrollDirection::Reverse);
    assert_eq!(geometry(&t, h).paint_extent, 60.0);
    // Without a forward scroll it does not come back.
    scroll(&mut t, v, 400.0, ScrollDirection::Reverse);
    scroll(&mut t, v, 390.0, ScrollDirection::Idle);
    assert!(!geometry(&t, h).visible);
}

#[test]
fn floating_pinned_header_never_leaves() {
    let (mut t, v, h, hb, _, _) = header_setup(PersistentHeaderMode::FloatingPinned);
    scroll(&mut t, v, 200.0, ScrollDirection::Reverse);
    let g = geometry(&t, h);
    assert_eq!(
        (g.paint_extent, g.layout_extent, g.max_scroll_obstruction_extent),
        (40.0, 0.0, 40.0)
    );
    assert_eq!(top(&t, hb), 0.0);
    scroll(&mut t, v, 170.0, ScrollDirection::Forward);
    assert_eq!(geometry(&t, h).paint_extent, 40.0);
    scroll(&mut t, v, 120.0, ScrollDirection::Forward);
    assert_eq!(geometry(&t, h).paint_extent, 80.0);
    assert_eq!(t.size(hb), Some(Size::new(100.0, 80.0)));
}

#[test]
fn header_extents_are_sanitized() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::new(AxisDirection::Down));
    let h = t.insert(RenderSliverPersistentHeader::new(
        PersistentHeaderMode::Pinned,
        50.0,
        f64::NAN,
    ));
    chain(&mut t, &[v, h]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    let g = geometry(&t, h);
    assert_eq!((g.scroll_extent, g.paint_extent), (50.0, 50.0));
}

// ---- the sliver proxies ----

fn wrapped(object: impl RenderObject) -> (RenderTree, RenderId, RenderId, RenderId, RenderId) {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::new(AxisDirection::Down));
    let proxy = t.insert(object);
    let s = t.insert(RenderSliverToBoxAdapter::new());
    let b = probe(&mut t, 100.0, 50.0);
    chain(&mut t, &[v, proxy, s, b]);
    let after = t.insert(RenderSliverToBoxAdapter::new());
    let ab = probe(&mut t, 100.0, 50.0);
    chain(&mut t, &[v, after, ab]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    (t, v, proxy, b, ab)
}

/// Counts the save layers in `list`, nested lists included.
fn count_layers(list: &DisplayList, layers: &mut usize) {
    for op in list.ops() {
        match op {
            DrawOp::SaveLayer { .. } => *layers += 1,
            DrawOp::DrawDisplayList(inner) => count_layers(inner, layers),
            _ => {}
        }
    }
}

#[test]
fn sliver_opacity_ignore_pointer_and_offstage() {
    let (t, v, proxy, b, ab) = wrapped(RenderSliverOpacity::new(0.5));
    assert_eq!(geometry(&t, proxy).paint_extent, 50.0);
    assert_eq!(top(&t, ab), 50.0);
    let list = t.paint(v).unwrap();
    let mut layers = 0;
    count_layers(&list, &mut layers);
    assert_eq!(layers, 1);
    assert_eq!(t.hit_test(v, Offset::new(5.0, 5.0)).target(), Some(b));

    let (t, v, _, b, _) = wrapped(RenderSliverOpacity::new(0.0));
    assert_eq!(
        drawn(&t.paint(v).unwrap()).len(),
        1,
        "transparent content is skipped"
    );
    assert_eq!(t.hit_test(v, Offset::new(5.0, 5.0)).target(), Some(b));

    let (t, v, proxy, _, ab) = wrapped(RenderSliverIgnorePointer::new(true));
    assert_eq!(geometry(&t, proxy).paint_extent, 50.0);
    assert_eq!(
        t.hit_test(v, Offset::new(5.0, 5.0)).path(),
        [v],
        "only the viewport"
    );
    assert_eq!(t.hit_test(v, Offset::new(5.0, 55.0)).target(), Some(ab));
    assert_eq!(drawn(&t.paint(v).unwrap()).len(), 2);

    let (mut t, v, proxy, b, ab) = wrapped(RenderSliverOffstage::new(true));
    assert_eq!(geometry(&t, proxy), SliverGeometry::ZERO);
    assert_eq!(top(&t, ab), 0.0, "takes no space");
    assert_eq!(
        drawn(&t.paint(v).unwrap()),
        [Rect::from_ltwh(0.0, 0.0, 100.0, 50.0)]
    );
    assert_eq!(t.hit_test(v, Offset::new(5.0, 5.0)).target(), Some(ab));
    assert_eq!(t.size(b), Some(Size::new(100.0, 50.0)), "still laid out");
    t.update::<RenderSliverOffstage>(proxy, |o| o.offstage = false);
    t.flush_layout().unwrap();
    assert_eq!(top(&t, ab), 50.0);
}

// ---- keep-alive ----

/// Plays the widget layer for one lazy list of 50 long items.
struct Builder {
    list: RenderId,
    built: BTreeMap<usize, RenderId>,
    builds: usize,
    layouts: Counter,
}

impl Builder {
    fn pump(&mut self, t: &mut RenderTree) {
        for _ in 0..20 {
            let requests = t.service_mut::<SliverChildRequests>().unwrap().drain();
            if requests.is_empty() {
                return;
            }
            for (_, request) in requests {
                for &dead in &request.remove {
                    self.built.retain(|_, c| *c != dead);
                    t.remove_subtree(dead).unwrap();
                }
                for index in request.needed().into_iter().flatten() {
                    if self.built.contains_key(&index) {
                        continue;
                    }
                    let child = t.insert(crate::test_support::Fixed::new(
                        Size::new(100.0, 50.0),
                        self.layouts.clone(),
                    ));
                    t.set_parent_data(child, SliverMultiBoxParentData::new(index));
                    let after = self.built.range(..index).next_back().map(|(_, c)| *c);
                    t.insert_child_after(self.list, child, after).unwrap();
                    self.built.insert(index, child);
                    self.builds += 1;
                }
            }
            t.flush_layout().unwrap();
        }
        panic!("the request loop did not converge");
    }
}

#[test]
fn kept_alive_children_stay_attached_but_dormant() {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let v = t.insert(RenderViewport::new(AxisDirection::Down).with_cache_extent(0.0));
    let list = t.insert(RenderSliverList::new(Some(100), 50.0));
    chain(&mut t, &[v, list]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    let mut builder = Builder {
        list,
        built: BTreeMap::new(),
        builds: 0,
        layouts: counter(),
    };
    builder.pump(&mut t);
    assert_eq!(builder.built.keys().copied().collect::<Vec<_>>(), [0, 1, 2, 3]);
    let kept = builder.built[&1];
    assert!(t.update_parent_data::<SliverMultiBoxParentData>(kept, |d| d.keep_alive = true));
    assert!(t.needs_layout(list));
    t.flush_layout().unwrap();
    assert!(t.update_parent_data::<SliverMultiBoxParentData>(kept, |d| d.keep_alive = true));
    assert!(!t.needs_layout(list), "unchanged data marks nothing");
    builder.pump(&mut t);

    RenderViewport::set_offset(&mut t, v, 1000.0);
    t.flush_layout().unwrap();
    builder.pump(&mut t);
    // Item 1 was not removed with the others.
    assert_eq!(t.parent(kept), Some(list));
    assert_eq!(
        builder.built.keys().copied().collect::<Vec<_>>(),
        [1, 20, 21, 22, 23]
    );
    let placed = t
        .object::<RenderSliverList>(list)
        .unwrap()
        .placed_children()
        .to_vec();
    assert!(!placed.contains(&kept));
    assert_eq!(placed.len(), 4);
    // Not painted, not hit.
    let rects = drawn(&t.paint(v).unwrap());
    assert_eq!(rects.len(), 0, "Fixed does not paint");
    assert!(
        t.hit_test(v, Offset::new(5.0, 5.0))
            .path()
            .iter()
            .all(|&id| id != kept)
    );
    // Not laid out while dormant.
    let layouts = builder.layouts.get();
    RenderViewport::set_offset(&mut t, v, 1010.0);
    t.flush_layout().unwrap();
    builder.pump(&mut t);
    assert_eq!(builder.layouts.get() - layouts, 1, "only the new item 24");
    assert_eq!(t.parent(kept), Some(list));

    // Back at the top it is placed again without being rebuilt.
    let builds = builder.builds;
    RenderViewport::set_offset(&mut t, v, 0.0);
    t.flush_layout().unwrap();
    builder.pump(&mut t);
    assert_eq!(builder.built[&1], kept);
    assert_eq!(builder.builds - builds, 3, "items 0, 2 and 3 only");
    assert_eq!(t.local_to_global(kept, Offset::ZERO), Offset::new(0.0, 50.0));
    let placed = t
        .object::<RenderSliverList>(list)
        .unwrap()
        .placed_children()
        .to_vec();
    assert!(placed.contains(&kept));

    // Dropping keep-alive lets the list remove it once out of range.
    RenderViewport::set_offset(&mut t, v, 1000.0);
    t.flush_layout().unwrap();
    builder.pump(&mut t);
    t.update_parent_data::<SliverMultiBoxParentData>(kept, |d| d.keep_alive = false);
    t.flush_layout().unwrap();
    builder.pump(&mut t);
    assert_eq!(t.parent(kept), None);
    assert!(!builder.built.contains_key(&1));
}

// ---- leader and follower ----

/// A test stack holding `[200 x 200 box > repaint boundary > stack >
/// follower > 5 x 5 probe]` and
/// `[padding (30, 40) > leader > 20 x 10 probe]`. Returns the tree, the
/// stack, the padding, the follower, its probe and the leader's probe.
fn linked(follower: RenderFollowerLayer, paints: &Counter) -> (RenderTree, [RenderId; 5]) {
    let mut t = RenderTree::new();
    let stack = t.insert(Stack);
    let full = t.insert(RenderConstrainedBox::new(tight(200.0, 200.0)));
    let boundary = t.insert(RenderRepaintBoundary::new());
    let inner = t.insert(Stack);
    let f = t.insert(follower);
    let fb = counted_probe(&mut t, 5.0, 5.0, paints);
    chain(&mut t, &[stack, full, boundary, inner, f, fb]);
    let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(30.0, 40.0, 0.0, 0.0)));
    let leader = t.insert(RenderLeaderLayer::new(LayerLink(7)));
    let lb = probe(&mut t, 20.0, 10.0);
    chain(&mut t, &[stack, pad, leader, lb]);
    t.set_root(stack).unwrap();
    t.layout(stack, loose(200.0, 200.0)).unwrap();
    (t, [stack, pad, f, fb, lb])
}

#[test]
fn follower_paints_and_hits_at_its_leader() {
    let paints = counter();
    let follower = RenderFollowerLayer::new(LayerLink(7)).with_offset(Offset::new(0.0, 10.0));
    let (mut t, [stack, pad, f, fb, _]) = linked(follower, &paints);
    // Laid out before its leader, painted before it, still right.
    assert_eq!(t.local_to_global(fb, Offset::ZERO), Offset::new(30.0, 50.0));
    assert_eq!(t.global_rect(fb), Some(Rect::from_ltwh(30.0, 50.0, 5.0, 5.0)));
    let rects = drawn(&t.flush_paint(stack).unwrap());
    assert!(
        rects.contains(&Rect::from_ltwh(30.0, 50.0, 5.0, 5.0)),
        "{rects:?}"
    );
    let hit = t.hit_test(stack, Offset::new(32.0, 52.0));
    assert_eq!(&hit.path()[..2], [fb, f]);
    assert_eq!(hit.entries[0].local_position, Offset::new(2.0, 2.0));
    assert_eq!(
        hit.transform(0).unwrap().transform_point(Offset::new(32.0, 52.0)),
        Offset::new(2.0, 2.0)
    );
    // Its own box at the origin is not hit.
    assert!(!t.hit_test(stack, Offset::new(1.0, 1.0)).path().contains(&fb));

    // The leader moves: the follower repaints though its boundary is clean.
    let before = paints.get();
    t.update::<RenderPadding>(pad, |p| p.padding = EdgeInsets::ltrb(60.0, 40.0, 0.0, 0.0));
    t.flush_layout().unwrap();
    let rects = drawn(&t.flush_paint(stack).unwrap());
    assert!(
        rects.contains(&Rect::from_ltwh(60.0, 50.0, 5.0, 5.0)),
        "{rects:?}"
    );
    assert_eq!(paints.get() - before, 1);
    // Nothing moved: no repaint.
    let before = paints.get();
    t.flush_paint(stack).unwrap();
    assert_eq!(paints.get(), before);
}

#[test]
fn follower_anchors_and_unlinked() {
    let paints = counter();
    let follower =
        RenderFollowerLayer::new(LayerLink(7)).with_anchors(Alignment::BOTTOM_RIGHT, Alignment::TOP_RIGHT);
    let (t, [_, _, _, fb, _]) = linked(follower, &paints);
    // Leader bottom right (50, 50), minus the follower's own 5 wide right.
    assert_eq!(t.local_to_global(fb, Offset::ZERO), Offset::new(45.0, 50.0));

    let follower = RenderFollowerLayer::new(LayerLink(8)).with_offset(Offset::new(3.0, 4.0));
    let (t, [stack, _, _, fb, _]) = linked(follower, &paints);
    assert_eq!(t.layer_link_leader(LayerLink(8)), None);
    assert!(t.layer_link_leader(LayerLink(7)).is_some());
    assert_eq!(
        t.local_to_global(fb, Offset::ZERO),
        Offset::new(3.0, 4.0),
        "shown when unlinked"
    );

    let follower = RenderFollowerLayer::new(LayerLink(8)).with_show_when_unlinked(false);
    let (mut t, [stack2, _, _, fb, _]) = linked(follower, &paints);
    let rects = drawn(&t.flush_paint(stack2).unwrap());
    assert_eq!(
        rects,
        [Rect::from_ltwh(30.0, 40.0, 20.0, 10.0)],
        "only the leader's probe"
    );
    assert!(!t.hit_test(stack2, Offset::new(1.0, 1.0)).path().contains(&fb));
    let _ = stack;
}

#[test]
fn follower_follows_a_rotated_leader_and_cycles_stop() {
    let mut t = RenderTree::new();
    let stack = t.insert(Stack);
    let rotate = t.insert(RenderTransform::new(Affine::rotate(FRAC_PI_2)).with_alignment(Alignment::CENTER));
    let leader = t.insert(RenderLeaderLayer::new(LayerLink(1)));
    let lb = probe(&mut t, 20.0, 20.0);
    chain(&mut t, &[stack, rotate, leader, lb]);
    let f = t.insert(RenderFollowerLayer::new(LayerLink(1)).with_offset(Offset::new(5.0, 0.0)));
    let fb = probe(&mut t, 2.0, 2.0);
    chain(&mut t, &[stack, f, fb]);
    t.layout(stack, loose(100.0, 100.0)).unwrap();
    // The leader's (5, 0) after a quarter turn about (10, 10) is (20, 5).
    assert_near(t.local_to_global(fb, Offset::ZERO), Offset::new(20.0, 5.0));
    let hit = t.hit_test(stack, Offset::new(19.5, 5.5));
    assert_eq!(hit.target(), Some(fb));
    assert_near(hit.entries[0].local_position, Offset::new(0.5, 0.5));

    // Two followers that each follow a leader inside the other.
    let mut t = RenderTree::new();
    let stack = t.insert(Stack);
    let mut ends = Vec::new();
    for (own, other) in [(1, 2), (2, 1)] {
        let f = t.insert(RenderFollowerLayer::new(LayerLink(other)).with_offset(Offset::new(1.0, 0.0)));
        let l = t.insert(RenderLeaderLayer::new(LayerLink(own)));
        let b = probe(&mut t, 2.0, 2.0);
        chain(&mut t, &[stack, f, l, b]);
        ends.push(b);
    }
    t.layout(stack, loose(100.0, 100.0)).unwrap();
    let p = t.local_to_global(ends[0], Offset::ZERO);
    assert!(p.dx.is_finite() && p.dy.is_finite());
    t.flush_paint(stack).unwrap();
    let _ = t.hit_test(stack, Offset::new(1.0, 1.0));
}

// ---- scroll semantics ----

fn id_of_label(owner: &SemanticsOwner, text: &str) -> NodeId {
    owner
        .find_by_label(text)
        .unwrap_or_else(|| panic!("no {text:?}:\n{}", owner.debug_dump()))
}

fn label(text: &str) -> SemanticsProperties {
    SemanticsProperties {
        label: Some(text.into()),
        ..SemanticsProperties::default()
    }
}

/// A 200 x 200 viewport scrolled to `offset` over a fixed extent list of
/// 20 rows 100 long, each `indexed(i) > container("row i") > box`, as a
/// list view builds them.
fn indexed_list(offset: f64, implicit: bool) -> RenderTree {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let mut viewport = RenderViewport::new(AxisDirection::Down).with_offset(offset);
    viewport.allow_implicit_scrolling = implicit;
    let v = t.insert(viewport);
    let list = t.insert(RenderSliverFixedExtentList::new(100.0, Some(20)));
    chain(&mut t, &[v, list]);
    t.set_root(v).unwrap();
    t.layout(v, tight(200.0, 200.0)).unwrap();
    let request = t
        .service_mut::<SliverChildRequests>()
        .unwrap()
        .remove(list)
        .unwrap();
    for i in request.first_needed..=request.last_needed {
        let indexed = t.insert(RenderIndexedSemantics::new(i));
        let row = t.insert(RenderSemanticsAnnotations::new(label(&format!("row {i}"))).with_container(true));
        let b = t.insert(RenderConstrainedBox::new(tight(200.0, 100.0)));
        chain(&mut t, &[indexed, row, b]);
        t.set_parent_data(indexed, SliverMultiBoxParentData::new(i));
        t.append_child(list, indexed).unwrap();
    }
    t.flush_layout().unwrap();
    t
}

#[test]
fn viewport_semantics_report_counts_and_indices() {
    let mut t = indexed_list(250.0, false);
    let mut owner = SemanticsOwner::new();
    assert!(t.flush_semantics(&mut owner).is_some());
    assert_eq!(t.last_semantics_error(), None);
    let root = owner.data(NodeId::ROOT).unwrap();
    assert_eq!(root.scroll_child_count, Some(20), "{}", owner.debug_dump());
    // Rows 0 and 1 are in the cache area before the viewport, hidden: the
    // first visible row is 2.
    assert_eq!(root.scroll_index, Some(2), "{}", owner.debug_dump());
    assert!(!root.has_flag(SemanticsFlag::HasImplicitScrolling));
    // Each indexed box is a node (as in Flutter, it is a semantics
    // boundary), the direct child of the scrollable, holding the row.
    // Offsets 0 to 700 are kept (250 of cache on each side): rows 0 to 6.
    let direct = owner.children(NodeId::ROOT);
    assert_eq!(direct.len(), 7);
    for (i, &id) in direct.iter().enumerate() {
        assert_eq!(
            owner.data(id).unwrap().index_in_parent,
            Some(i),
            "{}",
            owner.debug_dump()
        );
        assert_eq!(owner.node(id).unwrap().index_in_parent(), Some(i));
        let row = id_of_label(&owner, &format!("row {i}"));
        assert_eq!(owner.parent(row), Some(id));
        assert_eq!(owner.data(row).unwrap().index_in_parent, None);
    }
    assert!(owner.debug_dump().contains("indexInParent: 3"));
    let semantic = t.root().unwrap();
    assert_eq!(vp(&t, semantic).semantic_child_count(), Some(20));

    let mut t = indexed_list(0.0, true);
    let mut owner = SemanticsOwner::new();
    t.flush_semantics(&mut owner).unwrap();
    let root = owner.data(NodeId::ROOT).unwrap();
    assert_eq!(root.scroll_index, Some(0));
    assert!(root.has_flag(SemanticsFlag::HasImplicitScrolling));
}

#[test]
fn last_semantics_error_reports_failed_flushes() {
    let mut t = RenderTree::new();
    let mut owner = SemanticsOwner::new();
    let root = t.insert(RenderSemanticsAnnotations::new(label("x")).with_container(true));
    t.set_root(root).unwrap();
    assert!(t.flush_semantics(&mut owner).is_none());
    assert_eq!(t.last_semantics_error(), Some(SemanticsError::NeedsLayout(root)));
    t.layout(root, tight(10.0, 10.0)).unwrap();
    assert!(t.flush_semantics(&mut owner).is_some());
    assert_eq!(t.last_semantics_error(), None);
}
