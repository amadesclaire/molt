//! Tests for the sliver protocol, the viewports and the scrolling render
//! objects. The lazy list tests play the widget layer's part: they drain
//! [`SliverChildRequests`], build or remove children, and flush again.

use std::collections::BTreeMap;

use molt_core::{AxisDirection, BoxConstraints, Color, EdgeInsets, Offset, Rect, Size};
use molt_paint::{DisplayList, DrawOp};

use crate::objects::sliver_multi_box::index_to_f64;
use crate::objects::viewport::DEFAULT_CACHE_EXTENT;
use crate::test_support::{Counter, Fixed, Probe, assert_consistent, counter};
use crate::{
    Dirty, LayoutCtx, LayoutError, LayoutProtocol, RenderColoredBox, RenderId, RenderObject,
    RenderShrinkWrappingViewport, RenderSingleChildViewport, RenderSliverFillRemaining,
    RenderSliverFillViewport, RenderSliverFixedExtentList, RenderSliverGrid, RenderSliverList,
    RenderSliverPadding, RenderSliverToBoxAdapter, RenderTree, RenderViewport, SliverChildRequests,
    SliverConstraints, SliverGeometry, SliverGridDelegate, SliverMultiBoxParentData,
};

fn tight(w: f64, h: f64) -> BoxConstraints {
    BoxConstraints::tight(Size::new(w, h))
}

/// A probe box `extent` long on `direction`'s axis (the cross extent comes
/// from the tight constraints).
fn item(t: &mut RenderTree, direction: AxisDirection, extent: f64) -> RenderId {
    t.insert(Probe::new(
        Size::from_axes(direction.axis(), extent, 1000.0),
        Color::RED,
        counter(),
    ))
}

/// A viewport toward `direction` with adapters around boxes of `extents`.
/// Returns the viewport, the adapters and the boxes.
fn adapters(
    t: &mut RenderTree,
    direction: AxisDirection,
    extents: &[f64],
) -> (RenderId, Vec<RenderId>, Vec<RenderId>) {
    let viewport = t.insert(RenderViewport::new(direction));
    let mut slivers = Vec::new();
    let mut boxes = Vec::new();
    for &e in extents {
        let b = item(t, direction, e);
        let s = t.insert(RenderSliverToBoxAdapter::new());
        t.append_child(s, b).unwrap();
        t.append_child(viewport, s).unwrap();
        slivers.push(s);
        boxes.push(b);
    }
    (viewport, slivers, boxes)
}

fn viewport(t: &RenderTree, id: RenderId) -> &RenderViewport {
    t.object::<RenderViewport>(id).unwrap()
}

fn geometry(t: &RenderTree, id: RenderId) -> SliverGeometry {
    t.sliver_geometry(id).unwrap()
}

/// Absolute top-left of `id`: the sum of offsets up to `root`.
fn absolute(t: &RenderTree, root: RenderId, id: RenderId) -> Offset {
    let mut p = Offset::ZERO;
    let mut cur = id;
    while cur != root {
        p += t.offset(cur).unwrap();
        cur = t.parent(cur).unwrap();
    }
    p
}

/// The rects drawn, in absolute coordinates, and the clip rects.
fn drawn(list: &DisplayList) -> (Vec<Rect>, Vec<Rect>) {
    fn walk(list: &DisplayList, base: Offset, rects: &mut Vec<Rect>, clips: &mut Vec<Rect>) {
        let mut current = base;
        let mut saved = Vec::new();
        for op in list.ops() {
            match op {
                DrawOp::Save => saved.push(current),
                DrawOp::Restore => current = saved.pop().unwrap(),
                DrawOp::Transform(t) => current += t.is_translation().unwrap(),
                DrawOp::ClipRect(r) => clips.push(r.shift(current)),
                DrawOp::DrawRect { rect, .. } => rects.push(rect.shift(current)),
                DrawOp::DrawDisplayList(inner) => walk(inner, current, rects, clips),
                other => panic!("unexpected op {other:?}"),
            }
        }
    }
    let (mut rects, mut clips) = (Vec::new(), Vec::new());
    walk(list, Offset::ZERO, &mut rects, &mut clips);
    (rects, clips)
}

// ---- viewport with adapters ----

#[test]
fn vertical_adapters_at_several_offsets() {
    let mut t = RenderTree::new();
    let (v, s, b) = adapters(&mut t, AxisDirection::Down, &[80.0, 150.0, 60.0]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(viewport(&t, v).max_scroll_extent(), 90.0);
    assert_eq!(viewport(&t, v).min_scroll_extent(), 0.0);
    assert_eq!(viewport(&t, v).viewport_dimension(), 200.0);
    assert_eq!(geometry(&t, s[0]).paint_extent, 80.0);
    assert_eq!(geometry(&t, s[1]).paint_extent, 120.0);
    assert!(geometry(&t, s[1]).has_visual_overflow);
    assert_eq!(geometry(&t, s[2]).paint_extent, 0.0);
    assert!(!geometry(&t, s[2]).visible);
    assert_eq!(
        s.iter().map(|&id| t.offset(id).unwrap()).collect::<Vec<_>>(),
        [
            Offset::new(0.0, 0.0),
            Offset::new(0.0, 80.0),
            Offset::new(0.0, 230.0)
        ]
    );
    assert_eq!(
        t.size(s[1]),
        Some(Size::new(100.0, 120.0)),
        "a sliver's size is its painted region"
    );
    assert_eq!(t.size(b[1]), Some(Size::new(100.0, 150.0)));
    // The cache area: 250 after the viewport.
    let c0 = t.sliver_constraints(s[0]).unwrap();
    assert_eq!(c0.remaining_cache_extent, 200.0 + DEFAULT_CACHE_EXTENT);
    assert_eq!(c0.cache_origin, 0.0);

    RenderViewport::set_offset(&mut t, v, 50.0);
    assert!(t.needs_layout(v));
    t.flush_layout().unwrap();
    assert_eq!(geometry(&t, s[0]).paint_extent, 30.0);
    assert_eq!(geometry(&t, s[1]).paint_extent, 150.0);
    assert_eq!(geometry(&t, s[2]).paint_extent, 20.0);
    assert_eq!(t.sliver_constraints(s[1]).unwrap().scroll_offset, 0.0);
    assert_eq!(t.sliver_constraints(s[0]).unwrap().cache_origin, -50.0);
    let abs: Vec<Offset> = b.iter().map(|&id| absolute(&t, v, id)).collect();
    assert_eq!(
        abs,
        [
            Offset::new(0.0, -50.0),
            Offset::new(0.0, 30.0),
            Offset::new(0.0, 180.0)
        ]
    );
    let (rects, clips) = drawn(&t.paint(v).unwrap());
    assert_eq!(clips, [Rect::from_ltwh(0.0, 0.0, 100.0, 200.0)], "overflow clips");
    // Painted last to first: the first sliver ends up on top.
    assert_eq!(
        rects,
        [
            Rect::from_ltwh(0.0, 180.0, 100.0, 60.0),
            Rect::from_ltwh(0.0, 30.0, 100.0, 150.0),
            Rect::from_ltwh(0.0, -50.0, 100.0, 80.0),
        ]
    );

    // Scrolled past the first sliver: it is not painted.
    RenderViewport::set_offset(&mut t, v, 90.0);
    t.flush_layout().unwrap();
    assert!(!geometry(&t, s[0]).visible);
    assert_eq!(t.sliver_constraints(s[1]).unwrap().scroll_offset, 10.0);
    assert_eq!(absolute(&t, v, b[1]), Offset::new(0.0, -10.0));
    assert_eq!(absolute(&t, v, b[2]), Offset::new(0.0, 140.0));
    let (rects, _) = drawn(&t.paint(v).unwrap());
    assert_eq!(rects.len(), 2);
    assert_consistent(&t);
}

#[test]
fn horizontal_and_reversed_adapters() {
    // Right: the vertical numbers on the x axis.
    let mut t = RenderTree::new();
    let (v, s, b) = adapters(&mut t, AxisDirection::Right, &[80.0, 150.0, 60.0]);
    t.layout(v, tight(200.0, 100.0)).unwrap();
    RenderViewport::set_offset(&mut t, v, 50.0);
    t.flush_layout().unwrap();
    assert_eq!(viewport(&t, v).max_scroll_extent(), 90.0);
    assert_eq!(geometry(&t, s[0]).paint_extent, 30.0);
    let abs: Vec<Offset> = b.iter().map(|&id| absolute(&t, v, id)).collect();
    assert_eq!(
        abs,
        [
            Offset::new(-50.0, 0.0),
            Offset::new(30.0, 0.0),
            Offset::new(180.0, 0.0)
        ]
    );
    assert_eq!(t.size(b[0]), Some(Size::new(80.0, 100.0)));

    // Up: the first sliver sits at the bottom and content grows upward.
    let mut t = RenderTree::new();
    let (v, s, b) = adapters(&mut t, AxisDirection::Up, &[80.0, 150.0, 60.0]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(t.offset(s[0]), Some(Offset::new(0.0, 120.0)));
    assert_eq!(absolute(&t, v, b[0]), Offset::new(0.0, 120.0));
    // The second item is cut at the top: its leading (bottom) part shows.
    assert_eq!(t.offset(s[1]), Some(Offset::new(0.0, 0.0)));
    assert_eq!(absolute(&t, v, b[1]), Offset::new(0.0, -30.0));
    RenderViewport::set_offset(&mut t, v, 50.0);
    t.flush_layout().unwrap();
    let abs: Vec<Offset> = b.iter().map(|&id| absolute(&t, v, id)).collect();
    assert_eq!(
        abs,
        [
            Offset::new(0.0, 170.0),
            Offset::new(0.0, 20.0),
            Offset::new(0.0, -40.0)
        ]
    );
    assert_eq!(t.offset(s[2]), Some(Offset::new(0.0, 0.0)));

    // Left mirrors Up on the x axis.
    let mut t = RenderTree::new();
    let (v, _, b) = adapters(&mut t, AxisDirection::Left, &[80.0, 150.0, 60.0]);
    t.layout(v, tight(200.0, 100.0)).unwrap();
    RenderViewport::set_offset(&mut t, v, 50.0);
    t.flush_layout().unwrap();
    let abs: Vec<Offset> = b.iter().map(|&id| absolute(&t, v, id)).collect();
    assert_eq!(
        abs,
        [
            Offset::new(170.0, 0.0),
            Offset::new(20.0, 0.0),
            Offset::new(-40.0, 0.0)
        ]
    );
}

#[test]
fn anchor_moves_the_zero_offset() {
    let mut t = RenderTree::new();
    let (v, s, _) = adapters(&mut t, AxisDirection::Down, &[80.0, 150.0]);
    t.update::<RenderViewport>(v, |vp| vp.anchor = 0.5);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(t.offset(s[0]), Some(Offset::new(0.0, 100.0)));
    assert_eq!(geometry(&t, s[1]).paint_extent, 20.0);
    // max = 230 - 200 * 0.5.
    assert_eq!(viewport(&t, v).max_scroll_extent(), 130.0);
    assert_eq!(viewport(&t, v).min_scroll_extent(), 0.0);
}

#[test]
fn empty_viewport_and_overscroll() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    assert_eq!(t.layout(v, tight(100.0, 200.0)), Ok(Size::new(100.0, 200.0)));
    assert_eq!(viewport(&t, v).max_scroll_extent(), 0.0);
    assert!(t.paint(v).unwrap().ops().is_empty());

    // A negative offset (overscroll at the top) pushes content down.
    let (v, s, _) = adapters(&mut t, AxisDirection::Down, &[80.0]);
    t.update::<RenderViewport>(v, |vp| vp.offset = -30.0);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(t.offset(s[0]), Some(Offset::new(0.0, 30.0)));
    assert_eq!(t.sliver_constraints(s[0]).unwrap().overlap, -30.0);
}

// ---- protocol errors ----

#[test]
fn protocol_misuse_is_reported_not_panicking() {
    let mut t = RenderTree::new();
    // A box directly under a viewport.
    let v = t.insert(RenderViewport::default());
    let b = t.insert(RenderColoredBox::new(Color::RED));
    t.append_child(v, b).unwrap();
    assert_eq!(
        t.layout(v, tight(100.0, 100.0)),
        Err(LayoutError::WrongProtocol {
            id: b,
            expected: LayoutProtocol::Box
        })
    );
    assert_eq!(geometry(&t, b), SliverGeometry::ZERO);

    // A sliver laid out as a box.
    let s = t.insert(RenderSliverToBoxAdapter::new());
    assert_eq!(
        t.layout(s, tight(10.0, 10.0)),
        Err(LayoutError::WrongProtocol {
            id: s,
            expected: LayoutProtocol::Sliver
        })
    );
    assert_eq!(t.size(s), Some(Size::new(10.0, 10.0)));

    // Unbounded viewport.
    let v = t.insert(RenderViewport::default());
    assert_eq!(
        t.layout(v, BoxConstraints::new(0.0, 100.0, 0.0, f64::INFINITY)),
        Err(LayoutError::UnboundedViewport(v))
    );
    assert_eq!(t.size(v), Some(Size::new(100.0, 0.0)));
}

/// A sliver that returns whatever geometry it is told to.
#[derive(Debug)]
struct Scripted(SliverGeometry);

impl RenderObject for Scripted {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        ctx.report_wrong_protocol(LayoutProtocol::Sliver);
        constraints.smallest()
    }

    fn perform_sliver_layout(&mut self, _ctx: &mut LayoutCtx<'_>, _c: SliverConstraints) -> SliverGeometry {
        self.0
    }
}

#[test]
fn invalid_geometry_is_sanitized() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    let bad = SliverGeometry::from_extents(f64::NAN, 500.0, 10.0);
    let s = t.insert(Scripted(bad));
    t.append_child(v, s).unwrap();
    // NaN never compares equal, so match instead of comparing.
    assert!(matches!(
        t.layout(v, tight(100.0, 200.0)),
        Err(LayoutError::InvalidSliverGeometry { id, geometry }) if id == s && geometry.paint_extent == 500.0
    ));
    let g = geometry(&t, s);
    assert_eq!(g.paint_extent, 200.0);
    assert_eq!(g.scroll_extent, 0.0);
    assert!(g.is_valid_for(&t.sliver_constraints(s).unwrap()));
}

// ---- scroll offset correction ----

/// A sliver 300 long that refuses scroll offsets past 50 by asking for a
/// correction.
#[derive(Debug)]
struct Clamping;

impl RenderObject for Clamping {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        ctx.report_wrong_protocol(LayoutProtocol::Sliver);
        constraints.smallest()
    }

    fn perform_sliver_layout(&mut self, _ctx: &mut LayoutCtx<'_>, c: SliverConstraints) -> SliverGeometry {
        if c.scroll_offset > 50.0 {
            return SliverGeometry::correction(50.0 - c.scroll_offset);
        }
        let paint = c.calculate_paint_offset(0.0, 300.0);
        SliverGeometry::from_extents(300.0, paint, 300.0)
    }
}

#[test]
fn viewport_applies_corrections_and_exposes_them() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default().with_offset(120.0));
    let s = t.insert(Clamping);
    t.append_child(v, s).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(viewport(&t, v).offset, 50.0);
    assert_eq!(viewport(&t, v).applied_correction(), -70.0);
    assert_eq!(t.sliver_constraints(s).unwrap().scroll_offset, 50.0);
    assert_eq!(geometry(&t, s).paint_extent, 200.0);

    // No correction needed: the applied amount resets.
    RenderViewport::set_offset(&mut t, v, 10.0);
    t.flush_layout().unwrap();
    assert_eq!(viewport(&t, v).applied_correction(), 0.0);
    assert_eq!(viewport(&t, v).offset, 10.0);
}

/// Always asks for a correction: the viewport gives up after its cycles and
/// still lays everything out.
#[test]
fn endless_corrections_terminate() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    let s = t.insert(Scripted(SliverGeometry::correction(1.0)));
    let (after, _, _) = adapters(&mut t, AxisDirection::Down, &[40.0]);
    let after_sliver = t.first_child(after).unwrap();
    t.detach(after_sliver).unwrap();
    t.append_child(v, s).unwrap();
    t.append_child(v, after_sliver).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(viewport(&t, v).applied_correction(), 10.0);
    assert!(
        !t.needs_layout(after_sliver),
        "the last attempt lays out every child"
    );
    assert_eq!(t.offset(after_sliver), Some(Offset::ZERO));
    t.paint(v).unwrap();
}

// ---- the lazy list, with a fake widget layer ----

/// An opaque list item `extent` long that counts its layouts.
#[derive(Debug)]
struct Item {
    extent: f64,
    layouts: Counter,
}

impl RenderObject for Item {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.layouts.set(self.layouts.get() + 1);
        constraints.constrain(Size::new(1000.0, self.extent))
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }
}

/// Plays the widget layer for one lazy sliver.
struct FakeLayer {
    sliver: RenderId,
    built: BTreeMap<usize, RenderId>,
    extent: fn(usize) -> f64,
    layouts: Counter,
    built_total: usize,
}

impl FakeLayer {
    fn new(sliver: RenderId, extent: fn(usize) -> f64) -> Self {
        Self {
            sliver,
            built: BTreeMap::new(),
            extent,
            layouts: counter(),
            built_total: 0,
        }
    }

    /// Drains requests and applies them until none remain, flushing layout
    /// after each round. Returns the number of rounds.
    fn pump(&mut self, t: &mut RenderTree) -> usize {
        for round in 0..20 {
            let requests = t.service_mut::<SliverChildRequests>().unwrap().drain();
            if requests.is_empty() {
                return round;
            }
            for (id, request) in requests {
                assert_eq!(id, self.sliver);
                for &dead in &request.remove {
                    self.built.retain(|_, c| *c != dead);
                    t.remove_subtree(dead).unwrap();
                }
                for index in request.needed().into_iter().flatten() {
                    if self.built.contains_key(&index) {
                        continue;
                    }
                    let child = t.insert(Item {
                        extent: (self.extent)(index),
                        layouts: self.layouts.clone(),
                    });
                    t.set_parent_data(child, SliverMultiBoxParentData::new(index));
                    let after = self.built.range(..index).next_back().map(|(_, c)| *c);
                    t.insert_child_after(self.sliver, child, after).unwrap();
                    self.built.insert(index, child);
                    self.built_total += 1;
                }
            }
            t.flush_layout().unwrap();
        }
        panic!("the request loop did not converge");
    }
}

fn varying(i: usize) -> f64 {
    30.0 + 10.0 * index_to_f64(i % 5)
}

/// Total extent of the first `n` children of [`varying`].
fn varying_offset(n: usize) -> f64 {
    (0..n).map(varying).sum()
}

fn list_setup(count: usize, extent: fn(usize) -> f64) -> (RenderTree, RenderId, FakeLayer) {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let v = t.insert(RenderViewport::default());
    let list = t.insert(RenderSliverList::new(Some(count), 50.0));
    t.append_child(v, list).unwrap();
    t.layout(v, tight(100.0, 600.0)).unwrap();
    (t, v, FakeLayer::new(list, extent))
}

fn list(t: &RenderTree, id: RenderId) -> &RenderSliverList {
    t.object::<RenderSliverList>(id).unwrap()
}

/// Every placed child sits where the extents before it put it.
fn assert_placed_exactly(t: &RenderTree, v: RenderId, layer: &FakeLayer) {
    let placed = list(t, layer.sliver).placed_children().to_vec();
    assert!(!placed.is_empty());
    let scroll = viewport(t, v).offset;
    for id in placed {
        let data = t.parent_data::<SliverMultiBoxParentData>(id).unwrap();
        let expected = varying_offset(data.index);
        assert_eq!(data.layout_offset, Some(expected), "child {}", data.index);
        assert_eq!(absolute(t, v, id).dy, expected - scroll);
    }
}

#[test]
fn lazy_list_builds_only_viewport_and_cache() {
    let (mut t, v, mut layer) = list_setup(1000, varying);
    let rounds = layer.pump(&mut t);
    assert!(rounds <= 3, "{rounds} rounds");
    // [0, 600 + 250) needs children up to offset 850.
    let last = *layer.built.keys().last().unwrap();
    assert_eq!(*layer.built.keys().next().unwrap(), 0);
    assert!(varying_offset(last) < 850.0 && varying_offset(last + 1) >= 850.0);
    assert_eq!(layer.built.len(), last + 1);
    assert_eq!(list(&t, layer.sliver).placed_children().len(), layer.built.len());
    assert_placed_exactly(&t, v, &layer);
    // The estimate: 1000 children at the average extent so far.
    let max = viewport(&t, v).max_scroll_extent();
    assert!(max > 40_000.0 && max < 60_000.0, "{max}");
    assert!(t.service::<SliverChildRequests>().unwrap().is_empty());
    assert_consistent(&t);
}

#[test]
fn lazy_list_scrolls_far_recycles_and_reaches_the_exact_end() {
    let (mut t, v, mut layer) = list_setup(1000, varying);
    layer.pump(&mut t);

    // A big jump: children around the new offset only, old ones recycled.
    RenderViewport::set_offset(&mut t, v, 30_000.0);
    t.flush_layout().unwrap();
    let rounds = layer.pump(&mut t);
    assert!(rounds <= 4, "{rounds} rounds");
    assert!(layer.built.len() <= 40, "{} children", layer.built.len());
    assert!(
        *layer.built.keys().next().unwrap() > 400,
        "early children are gone"
    );
    let placed = list(&t, layer.sliver).placed_children().len();
    assert_eq!(placed, layer.built.len());
    // The children cover the visible area.
    let first = list(&t, layer.sliver).placed_children()[0];
    assert!(absolute(&t, v, first).dy <= -250.0 + 1e-9);

    // Back to the top, then walk to the end the way a drag would, clamped
    // to the current max scroll extent.
    RenderViewport::set_offset(&mut t, v, 0.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    assert_placed_exactly(&t, v, &layer);
    let mut worst = 0;
    loop {
        let (offset, max) = (viewport(&t, v).offset, viewport(&t, v).max_scroll_extent());
        if offset >= max {
            break;
        }
        RenderViewport::set_offset(&mut t, v, (offset + 1500.0).min(max));
        t.flush_layout().unwrap();
        worst = worst.max(layer.pump(&mut t));
        assert!(layer.built.len() <= 40);
    }
    assert!(worst <= 3, "{worst} rounds");
    // Exact at the end: total extent 50000 minus the viewport.
    assert_eq!(varying_offset(1000), 50_000.0);
    assert_eq!(viewport(&t, v).max_scroll_extent(), 49_400.0);
    assert_eq!(viewport(&t, v).offset, 49_400.0);
    assert!(layer.built.contains_key(&999));
    assert_placed_exactly(&t, v, &layer);
    assert_consistent(&t);
}

#[test]
fn lazy_list_corrects_when_children_above_grew() {
    fn grown(i: usize) -> f64 {
        if i < 8 { 100.0 } else { 50.0 }
    }
    let (mut t, v, mut layer) = list_setup(100, |_| 50.0);
    RenderViewport::set_offset(&mut t, v, 500.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    // Children 0..=4 sit above the cache area and are gone.
    assert_eq!(*layer.built.keys().next().unwrap(), 5);
    // The children above change while they are not built.
    layer.extent = grown;
    RenderViewport::set_offset(&mut t, v, 0.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    let vp = viewport(&t, v);
    assert!(vp.applied_correction() > 0.0 || vp.offset > 0.0);
    // Whatever the corrections, the result is consistent: child 0 at
    // offset 0 and every child after the one before.
    let placed = list(&t, layer.sliver).placed_children().to_vec();
    let mut expected = None;
    for id in placed {
        let d = *t.parent_data::<SliverMultiBoxParentData>(id).unwrap();
        if d.index == 0 {
            assert_eq!(d.layout_offset, Some(0.0));
        }
        if let Some(e) = expected {
            assert_eq!(d.layout_offset, Some(e));
        }
        expected = Some(d.layout_offset.unwrap() + t.size(id).unwrap().height);
    }
    assert!(t.service::<SliverChildRequests>().unwrap().is_empty());
}

#[test]
fn lazy_list_without_service_or_with_bad_children() {
    // No service: lays out what it has, records nothing, never panics.
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    let l = t.insert(RenderSliverList::new(None, f64::NAN));
    t.append_child(v, l).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(geometry(&t, l).paint_extent, 0.0);
    assert_eq!(viewport(&t, v).max_scroll_extent(), f64::INFINITY);

    // Children without parent data or out of order are strays: asked to be
    // removed, never painted.
    t.insert_service(SliverChildRequests::new());
    let ok = t.insert(Fixed::new(Size::new(1.0, 40.0), counter()));
    t.set_parent_data(ok, SliverMultiBoxParentData::new(0));
    let stray = t.insert(Fixed::new(Size::new(1.0, 40.0), counter()));
    let backwards = t.insert(Fixed::new(Size::new(1.0, 40.0), counter()));
    t.set_parent_data(backwards, SliverMultiBoxParentData::new(0));
    for c in [ok, stray, backwards] {
        t.append_child(l, c).unwrap();
    }
    t.update::<RenderSliverList>(l, |s| s.child_count = Some(1));
    t.flush_layout().unwrap();
    let request = t
        .service::<SliverChildRequests>()
        .unwrap()
        .get(l)
        .unwrap()
        .clone();
    assert_eq!(request.remove, [stray, backwards]);
    assert_eq!(request.needed(), Some(0..=0));
    assert!(request.underflow);
    assert_eq!(list(&t, l).placed_children(), [ok]);
    assert_eq!(viewport(&t, v).max_scroll_extent(), 0.0);
    t.paint(v).unwrap();

    // child_count 0: nothing needed, everything removed.
    t.update::<RenderSliverList>(l, |s| s.child_count = Some(0));
    t.flush_layout().unwrap();
    let request = t
        .service::<SliverChildRequests>()
        .unwrap()
        .get(l)
        .unwrap()
        .clone();
    assert_eq!(request.needed(), None);
    assert_eq!(request.remove.len(), 3);
}

// ---- fixed extent list and grid ----

#[test]
fn fixed_extent_list_index_math() {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let v = t.insert(RenderViewport::default().with_offset(1000.0));
    let l = t.insert(RenderSliverFixedExtentList::new(40.0, Some(100)));
    t.append_child(v, l).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    // Cache area [750, 1450): children 18 (750 / 40 = 18.75) to 36.
    let request = t
        .service::<SliverChildRequests>()
        .unwrap()
        .get(l)
        .unwrap()
        .clone();
    assert_eq!(request.needed(), Some(18..=36));
    assert_eq!(
        viewport(&t, v).max_scroll_extent(),
        4000.0 - 200.0,
        "exact before any child exists"
    );
    let mut layer = FakeLayer::new(l, |_| 0.0);
    assert_eq!(layer.pump(&mut t), 1, "one round: the range is exact");
    assert_eq!(
        layer.built.keys().copied().collect::<Vec<_>>(),
        (18..=36).collect::<Vec<_>>()
    );
    for (&i, &id) in &layer.built {
        assert_eq!(
            t.size(id),
            Some(Size::new(100.0, 40.0)),
            "tight to the item extent"
        );
        assert_eq!(absolute(&t, v, id).dy, 40.0 * index_to_f64(i) - 1000.0);
    }
    assert_eq!(geometry(&t, l).paint_extent, 200.0);

    // The end of the list.
    RenderViewport::set_offset(&mut t, v, 3800.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    assert_eq!(*layer.built.keys().last().unwrap(), 99);
    assert_eq!(*layer.built.keys().next().unwrap(), 88, "3550 / 40 = 88.75");
    assert_eq!(absolute(&t, v, layer.built[&99]).dy, 160.0);

    // Past the end: nothing needed.
    RenderViewport::set_offset(&mut t, v, 10_000.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    assert!(layer.built.is_empty());
    assert_eq!(geometry(&t, l).scroll_extent, 4000.0);

    // Exact boundaries count as the boundary.
    assert_eq!(crate::objects::min_child_index_for_scroll_offset(80.0, 40.0), 2);
    assert_eq!(crate::objects::max_child_index_for_scroll_offset(80.0, 40.0), 1);
    assert_eq!(crate::objects::max_child_index_for_scroll_offset(81.0, 40.0), 2);
    assert_eq!(crate::objects::min_child_index_for_scroll_offset(5.0, 0.0), 0);
}

#[test]
fn fill_viewport_pages() {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let v = t.insert(
        RenderViewport::new(AxisDirection::Right)
            .with_offset(250.0)
            .with_cache_extent(0.0),
    );
    let l = t.insert(RenderSliverFillViewport::new(1.0, Some(5)));
    t.append_child(v, l).unwrap();
    t.layout(v, tight(200.0, 100.0)).unwrap();
    let mut layer = FakeLayer::new(l, |_| 0.0);
    layer.pump(&mut t);
    assert_eq!(layer.built.keys().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(t.size(layer.built[&1]), Some(Size::new(200.0, 100.0)));
    assert_eq!(absolute(&t, v, layer.built[&1]), Offset::new(-50.0, 0.0));
    assert_eq!(viewport(&t, v).max_scroll_extent(), 800.0);
}

#[test]
fn grid_index_math() {
    let mut t = RenderTree::new();
    t.insert_service(SliverChildRequests::new());
    let v = t.insert(RenderViewport::default().with_offset(400.0));
    let delegate = SliverGridDelegate::fixed_cross_axis_count(4).with_spacing(10.0, 0.0);
    let g = t.insert(RenderSliverGrid::new(delegate, Some(100)));
    t.append_child(v, g).unwrap();
    t.layout(v, tight(200.0, 200.0)).unwrap();
    // Tiles 50 x 50, rows every 60. Cache area [150, 850): rows 2 to 14.
    let request = t
        .service::<SliverChildRequests>()
        .unwrap()
        .get(g)
        .unwrap()
        .clone();
    assert_eq!(request.needed(), Some(8..=59));
    // 25 rows: 25 * 60 - 10.
    assert_eq!(viewport(&t, v).max_scroll_extent(), 1490.0 - 200.0);
    let mut layer = FakeLayer::new(g, |_| 0.0);
    assert_eq!(layer.pump(&mut t), 1);
    let tile = layer.built[&13]; // row 3, column 1
    assert_eq!(t.size(tile), Some(Size::new(50.0, 50.0)));
    assert_eq!(absolute(&t, v, tile), Offset::new(50.0, 180.0 - 400.0));
    assert_eq!(
        t.parent_data::<SliverMultiBoxParentData>(tile)
            .unwrap()
            .layout_offset,
        Some(180.0)
    );

    // Max cross axis extent 70 in 200: three columns of 200 / 3.
    let layout = SliverGridDelegate::max_cross_axis_extent(70.0).layout(&t.sliver_constraints(g).unwrap());
    assert_eq!(layout.cross_axis_count, 3);
    assert!((layout.child_cross_axis_extent - 200.0 / 3.0).abs() < 1e-12);
    assert_eq!(
        layout.geometry_for_child_index(5).cross_axis_offset,
        2.0 * layout.cross_axis_stride
    );
    assert_eq!(layout.compute_max_scroll_offset(7), 3.0 * layout.main_axis_stride);
    assert_eq!(layout.min_child_index_for_scroll_offset(150.0), 6);

    // A reversed cross axis puts index 0 at the far end.
    t.update::<RenderViewport>(v, |vp| vp.cross_axis_direction = AxisDirection::Left);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    assert_eq!(absolute(&t, v, layer.built[&8]).dx, 150.0);
    assert_eq!(absolute(&t, v, layer.built[&9]).dx, 100.0);
}

// ---- single-child slivers ----

#[test]
fn padding_sliver() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    let pad = t.insert(RenderSliverPadding::new(EdgeInsets::ltrb(10.0, 20.0, 30.0, 40.0)));
    let adapter = t.insert(RenderSliverToBoxAdapter::new());
    let b = item(&mut t, AxisDirection::Down, 80.0);
    t.append_child(v, pad).unwrap();
    t.append_child(pad, adapter).unwrap();
    t.append_child(adapter, b).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    let g = geometry(&t, pad);
    assert_eq!(
        (g.scroll_extent, g.paint_extent, g.layout_extent),
        (140.0, 140.0, 140.0)
    );
    assert_eq!(t.offset(adapter), Some(Offset::new(10.0, 20.0)));
    assert_eq!(
        t.size(b),
        Some(Size::new(60.0, 80.0)),
        "cross axis padding narrows the child"
    );
    assert_eq!(
        t.sliver_constraints(adapter).unwrap().preceding_scroll_extent,
        20.0
    );

    RenderViewport::set_offset(&mut t, v, 30.0);
    t.flush_layout().unwrap();
    let g = geometry(&t, pad);
    assert_eq!((g.paint_extent, g.scroll_extent), (110.0, 140.0));
    assert_eq!(t.sliver_constraints(adapter).unwrap().scroll_offset, 10.0);
    assert_eq!(t.offset(adapter), Some(Offset::new(10.0, 0.0)));
    assert_eq!(absolute(&t, v, b), Offset::new(10.0, -10.0));

    // Reversed: the bottom padding comes first.
    t.update::<RenderViewport>(v, |vp| {
        vp.axis_direction = AxisDirection::Up;
        vp.offset = 0.0;
    });
    t.flush_layout().unwrap();
    assert_eq!(t.offset(pad), Some(Offset::new(0.0, 60.0)));
    assert_eq!(t.offset(adapter), Some(Offset::new(10.0, 20.0)));
    assert_eq!(absolute(&t, v, b), Offset::new(10.0, 80.0));

    // Without a child the padding is the whole sliver.
    let lone = t.insert(RenderSliverPadding::new(EdgeInsets::symmetric(5.0, 15.0)));
    let v2 = t.insert(RenderViewport::default());
    t.append_child(v2, lone).unwrap();
    t.layout(v2, tight(100.0, 200.0)).unwrap();
    assert_eq!(geometry(&t, lone).scroll_extent, 30.0);
}

/// A box 300 tall that reports that as its max intrinsic height.
#[derive(Debug)]
struct Tall;

impl RenderObject for Tall {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, c: BoxConstraints) -> Size {
        c.constrain(Size::new(0.0, 300.0))
    }

    fn compute_max_intrinsic_height(&self, _ctx: &mut crate::IntrinsicCtx<'_>, _w: f64) -> f64 {
        300.0
    }
}

#[test]
fn fill_remaining_both_modes() {
    for (has_scroll_body, child_extent, max_scroll) in [(false, 120.0, 0.0), (true, 120.0, 80.0)] {
        let mut t = RenderTree::new();
        let (v, _, _) = adapters(&mut t, AxisDirection::Down, &[80.0]);
        let fill = t.insert(RenderSliverFillRemaining::new(has_scroll_body));
        let b = t.insert(Fixed::new(Size::ZERO, counter()));
        t.append_child(fill, b).unwrap();
        t.append_child(v, fill).unwrap();
        t.layout(v, tight(100.0, 200.0)).unwrap();
        assert_eq!(
            t.size(b),
            Some(Size::new(100.0, child_extent)),
            "{has_scroll_body}"
        );
        assert_eq!(viewport(&t, v).max_scroll_extent(), max_scroll);
        assert_eq!(absolute(&t, v, b), Offset::new(0.0, 80.0));
    }
    // A child taller than the space left keeps its intrinsic height.
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    let fill = t.insert(RenderSliverFillRemaining::new(false));
    let b = t.insert(Tall);
    t.append_child(fill, b).unwrap();
    t.append_child(v, fill).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert_eq!(t.size(b), Some(Size::new(100.0, 300.0)));
    assert_eq!(viewport(&t, v).max_scroll_extent(), 100.0);
}

// ---- other viewports ----

#[test]
fn shrink_wrapping_viewport_sizes_to_content() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderShrinkWrappingViewport::default());
    for e in [80.0, 60.0] {
        let b = item(&mut t, AxisDirection::Down, e);
        let s = t.insert(RenderSliverToBoxAdapter::new());
        t.append_child(s, b).unwrap();
        t.append_child(v, s).unwrap();
    }
    let loose = BoxConstraints::new(100.0, 100.0, 0.0, 300.0);
    assert_eq!(t.layout(v, loose), Ok(Size::new(100.0, 140.0)));
    let unbounded = BoxConstraints::new(100.0, 100.0, 0.0, f64::INFINITY);
    assert_eq!(t.layout(v, unbounded), Ok(Size::new(100.0, 140.0)));
    let short = BoxConstraints::new(100.0, 100.0, 0.0, 100.0);
    assert_eq!(t.layout(v, short), Ok(Size::new(100.0, 100.0)));
    let vp = t.object::<RenderShrinkWrappingViewport>(v).unwrap();
    assert_eq!((vp.max_scroll_extent(), vp.viewport_dimension()), (40.0, 100.0));
    assert!(vp.has_visual_overflow());
    let (_, clips) = drawn(&t.paint(v).unwrap());
    assert_eq!(clips.len(), 1);

    // Reversed: content at the bottom of the shrunk viewport.
    t.update::<RenderShrinkWrappingViewport>(v, |vp| vp.axis_direction = AxisDirection::Up);
    t.layout(v, loose).unwrap();
    let first = t.first_child(v).unwrap();
    assert_eq!(t.offset(first), Some(Offset::new(0.0, 60.0)));

    let empty = t.insert(RenderShrinkWrappingViewport::default());
    assert_eq!(t.layout(empty, loose), Ok(Size::new(100.0, 0.0)));
}

#[test]
fn single_child_viewport_scrolls_and_clamps() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderSingleChildViewport::default().with_offset(120.0));
    let b = item(&mut t, AxisDirection::Down, 500.0);
    t.append_child(v, b).unwrap();
    t.layout(v, tight(100.0, 200.0)).unwrap();
    let vp = t.object::<RenderSingleChildViewport>(v).unwrap();
    assert_eq!((vp.max_scroll_extent(), vp.viewport_dimension()), (300.0, 200.0));
    assert_eq!(t.size(b), Some(Size::new(100.0, 500.0)));
    assert_eq!(t.offset(b), Some(Offset::new(0.0, -120.0)));
    let (rects, clips) = drawn(&t.paint(v).unwrap());
    assert_eq!(rects, [Rect::from_ltwh(0.0, -120.0, 100.0, 500.0)]);
    assert_eq!(clips.len(), 1);
    assert_eq!(
        t.hit_test(v, Offset::new(5.0, 10.0)).entries[0].local_position,
        Offset::new(5.0, 130.0)
    );

    // Changing the offset only repaints, and may overscroll until layout.
    t.flush_paint(v).unwrap();
    assert!(RenderSingleChildViewport::set_offset(&mut t, v, 400.0));
    assert!(t.needs_paint(v) && !t.needs_layout(v));
    assert_eq!(t.offset(b), Some(Offset::new(0.0, -400.0)));
    t.mark_needs_layout(v);
    t.flush_layout().unwrap();
    let vp = t.object::<RenderSingleChildViewport>(v).unwrap();
    assert_eq!((vp.offset, vp.applied_correction()), (300.0, -100.0));
    assert_eq!(t.offset(b), Some(Offset::new(0.0, -300.0)));

    // Up: offset zero shows the bottom of the child.
    t.update::<RenderSingleChildViewport>(v, |vp| {
        vp.axis_direction = AxisDirection::Up;
        vp.offset = 0.0;
    });
    t.flush_layout().unwrap();
    assert_eq!(t.offset(b), Some(Offset::new(0.0, -300.0)));

    // A child that fits does not clip.
    let small = t.insert(RenderSingleChildViewport::default());
    let c = item(&mut t, AxisDirection::Down, 50.0);
    t.append_child(small, c).unwrap();
    assert_eq!(
        t.layout(small, BoxConstraints::loose(Size::new(100.0, 200.0))),
        Ok(Size::new(100.0, 50.0))
    );
    assert!(drawn(&t.paint(small).unwrap()).1.is_empty());
}

// ---- hit testing ----

#[test]
fn hit_testing_through_a_scrolled_viewport() {
    let mut t = RenderTree::new();
    let (v, s, b) = adapters(&mut t, AxisDirection::Down, &[80.0, 150.0, 60.0]);
    t.update::<RenderViewport>(v, |vp| vp.offset = 50.0);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    let hit = t.hit_test(v, Offset::new(10.0, 10.0));
    assert_eq!(hit.path(), [b[0], s[0], v]);
    assert_eq!(hit.entries[0].local_position, Offset::new(10.0, 60.0));
    assert_eq!(hit.entries[1].local_position, Offset::new(10.0, 10.0));
    assert_eq!(t.hit_test(v, Offset::new(10.0, 100.0)).target(), Some(b[1]));
    assert_eq!(
        t.hit_test(v, Offset::new(10.0, 195.0)).entries[0].local_position,
        Offset::new(10.0, 15.0)
    );
    // Clipped-out content is not hit: the third box reaches y = 240.
    assert!(t.hit_test(v, Offset::new(10.0, 230.0)).is_empty());
    // A sliver scrolled out entirely is skipped.
    RenderViewport::set_offset(&mut t, v, 90.0);
    t.flush_layout().unwrap();
    assert_eq!(t.hit_test(v, Offset::new(10.0, 0.0)).target(), Some(b[1]));

    // Reversed.
    t.update::<RenderViewport>(v, |vp| {
        vp.axis_direction = AxisDirection::Up;
        vp.offset = 50.0;
    });
    t.flush_layout().unwrap();
    let hit = t.hit_test(v, Offset::new(10.0, 190.0));
    assert_eq!(hit.path(), [b[0], s[0], v]);
    assert_eq!(hit.entries[0].local_position, Offset::new(10.0, 20.0));
    assert_eq!(t.hit_test(v, Offset::new(10.0, 5.0)).target(), Some(b[2]));
}

#[test]
fn hit_testing_a_lazy_list_skips_cached_children() {
    let (mut t, v, mut layer) = list_setup(1000, |_| 50.0);
    RenderViewport::set_offset(&mut t, v, 525.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    // Child 10 spans [500, 550), so y = 10 is 35 into it.
    let hit = t.hit_test(v, Offset::new(3.0, 10.0));
    assert_eq!(hit.target(), Some(layer.built[&10]));
    assert_eq!(hit.entries[0].local_position, Offset::new(3.0, 35.0));
    assert_eq!(hit.path()[1], layer.sliver);
    // Children in the cache area exist but cannot be hit.
    assert!(layer.built.contains_key(&8) && layer.built.contains_key(&24));
    assert!(t.hit_test(v, Offset::new(3.0, 600.0)).is_empty());
    assert!(t.hit_test(v, Offset::new(3.0, -1.0)).is_empty());
}

// ---- incremental layout ----

#[test]
fn scrolling_does_not_relayout_box_children() {
    let mut t = RenderTree::new();
    let v = t.insert(RenderViewport::default());
    let counters: Vec<Counter> = (0..3).map(|_| counter()).collect();
    for c in &counters {
        let b = t.insert(Fixed::new(Size::new(1.0, 100.0), c.clone()));
        let s = t.insert(RenderSliverToBoxAdapter::new());
        t.append_child(s, b).unwrap();
        t.append_child(v, s).unwrap();
    }
    t.layout(v, tight(100.0, 200.0)).unwrap();
    assert!(
        t.is_relayout_boundary(v),
        "tight constraints make the viewport a boundary"
    );
    let first = t.first_child(v).unwrap();
    assert_eq!(
        t.relayout_boundary(first),
        Some(v),
        "a sliver is never a boundary"
    );
    assert_eq!(counters.iter().map(|c| c.get()).collect::<Vec<_>>(), [1, 1, 1]);
    for offset in [10.0, 55.0, 100.0, 0.0] {
        RenderViewport::set_offset(&mut t, v, offset);
        t.flush_layout().unwrap();
    }
    assert_eq!(counters.iter().map(|c| c.get()).collect::<Vec<_>>(), [1, 1, 1]);
    // Setting the same offset marks nothing.
    RenderViewport::set_offset(&mut t, v, 0.0);
    assert!(!t.needs_layout(v));

    // The lazy list keeps its children's layouts too.
    let (mut t, v, mut layer) = list_setup(1000, varying);
    layer.pump(&mut t);
    let before = layer.layouts.get();
    assert_eq!(before, layer.built_total);
    RenderViewport::set_offset(&mut t, v, 20.0);
    t.flush_layout().unwrap();
    layer.pump(&mut t);
    assert_eq!(
        layer.layouts.get(),
        layer.built_total,
        "only new children were laid out"
    );
    assert_consistent(&t);
}

#[test]
fn a_dirty_box_child_relays_out_through_its_sliver() {
    let mut t = RenderTree::new();
    let (v, s, b) = adapters(&mut t, AxisDirection::Down, &[80.0, 50.0]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    t.update::<Probe>(b[0], |p| p.preferred = Size::new(1.0, 120.0));
    assert!(t.needs_layout(s[0]) && t.needs_layout(v));
    t.flush_layout().unwrap();
    assert_eq!(t.offset(s[1]), Some(Offset::new(0.0, 120.0)));
    assert_eq!(viewport(&t, v).max_scroll_extent(), 0.0);
    assert_consistent(&t);
}

// ---- misc API ----

#[test]
fn update_with_marks_only_what_it_is_told() {
    let mut t = RenderTree::new();
    let (v, _, _) = adapters(&mut t, AxisDirection::Down, &[80.0]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    t.flush_paint(v).unwrap();
    assert!(t.update_with::<RenderViewport>(v, |_| Dirty::None));
    assert!(!t.needs_paint(v) && !t.needs_layout(v));
    assert!(t.update_with::<RenderViewport>(v, |vp| {
        vp.clip_behavior = molt_core::Clip::None;
        Dirty::Paint
    }));
    assert!(t.needs_paint(v) && !t.needs_layout(v));
    assert!(t.update_with::<RenderViewport>(v, |_| Dirty::Layout));
    assert!(t.needs_layout(v));
    assert!(
        !t.update_with::<RenderSliverList>(v, |_| Dirty::Layout),
        "wrong type"
    );
}

#[test]
fn debug_dump_shows_sliver_geometry() {
    let mut t = RenderTree::new();
    let (v, _, _) = adapters(&mut t, AxisDirection::Down, &[80.0, 150.0]);
    t.layout(v, tight(100.0, 200.0)).unwrap();
    let dump = t.debug_dump(v);
    let lines: Vec<&str> = dump.lines().collect();
    assert_eq!(
        lines[1],
        "  RenderSliverToBoxAdapter size=100x80 offset=(0, 0) constraints=(Down, scroll_offset=0, \
         remaining_paint=200, cross=100, remaining_cache=450, cache_origin=0) geometry=(scroll=80, \
         paint=80, layout=80, max_paint=80, cache=80, visible) [needs-paint]"
    );
    assert!(lines[3].contains(
        "geometry=(scroll=150, paint=120, layout=120, max_paint=150, cache=150, visible, overflow)"
    ));
    assert!(lines[2].starts_with("    Probe size=100x80"));
}
