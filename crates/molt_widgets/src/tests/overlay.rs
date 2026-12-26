//! Overlay, overlay portal and composited transform follower tests.

use molt_core::{Affine, Color, Offset, Rect, Size};
use molt_paint::{DisplayList, DrawOp};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, ColoredBox, CompositedTransformFollower, CompositedTransformTarget, GestureDetector,
    HitTestBehavior, IntoWidget, Key, LayerLink, Overlay, OverlayEntry, OverlayHandle, OverlayPortal,
    OverlayPortalController, Positioned, ScrollController, SingleChildScrollView, SizedBox, State,
    StatefulWidget, Transform, Widget,
};

/// Every rectangle color painted, in paint order, nested lists included.
pub(crate) fn rect_colors(list: &DisplayList) -> Vec<Color> {
    let mut out = Vec::new();
    for op in list.ops() {
        match op {
            DrawOp::DrawRect { paint, .. } => out.push(paint.color),
            DrawOp::DrawDisplayList(inner) => out.extend(rect_colors(inner)),
            _ => {}
        }
    }
    out
}

pub(crate) fn painted_colors(tester: &WidgetTester) -> Vec<Color> {
    tester.display_list().map(|d| rect_colors(&d)).unwrap_or_default()
}

pub(crate) fn color(n: u8) -> Color {
    Color::from_rgba8(n, 0, 0, 255)
}

/// A full-size layer of `color` that logs taps as `tag`.
fn layer(n: u8, log: &Log) -> Widget {
    let log = log.clone();
    GestureDetector::new()
        .behavior(HitTestBehavior::Opaque)
        .on_tap(move |_| push(&log, format!("tap {n}")))
        .child(ColoredBox::new(color(n)).child(SizedBox::expand()))
        .into_widget()
}

fn entry(n: u8, log: &Log) -> OverlayEntry {
    let log = log.clone();
    OverlayEntry::new(move |_| layer(n, &log))
}

fn overlay_handle(tester: &WidgetTester) -> OverlayHandle {
    let element = tester.find_by_type::<Overlay>()[0];
    Overlay::of_element(tester, element).expect("overlay")
}

#[test]
fn insert_remove_and_rearrange_order_paint_and_hit_testing() {
    let log = new_log();
    let mut tester = WidgetTester::new();
    let a = entry(1, &log);
    let a_id = a.id();
    tester.pump_widget(Overlay::new(vec![a])).unwrap();
    let overlay = overlay_handle(&tester);
    assert_eq!(painted_colors(&tester), vec![color(1)]);

    let b_id = overlay.insert(&mut tester, entry(2, &log));
    tester.pump().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(1), color(2)]);
    tester.tap_at(Offset::new(10.0, 10.0));
    assert_eq!(take(&log), vec!["tap 2"]);

    let c_id = overlay.insert_below(&mut tester, entry(3, &log), b_id);
    tester.pump().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(1), color(3), color(2)]);
    assert_eq!(overlay.entries(&tester), vec![a_id, c_id, b_id]);

    let d_id = overlay.insert_above(&mut tester, entry(4, &log), a_id);
    tester.pump().unwrap();
    assert_eq!(overlay.entries(&tester), vec![a_id, d_id, c_id, b_id]);

    // Listed entries go on top in the listed order; the others keep theirs.
    overlay.rearrange(&mut tester, &[b_id, a_id]);
    tester.pump().unwrap();
    assert_eq!(overlay.entries(&tester), vec![d_id, c_id, b_id, a_id]);
    assert_eq!(
        painted_colors(&tester),
        vec![color(4), color(3), color(2), color(1)]
    );
    tester.tap_at(Offset::new(10.0, 10.0));
    assert_eq!(take(&log), vec!["tap 1"]);

    assert!(overlay.remove(&mut tester, a_id));
    assert!(!overlay.remove(&mut tester, a_id));
    tester.pump().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(4), color(3), color(2)]);
    tester.tap_at(Offset::new(10.0, 10.0));
    assert_eq!(take(&log), vec!["tap 2"]);
}

#[test]
fn positioned_entries_are_placed_like_a_stack() {
    let mut tester = WidgetTester::new();
    let key = Key::value("box");
    let k = key.clone();
    let entry = OverlayEntry::new(move |_| {
        Positioned::new(SizedBox::new(30.0, 20.0).with_key(k.clone()))
            .right(10.0)
            .bottom(5.0)
            .into_widget()
    });
    tester.pump_widget(Overlay::new(vec![entry])).unwrap();
    let element = tester.find_by_key(&key)[0];
    assert_eq!(
        tester.global_rect(element),
        Some(Rect::from_origin_size(
            Offset::new(760.0, 575.0),
            Size::new(30.0, 20.0)
        ))
    );
}

/// A counter whose state logs its creation.
#[derive(Clone)]
struct Counter {
    name: &'static str,
    log: Log,
}

struct CounterState {
    count: u32,
}

impl StatefulWidget for Counter {
    type State = CounterState;

    fn create_state(&self) -> CounterState {
        CounterState { count: 0 }
    }
}

impl State<Counter> for CounterState {
    fn init_state(&mut self, widget: &Counter, _cx: &mut BuildCx<'_>) {
        push(&widget.log, format!("init {}", widget.name));
    }

    fn build(&mut self, _widget: &Counter, _cx: &mut BuildCx<'_>) -> Widget {
        ColoredBox::new(color(50)).child(SizedBox::expand()).into_widget()
    }
}

fn counter_state(tester: &WidgetTester) -> Option<u32> {
    let element = *tester.find_by_type::<Counter>().first()?;
    tester.state::<CounterState, _>(element, |s| s.count)
}

#[test]
fn opaque_entry_hides_lower_entries_and_maintain_state_keeps_them() {
    let log = new_log();
    let mut tester = WidgetTester::new();
    let counter = Counter {
        name: "kept",
        log: log.clone(),
    };
    let lower = OverlayEntry::new(move |_| counter.clone().into_widget()).maintain_state(true);
    tester.pump_widget(Overlay::new(vec![lower])).unwrap();
    assert_eq!(take(&log), vec!["init kept"]);
    let element = tester.find_by_type::<Counter>()[0];
    crate::StateHandle::<CounterState>::new(element).set_state(&mut tester, |s| s.count = 5);
    tester.pump().unwrap();

    let overlay = overlay_handle(&tester);
    let cover = overlay.insert(&mut tester, entry(9, &log).opaque(true));
    tester.pump().unwrap();
    // Built (offstage) but neither painted nor hit.
    assert_eq!(counter_state(&tester), Some(5));
    assert_eq!(painted_colors(&tester), vec![color(9)]);
    tester.tap_at(Offset::new(5.0, 5.0));
    assert_eq!(take(&log), vec!["tap 9"]);

    overlay.remove(&mut tester, cover);
    tester.pump().unwrap();
    assert_eq!(counter_state(&tester), Some(5));
    assert_eq!(painted_colors(&tester), vec![color(50)]);
    assert!(take(&log).is_empty(), "the state survived");
}

#[test]
fn opaque_entry_drops_lower_entries_without_maintain_state() {
    let log = new_log();
    let mut tester = WidgetTester::new();
    let counter = Counter {
        name: "dropped",
        log: log.clone(),
    };
    let lower = OverlayEntry::new(move |_| counter.clone().into_widget());
    tester.pump_widget(Overlay::new(vec![lower])).unwrap();
    let element = tester.find_by_type::<Counter>()[0];
    crate::StateHandle::<CounterState>::new(element).set_state(&mut tester, |s| s.count = 5);
    tester.pump().unwrap();
    let overlay = overlay_handle(&tester);
    let cover = overlay.insert(&mut tester, entry(9, &log).opaque(true));
    tester.pump().unwrap();
    assert_eq!(counter_state(&tester), None);
    overlay.set_opaque(&mut tester, cover, false);
    tester.pump().unwrap();
    assert_eq!(counter_state(&tester), Some(0), "rebuilt from scratch");
    assert_eq!(take(&log), vec!["init dropped", "init dropped"]);
    assert_eq!(painted_colors(&tester), vec![color(50), color(9)]);
}

#[test]
fn mark_needs_build_rebuilds_only_that_entry() {
    let log = new_log();
    let mut tester = WidgetTester::new();
    let logging = |name: &'static str| {
        let log = log.clone();
        OverlayEntry::new(move |_| {
            push(&log, format!("build {name}"));
            SizedBox::expand().into_widget()
        })
    };
    let a = logging("a");
    let a_id = a.id();
    tester.pump_widget(Overlay::new(vec![a, logging("b")])).unwrap();
    assert_eq!(take(&log), vec!["build a", "build b"]);
    let overlay = overlay_handle(&tester);
    assert!(overlay.mark_needs_build(&mut tester, a_id));
    tester.pump().unwrap();
    assert_eq!(take(&log), vec!["build a"]);
    // Inserting builds only the new entry.
    overlay.insert(&mut tester, logging("c"));
    tester.pump().unwrap();
    assert_eq!(take(&log), vec!["build c"]);
    // Rearranging moves elements without rebuilding them.
    overlay.rearrange(&mut tester, &[a_id]);
    tester.pump().unwrap();
    assert!(take(&log).is_empty());
}

#[test]
fn follower_tracks_a_translated_and_scrolled_target() {
    let mut tester = WidgetTester::new();
    let link = LayerLink::new();
    let controller = ScrollController::new();
    let follower_key = Key::value("follower");
    let fk = follower_key.clone();
    let content = SingleChildScrollView::new(crate::Column::new(vec![
        SizedBox::new(10.0, 300.0).into_widget(),
        crate::Padding::new(molt_core::EdgeInsets {
            left: 50.0,
            ..molt_core::EdgeInsets::ZERO
        })
        .child(
            crate::Align::new(molt_core::Alignment::TOP_LEFT)
                .child(CompositedTransformTarget::new(link).child(SizedBox::new(40.0, 20.0))),
        )
        .into_widget(),
        SizedBox::new(10.0, 2000.0).into_widget(),
    ]))
    .controller(controller);
    let page = Transform::new(Affine::translate(Offset::new(10.0, 20.0))).child(content);
    let base = OverlayEntry::new(move |_| page.clone().into_widget());
    let follower = OverlayEntry::new(move |_| {
        Positioned::new(
            CompositedTransformFollower::new(link)
                .offset(Offset::new(5.0, 6.0))
                .child(
                    ColoredBox::new(color(7))
                        .child(SizedBox::new(10.0, 10.0))
                        .with_key(fk.clone()),
                ),
        )
        .left(0.0)
        .top(0.0)
        .into_widget()
    });
    tester.pump_widget(Overlay::new(vec![base, follower])).unwrap();
    let element = tester.find_by_key(&follower_key)[0];
    let follower_box = tester.render_id(element).unwrap();
    // The render tree's own global rect knows follower transforms.
    let global = |t: &WidgetTester| t.owner().render_tree().global_rect(follower_box);
    assert_eq!(
        global(&tester),
        Some(Rect::from_origin_size(
            Offset::new(65.0, 326.0),
            Size::new(10.0, 10.0)
        ))
    );
    controller.jump_to(&mut tester, 100.0);
    tester.pump().unwrap();
    assert_eq!(
        global(&tester),
        Some(Rect::from_origin_size(
            Offset::new(65.0, 226.0),
            Size::new(10.0, 10.0)
        ))
    );
    // Hit testing follows the paint.
    let hit = tester.owner().hit_test(Offset::new(70.0, 230.0));
    assert!(hit.contains(follower_box));
}

#[test]
fn overlay_portal_shows_and_hides_its_overlay_child() {
    let mut tester = WidgetTester::new();
    let controller = OverlayPortalController::new();
    let key = Key::value("portal child");
    let k = key.clone();
    let portal = OverlayPortal::new(
        controller,
        move |_| {
            Positioned::new(SizedBox::new(20.0, 20.0).with_key(k.clone()))
                .left(1.0)
                .top(2.0)
                .into_widget()
        },
        SizedBox::new(5.0, 5.0),
    );
    let base = OverlayEntry::new(move |_| crate::Center::new().child(portal.clone()).into_widget());
    tester.pump_widget(Overlay::new(vec![base])).unwrap();
    assert!(tester.find_by_key(&key).is_empty());
    controller.show(&mut tester);
    assert!(controller.is_showing(&tester));
    tester.pump().unwrap();
    let child = tester.find_by_key(&key);
    assert_eq!(child.len(), 1);
    assert_eq!(
        tester.global_rect(child[0]).map(molt_core::Rect::top_left),
        Some(Offset::new(1.0, 2.0))
    );
    assert_eq!(overlay_handle(&tester).entries(&tester).len(), 2);
    controller.hide(&mut tester);
    tester.pump().unwrap();
    assert!(tester.find_by_key(&key).is_empty());
    assert_eq!(overlay_handle(&tester).entries(&tester).len(), 1);
}

#[test]
fn overlay_portal_entry_goes_when_the_portal_is_unmounted() {
    let mut tester = WidgetTester::new();
    let controller = OverlayPortalController::new();
    let portal = OverlayPortal::new(
        controller,
        |_| SizedBox::new(20.0, 20.0).into_widget(),
        SizedBox::new(5.0, 5.0),
    );
    let show = std::rc::Rc::new(std::cell::Cell::new(true));
    let s = show.clone();
    let base = OverlayEntry::new(move |_| {
        if s.get() {
            portal.clone().into_widget()
        } else {
            SizedBox::shrink().into_widget()
        }
    });
    let base_id = base.id();
    tester.pump_widget(Overlay::new(vec![base])).unwrap();
    controller.show(&mut tester);
    tester.pump().unwrap();
    let overlay = overlay_handle(&tester);
    assert_eq!(overlay.entries(&tester).len(), 2);
    show.set(false);
    overlay.mark_needs_build(&mut tester, base_id);
    tester.pump().unwrap();
    tester.pump().unwrap();
    assert_eq!(overlay.entries(&tester), vec![base_id]);
}
