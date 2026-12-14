//! Persistent headers, keep-alive, the primary scroll controller, the size
//! and switcher animations, safe areas, placeholders and the custom scroll
//! view's center key.

use std::time::Duration;

use molt_core::{EdgeInsets, Offset, Size};
use molt_paint::{DisplayList, DrawOp};

use super::scrolling::{pixels, scrollable};
use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    AnimatedCrossFade, AnimatedCrossFadeState, AnimatedSize, AnimatedSwitcher, AnimatedSwitcherState,
    BuildCx, Builder, Center, ColoredBox, Column, CrossFadeState, CustomScrollView, DefaultKeyboardActions,
    Expanded, FadeTransition, Focus, IntoWidget, Key, ListView, LogicalKey, MediaQuery, Placeholder,
    PrimaryScrollController, SafeArea, ScrollController, SizedBox, SliverChildBuilderDelegate,
    SliverFixedExtentList, SliverPersistentHeader, SliverPersistentHeaderDelegate,
    SliverPersistentHeaderState, SliverToBoxAdapter, State, StatefulWidget, UnconstrainedBox, Widget,
};

// ---------------------------------------------------------------------------
// SliverPersistentHeader.

struct Header {
    log: Log,
}

impl SliverPersistentHeaderDelegate for Header {
    fn min_extent(&self) -> f64 {
        50.0
    }

    fn max_extent(&self) -> f64 {
        150.0
    }

    fn build(&self, _cx: &mut BuildCx<'_>, shrink_offset: f64, overlaps_content: bool) -> Widget {
        push(&self.log, format!("{shrink_offset} {overlaps_content}"));
        ColoredBox::new(super::overlay::color(1))
            .child(SizedBox::expand().with_key(Key::value("header")))
            .into_widget()
    }
}

fn header_view(log: &Log, pinned: bool, floating: bool) -> CustomScrollView {
    CustomScrollView::new(vec![
        SliverPersistentHeader::new(Header { log: log.clone() })
            .pinned(pinned)
            .floating(floating)
            .into_widget(),
        SliverFixedExtentList::new(
            100.0,
            SliverChildBuilderDelegate::new(Some(100), |_, _| Some(SizedBox::expand().into_widget())),
        )
        .into_widget(),
    ])
}

fn header_rect(t: &WidgetTester) -> molt_core::Rect {
    let found = t.find_by_key(&Key::value("header"));
    t.global_rect(found[0]).unwrap()
}

fn header_state(t: &WidgetTester) -> (f64, bool) {
    let element = t.find_by_type::<SliverPersistentHeader>()[0];
    t.state::<SliverPersistentHeaderState, _>(element, |s| (s.shrink_offset, s.overlaps_content))
        .unwrap()
}

#[test]
fn pinned_header_shrinks_and_rebuilds_with_its_shrink_offset() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(header_view(&log, true, false)).unwrap();
    assert_eq!(take(&log), vec!["0 false"]);
    assert_eq!(
        header_rect(&t),
        molt_core::Rect::from_ltwh(0.0, 0.0, 800.0, 150.0)
    );

    scrollable(&t).jump_to(&mut t, 60.0);
    t.pump().unwrap();
    assert_eq!(take(&log), vec!["60 false"]);
    assert_eq!(header_state(&t), (60.0, false));
    assert_eq!(header_rect(&t), molt_core::Rect::from_ltwh(0.0, 0.0, 800.0, 90.0));

    // Past the shrink range the header stays at its minimum. As in
    // Flutter, a pinned header's overlap flag is the overlap of the slivers
    // before it (none here), not whether it covers the list.
    scrollable(&t).jump_to(&mut t, 400.0);
    t.pump().unwrap();
    assert_eq!(take(&log), vec!["150 false"]);
    assert_eq!(header_rect(&t), molt_core::Rect::from_ltwh(0.0, 0.0, 800.0, 50.0));

    // A frame with nothing changed does not rebuild the header again.
    t.pump().unwrap();
    assert!(take(&log).is_empty());
}

#[test]
fn scrolling_header_scrolls_away_once_shrunk() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(header_view(&log, false, false)).unwrap();
    scrollable(&t).jump_to(&mut t, 120.0);
    t.pump().unwrap();
    // Paint extent 30, child at its 50 px minimum: 20 px above the top.
    assert_eq!(
        header_rect(&t),
        molt_core::Rect::from_ltwh(0.0, -20.0, 800.0, 50.0)
    );
    assert_eq!(header_state(&t).0, 120.0);
}

#[test]
fn floating_header_comes_back_when_scrolling_toward_the_start() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(header_view(&log, false, true)).unwrap();
    scrollable(&t).jump_to(&mut t, 1000.0);
    t.pump().unwrap();
    assert!(header_rect(&t).bottom <= 0.0);
    // Dragging down scrolls toward the start: while the finger is down the
    // header floats in by the distance dragged, far from the list's start.
    let mut gesture = t.start_gesture(Offset::new(400.0, 300.0));
    gesture.move_by(&mut t, Offset::new(0.0, 30.0));
    gesture.move_by(&mut t, Offset::new(0.0, 30.0));
    t.pump().unwrap();
    let dragged = 1000.0 - pixels(&t);
    assert_eq!(dragged, 60.0);
    assert_eq!(header_rect(&t).bottom, dragged);
    gesture.move_by(&mut t, Offset::new(0.0, 40.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 1000.0 - dragged - 40.0);
    assert_eq!(header_rect(&t).bottom, dragged + 40.0);
    // Dragging back up shrinks it again.
    gesture.move_by(&mut t, Offset::new(0.0, -50.0));
    t.pump().unwrap();
    assert_eq!(header_rect(&t).bottom, dragged - 10.0);
    gesture.up(&mut t);
    t.pump_and_settle().unwrap();
}

// ---------------------------------------------------------------------------
// Keep-alive.

struct Item {
    index: usize,
    log: Log,
}

struct ItemState;

impl StatefulWidget for Item {
    type State = ItemState;
    fn create_state(&self) -> ItemState {
        push(&self.log, format!("init {}", self.index));
        ItemState
    }
}

impl State<Item> for ItemState {
    fn build(&mut self, _widget: &Item, _cx: &mut BuildCx<'_>) -> Widget {
        SizedBox::from_options(None, Some(100.0)).into_widget()
    }

    fn wants_keep_alive(&self) -> bool {
        // Only item 3 is an `Item`; the others are `PlainItem`s.
        true
    }
}

struct PlainItem {
    index: usize,
    log: Log,
}

struct PlainItemState;

impl StatefulWidget for PlainItem {
    type State = PlainItemState;
    fn create_state(&self) -> PlainItemState {
        push(&self.log, format!("init {}", self.index));
        PlainItemState
    }
}

impl State<PlainItem> for PlainItemState {
    fn build(&mut self, _widget: &PlainItem, _cx: &mut BuildCx<'_>) -> Widget {
        SizedBox::from_options(None, Some(100.0)).into_widget()
    }
}

fn inits(log: &Log, index: usize) -> usize {
    let wanted = format!("init {index}");
    log.borrow().iter().filter(|e| **e == wanted).count()
}

fn keep_alive_list(log: &Log, automatic: bool) -> ListView {
    let log = log.clone();
    ListView::builder(Some(1000), move |_, index| {
        let log = log.clone();
        Some(if index == 3 {
            Item { index, log }.into_widget()
        } else {
            PlainItem { index, log }.into_widget()
        })
    })
    .item_extent(100.0)
    .add_automatic_keep_alives(automatic)
}

#[test]
fn wants_keep_alive_keeps_a_scrolled_out_item_alive() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(keep_alive_list(&log, true)).unwrap();
    scrollable(&t).jump_to(&mut t, 30_000.0);
    t.pump().unwrap();
    scrollable(&t).jump_to(&mut t, 0.0);
    t.pump().unwrap();
    assert_eq!(inits(&log, 3), 1);
    assert_eq!(inits(&log, 4), 2);
    // The kept-alive item is laid out in place again.
    let item = t.find_by_type::<Item>()[0];
    assert_eq!(t.global_rect(item).unwrap().top, 300.0);
}

#[test]
fn without_automatic_keep_alives_every_item_is_recreated() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(keep_alive_list(&log, false)).unwrap();
    scrollable(&t).jump_to(&mut t, 30_000.0);
    t.pump().unwrap();
    scrollable(&t).jump_to(&mut t, 0.0);
    t.pump().unwrap();
    assert_eq!(inits(&log, 3), 2);
    assert_eq!(inits(&log, 4), 2);
}

// ---------------------------------------------------------------------------
// PrimaryScrollController.

#[test]
fn page_down_scrolls_the_primary_controller_when_focus_is_outside_the_list() {
    let mut t = WidgetTester::new();
    let controller = ScrollController::new();
    let list = ListView::builder(Some(100), |_, _| {
        Some(SizedBox::from_options(None, Some(50.0)).into_widget())
    })
    .controller(controller);
    t.pump_widget(DefaultKeyboardActions::new(PrimaryScrollController::new(
        controller,
        Column::new([
            Focus::new(SizedBox::from_options(None, Some(100.0)))
                .autofocus(true)
                .into_widget(),
            Expanded::new(list).into_widget(),
        ]),
    )))
    .unwrap();
    t.pump().unwrap();
    assert!(t.send_key_down_up(LogicalKey::PageDown));
    t.pump_and_settle().unwrap();
    // A page is 80% of the 500 px viewport.
    assert_eq!(pixels(&t), crate::SCROLL_PAGE_FACTOR * 500.0);
}

// ---------------------------------------------------------------------------
// AnimatedSize, AnimatedSwitcher, AnimatedCrossFade.

fn sized(width: f64, height: f64) -> Center {
    Center::new().child(
        AnimatedSize::new(Duration::from_millis(200))
            .child(SizedBox::from_options(Some(width), Some(height))),
    )
}

#[test]
fn animated_size_interpolates_to_the_new_child_size() {
    let mut t = WidgetTester::new();
    t.pump_widget(sized(100.0, 100.0)).unwrap();
    let element = t.find_by_type::<AnimatedSize>()[0];
    assert_eq!(t.size(element), Some(Size::new(100.0, 100.0)));

    t.pump_widget(sized(200.0, 50.0)).unwrap();
    assert_eq!(t.size(element), Some(Size::new(100.0, 100.0)));
    // As in Flutter, the ticker's first frame is time zero.
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert_eq!(t.size(element), Some(Size::new(150.0, 75.0)));
    // Centered in the 800 x 600 surface.
    assert_eq!(t.global_rect(element).unwrap().left, 325.0);
    t.pump_duration(Duration::from_millis(101)).unwrap();
    assert_eq!(t.size(element), Some(Size::new(200.0, 50.0)));
    t.pump_and_settle().unwrap();
    assert_eq!(t.size(element), Some(Size::new(200.0, 50.0)));
}

fn switcher(key: &'static str) -> AnimatedSwitcher {
    AnimatedSwitcher::new(Duration::from_millis(300))
        .child(SizedBox::from_options(Some(10.0), Some(10.0)).with_key(Key::value(key)))
}

fn fade_values(t: &WidgetTester) -> Vec<f64> {
    t.find_by_type::<FadeTransition>()
        .into_iter()
        .filter_map(|e| {
            t.owner()
                .widget(e)?
                .downcast_ref::<FadeTransition>()
                .map(|f| f.opacity)
        })
        .collect()
}

#[test]
fn animated_switcher_cross_fades_and_drops_the_old_child() {
    let mut t = WidgetTester::new();
    t.pump_widget(switcher("a")).unwrap();
    assert_eq!(fade_values(&t), vec![1.0]);
    t.pump_widget(switcher("b")).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(150)).unwrap();
    assert_eq!(fade_values(&t), vec![0.5, 0.5]);
    let element = t.find_by_type::<AnimatedSwitcher>()[0];
    assert_eq!(
        t.state::<AnimatedSwitcherState, _>(element, AnimatedSwitcherState::child_count),
        Some(2)
    );
    t.pump_duration(Duration::from_millis(151)).unwrap();
    assert_eq!(
        t.state::<AnimatedSwitcherState, _>(element, AnimatedSwitcherState::child_count),
        Some(1)
    );
    assert_eq!(fade_values(&t), vec![1.0]);
    assert!(t.find_by_key(&Key::value("a")).is_empty());
    assert_eq!(t.find_by_key(&Key::value("b")).len(), 1);
    // The same child type and key updates in place.
    t.pump_widget(switcher("b")).unwrap();
    assert_eq!(
        t.state::<AnimatedSwitcherState, _>(element, AnimatedSwitcherState::child_count),
        Some(1)
    );
}

fn cross_fade(state: CrossFadeState) -> Center {
    Center::new().child(AnimatedCrossFade::new(
        SizedBox::from_options(Some(100.0), Some(100.0)),
        SizedBox::from_options(Some(200.0), Some(50.0)),
        state,
        Duration::from_millis(200),
    ))
}

#[test]
fn animated_cross_fade_fades_and_resizes() {
    let mut t = WidgetTester::new();
    t.pump_widget(cross_fade(CrossFadeState::ShowFirst)).unwrap();
    let element = t.find_by_type::<AnimatedCrossFade>()[0];
    assert_eq!(t.size(element), Some(Size::new(100.0, 100.0)));
    t.pump_widget(cross_fade(CrossFadeState::ShowSecond)).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert_eq!(
        t.state::<AnimatedCrossFadeState, _>(element, AnimatedCrossFadeState::value),
        Some(0.5)
    );
    assert_eq!(t.size(element), Some(Size::new(150.0, 75.0)));
    let mut fades = fade_values(&t);
    fades.sort_by(f64::total_cmp);
    assert_eq!(fades, vec![0.5, 0.5]);
    t.pump_and_settle().unwrap();
    assert_eq!(t.size(element), Some(Size::new(200.0, 50.0)));
    assert_eq!(
        t.state::<AnimatedCrossFadeState, _>(element, AnimatedCrossFadeState::value),
        Some(1.0)
    );
}

// ---------------------------------------------------------------------------
// SafeArea and Placeholder.

#[test]
fn safe_area_pads_by_the_media_padding_and_minimum() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let data = t
        .media_query_data()
        .with_padding(EdgeInsets::ltrb(10.0, 20.0, 30.0, 40.0));
    let inner = log.clone();
    t.pump_widget_with_media(
        data,
        SafeArea::new(Builder::new(move |cx| {
            let p = MediaQuery::of(cx).padding;
            push(&inner, format!("{} {} {} {}", p.left, p.top, p.right, p.bottom));
            SizedBox::expand().with_key(Key::value("inside"))
        }))
        .sides(true, true, false, true)
        .minimum(EdgeInsets::all(15.0)),
    )
    .unwrap();
    let inside = t.find_by_key(&Key::value("inside"))[0];
    assert_eq!(
        t.global_rect(inside).unwrap(),
        molt_core::Rect::from_ltwh(15.0, 20.0, 770.0, 540.0)
    );
    // The right side was not applied, so it stays in the inner padding.
    assert_eq!(take(&log), vec!["0 0 30 0"]);
    assert_eq!(
        crate::safe_insets(
            EdgeInsets::ltrb(10.0, 20.0, 30.0, 40.0),
            EdgeInsets::all(15.0),
            [true, true, false, true]
        ),
        EdgeInsets::ltrb(15.0, 20.0, 15.0, 40.0)
    );
}

fn op_names(list: &DisplayList, out: &mut Vec<&'static str>) {
    for op in list.ops() {
        match op {
            DrawOp::DrawRect { .. } => out.push("rect"),
            DrawOp::DrawLine { .. } => out.push("line"),
            DrawOp::DrawDisplayList(inner) => op_names(inner, out),
            _ => {}
        }
    }
}

#[test]
fn placeholder_is_400_square_when_unconstrained_and_draws_a_crossed_box() {
    let mut t = WidgetTester::new();
    t.pump_widget(UnconstrainedBox::new().child(Placeholder::new()))
        .unwrap();
    let element = t.find_by_type::<Placeholder>()[0];
    assert_eq!(t.size(element), Some(Size::new(400.0, 400.0)));
    let mut ops = Vec::new();
    op_names(&t.display_list().unwrap(), &mut ops);
    assert_eq!(ops, vec!["rect", "line", "line"]);

    // Under tight constraints it fills them.
    t.pump_widget(Placeholder::new()).unwrap();
    let element = t.find_by_type::<Placeholder>()[0];
    assert_eq!(t.size(element), Some(Size::new(800.0, 600.0)));
}

// ---------------------------------------------------------------------------
// CustomScrollView center key.

#[test]
fn center_key_places_that_sliver_at_the_scroll_origin() {
    let mut t = WidgetTester::new();
    let box_sliver = |name: &'static str| {
        SliverToBoxAdapter::new(SizedBox::from_options(None, Some(100.0)).with_key(Key::value(name)))
    };
    t.pump_widget(
        CustomScrollView::new(vec![
            box_sliver("a").into_widget(),
            box_sliver("b").into_widget().with_key(Key::value("center")),
            box_sliver("c").into_widget(),
        ])
        .center(Key::value("center")),
    )
    .unwrap();
    t.pump().unwrap();
    let top = |t: &WidgetTester, name: &'static str| {
        let found = t.find_by_key(&Key::value(name));
        t.global_rect(found[0]).unwrap().top
    };
    assert_eq!(top(&t, "b"), 0.0);
    assert_eq!(top(&t, "c"), 100.0);
    // The sliver before the center grows upward, out of view at offset 0;
    // scrolling back 100 px reveals it.
    scrollable(&t).jump_to(&mut t, -100.0);
    t.pump().unwrap();
    assert_eq!(top(&t, "a"), 0.0);
    assert_eq!(top(&t, "b"), 100.0);
}
