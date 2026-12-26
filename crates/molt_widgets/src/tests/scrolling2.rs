//! More scrolling tests: rebuilds, keys, axes, grids, pages, nesting,
//! scrollbars, ensure-visible, keyboard, layout builders, media queries
//! and semantics.

use std::time::Duration;

use molt_core::{Axis, BoxConstraints, Offset, Size};
use molt_scroll::BouncingScrollPhysics;
use molt_semantics::{SemanticsAction, SemanticsFlag};

use super::scrolling::{Cell, CellState, cell, cell_ids, pixels, scrollable};
use super::{new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    Builder, DefaultKeyboardActions, Focus, GestureDetector, GridView, IntoWidget, LayoutBuilder,
    LayoutBuilderState, ListView, LogicalKey, MediaQuery, MediaQueryData, PageController, PageView,
    ScrollBehavior, ScrollConfiguration, ScrollIncrementType, ScrollIntent, Scrollable, ScrollableHandle,
    Scrollbar, ScrollbarState, SingleChildScrollView, SizedBox, SliverGridDelegate, StateHandle, Text,
    TraversalDirection, ValueKey,
};

fn fixed_list(n: usize, extent: f64) -> ListView {
    ListView::builder(Some(n), move |_, i| Some(Cell::new(i, extent).into_widget())).item_extent(extent)
}

// ---------------------------------------------------------------------------
// Rebuilds and keys.

#[test]
fn changing_item_count_and_builder_on_rebuild() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(100, 50.0)).unwrap();
    assert_eq!(cell_ids(&t).len(), 17);
    // Fewer items than fit.
    t.pump_widget(fixed_list(5, 50.0)).unwrap();
    assert_eq!(cell_ids(&t), vec![0, 1, 2, 3, 4]);
    assert_eq!(scrollable(&t).metrics(&t).unwrap().max_scroll_extent, 0.0);
    // A new builder: ids offset by 1000, live children rebuilt in place.
    let first = cell(&t, 0).unwrap();
    StateHandle::<CellState>::new(first).set_state(&mut t, |s| s.counter = 3);
    t.pump_widget(
        ListView::builder(Some(5), |_, i| Some(Cell::new(1000 + i, 50.0).into_widget())).item_extent(50.0),
    )
    .unwrap();
    assert_eq!(cell_ids(&t), vec![1000, 1001, 1002, 1003, 1004]);
    // Same index, no key: the element and its state are kept.
    let same = cell(&t, 1000).unwrap();
    assert_eq!(same, first);
    assert_eq!(t.state::<CellState, _>(same, |s| s.counter), Some(3));
    // More items again.
    t.pump_widget(fixed_list(1000, 50.0)).unwrap();
    assert_eq!(cell_ids(&t), (0..17).collect::<Vec<_>>());
    assert_eq!(
        scrollable(&t).metrics(&t).unwrap().max_scroll_extent,
        50_000.0 - 600.0
    );
}

fn keyed_cells(order: &[usize]) -> ListView {
    ListView::new(
        order
            .iter()
            .map(|&id| Cell::new(id, 50.0).with_key(ValueKey(id)))
            .collect(),
    )
}

#[test]
fn keyed_reorder_keeps_state() {
    let mut t = WidgetTester::new();
    t.pump_widget(keyed_cells(&[0, 1, 2, 3, 4, 5])).unwrap();
    let e2 = cell(&t, 2).unwrap();
    StateHandle::<CellState>::new(e2).set_state(&mut t, |s| s.counter = 42);
    t.pump().unwrap();
    t.pump_widget(keyed_cells(&[5, 4, 3, 2, 1, 0])).unwrap();
    assert_eq!(cell_ids(&t), vec![5, 4, 3, 2, 1, 0]);
    let moved = cell(&t, 2).unwrap();
    assert_eq!(moved, e2);
    assert_eq!(t.state::<CellState, _>(moved, |s| s.counter), Some(42));
    // Index 3 now, at 150..200.
    assert_eq!(t.global_rect(moved).unwrap().top, 150.0);
}

// ---------------------------------------------------------------------------
// Axes.

#[test]
fn horizontal_list() {
    let mut t = WidgetTester::new();
    t.pump_widget(
        ListView::builder(Some(1000), |_, i| {
            let mut c = Cell::new(i, 50.0);
            c.axis = Axis::Horizontal;
            Some(c.into_widget())
        })
        .item_extent(50.0)
        .scroll_direction(Axis::Horizontal),
    )
    .unwrap();
    // 800 + 250 = 1050 px: 21 cells.
    assert_eq!(cell_ids(&t), (0..21).collect::<Vec<_>>());
    t.drag_from(Offset::new(600.0, 300.0), Offset::new(-300.0, 0.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 300.0);
    // A vertical drag does nothing.
    t.drag_from(Offset::new(400.0, 500.0), Offset::new(0.0, -300.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 300.0);
    let c6 = cell(&t, 6).unwrap();
    assert_eq!(t.global_rect(c6).unwrap().left, 0.0);
}

#[test]
fn reversed_list() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(1000, 50.0).reverse(true)).unwrap();
    let c0 = cell(&t, 0).unwrap();
    assert_eq!(t.global_rect(c0).unwrap().bottom, 600.0);
    // Dragging down moves toward later items.
    t.drag_from(Offset::new(400.0, 100.0), Offset::new(0.0, 300.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 300.0);
    let c6 = cell(&t, 6).unwrap();
    assert_eq!(t.global_rect(c6).unwrap().bottom, 600.0);
    // Wheel down scrolls back toward the start, as in Flutter.
    t.scroll_wheel_at(Offset::new(400.0, 300.0), Offset::new(0.0, 100.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 200.0);
}

// ---------------------------------------------------------------------------
// Grids.

#[test]
fn grid_index_math() {
    let mut t = WidgetTester::new();
    t.pump_widget(GridView::builder(
        SliverGridDelegate::fixed_cross_axis_count(4),
        Some(1000),
        |_, i| Some(Cell::new(i, 10.0).into_widget()),
    ))
    .unwrap();
    // Tiles are 200 x 200. Rows 0..=4 start before 850.
    assert_eq!(cell_ids(&t), (0..20).collect::<Vec<_>>());
    let r = t.global_rect(cell(&t, 5).unwrap()).unwrap();
    assert_eq!(
        (r.left, r.top, r.width(), r.height()),
        (200.0, 200.0, 200.0, 200.0)
    );
    scrollable(&t).jump_to(&mut t, 1000.0);
    t.pump().unwrap();
    // Cache window 750..1850: rows 3..=9.
    assert_eq!(cell_ids(&t), (12..40).collect::<Vec<_>>());
    // Item 27 is in row 6, column 3.
    let r = t.global_rect(cell(&t, 27).unwrap()).unwrap();
    assert_eq!((r.left, r.top), (600.0, 200.0));
    assert_eq!(
        scrollable(&t).metrics(&t).unwrap().max_scroll_extent,
        250.0 * 200.0 - 600.0
    );
}

#[test]
fn grid_extent_and_spacing() {
    let mut t = WidgetTester::new();
    let children = (0..30).map(|i| Cell::new(i, 1.0).into_widget()).collect();
    // At most 300 across in 800: 3 columns of (800 - 2 * 10) / 3 = 260.
    t.pump_widget(GridView::extent(300.0, children).spacing(20.0, 10.0))
        .unwrap();
    let r = t.global_rect(cell(&t, 4).unwrap()).unwrap();
    assert_eq!((r.left, r.top, r.width()), (270.0, 280.0, 260.0));
}

// ---------------------------------------------------------------------------
// Pages.

#[test]
fn page_view_snaps_and_reports_pages() {
    let log = new_log();
    let l = log.clone();
    let controller = PageController::new();
    let mut t = WidgetTester::new();
    t.pump_widget(
        PageView::builder(Some(5), |_, i| Some(Cell::new(i, 0.0).into_widget()))
            .controller(controller)
            .on_page_changed(move |_, page| push(&l, format!("page {page}"))),
    )
    .unwrap();
    assert_eq!(controller.page(&t), Some(0.0));
    // A slow 300 px drag (less than half a page) springs back.
    let mut g = t.start_gesture(Offset::new(600.0, 300.0));
    for _ in 0..30 {
        t.pump_duration(Duration::from_millis(16)).unwrap();
        g.move_by(&mut t, Offset::new(-10.0, 0.0));
    }
    t.pump_duration(Duration::from_millis(200)).unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 0.0);
    assert!(take(&log).is_empty());
    // A slow 500 px drag goes to the next page.
    let mut g = t.start_gesture(Offset::new(700.0, 300.0));
    for _ in 0..50 {
        t.pump_duration(Duration::from_millis(16)).unwrap();
        g.move_by(&mut t, Offset::new(-10.0, 0.0));
    }
    t.pump_duration(Duration::from_millis(200)).unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 800.0);
    assert_eq!(controller.page(&t), Some(1.0));
    assert_eq!(take(&log), vec!["page 1"]);
    // A quick fling also moves one page.
    t.fling_from(Offset::new(700.0, 300.0), Offset::new(-100.0, 0.0), 1000.0);
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 1600.0);
    assert_eq!(take(&log), vec!["page 2"]);
    // The controller animates to a page.
    controller.animate_to_page(
        &mut t,
        4,
        Duration::from_millis(300),
        molt_animation::curves::EASE,
    );
    t.pump_and_settle().unwrap();
    assert_eq!(controller.page(&t), Some(4.0));
    assert_eq!(take(&log), vec!["page 3", "page 4"]);
    assert_eq!(cell_ids(&t), vec![4]);
}

#[test]
fn page_view_fraction_and_initial_page() {
    let controller = PageController::with_initial_page(2).viewport_fraction(0.5);
    let mut t = WidgetTester::new();
    t.pump_widget(
        PageView::builder(Some(10), |_, i| Some(Cell::new(i, 0.0).into_widget())).controller(controller),
    )
    .unwrap();
    // Pages are 400 wide; page 2 starts at 800.
    assert_eq!(pixels(&t), 800.0);
    assert_eq!(controller.page(&t), Some(2.0));
    let r = t.global_rect(cell(&t, 2).unwrap()).unwrap();
    assert_eq!((r.left, r.width()), (0.0, 400.0));
    // Resizing keeps the page.
    t.set_view_size(Size::new(400.0, 600.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 400.0);
    assert_eq!(controller.page(&t), Some(2.0));
}

// ---------------------------------------------------------------------------
// Controllers and nesting.

#[test]
fn nested_scrollables_take_their_own_axis() {
    let mut t = WidgetTester::new();
    let inner = ListView::builder(Some(50), |_, i| {
        let mut c = Cell::new(10_000 + i, 100.0);
        c.axis = Axis::Horizontal;
        Some(c.into_widget())
    })
    .item_extent(100.0)
    .scroll_direction(Axis::Horizontal);
    let inner = SizedBox::from_options(None, Some(200.0))
        .child(inner)
        .into_widget();
    t.pump_widget(ListView::builder(Some(50), move |_, i| {
        Some(if i == 0 {
            inner.clone()
        } else {
            Cell::new(i, 100.0).into_widget()
        })
    }))
    .unwrap();
    let all = t.find_by_type::<Scrollable>();
    assert_eq!(all.len(), 2);
    let (outer, inner) = (ScrollableHandle::new(all[0]), ScrollableHandle::new(all[1]));
    // Horizontal drag on the inner list. Two drag recognizers compete, so
    // the winner only gets the movement past the 20 px slop.
    t.drag_from(Offset::new(600.0, 100.0), Offset::new(-250.0, 0.0));
    t.pump().unwrap();
    assert_eq!(inner.pixels(&t), Some(230.0));
    assert_eq!(outer.pixels(&t), Some(0.0));
    // Vertical drag starting on the inner list scrolls the outer one.
    t.drag_from(Offset::new(600.0, 100.0), Offset::new(0.0, -150.0));
    t.pump().unwrap();
    assert_eq!(inner.pixels(&t), Some(230.0));
    assert_eq!(outer.pixels(&t), Some(130.0));
    assert_eq!(Scrollable::of_element(&t, all[1]), Some(outer));
}

#[test]
fn ensure_visible_scrolls_a_built_item_into_view() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(1000, 50.0)).unwrap();
    // Item 15 is built in the cache area, at 750..800.
    let item = cell(&t, 15).unwrap();
    assert!(Scrollable::ensure_visible(&mut t, item, 0.0, Duration::ZERO));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 750.0);
    assert_eq!(t.global_rect(item).unwrap().top, 0.0);
    // Centered, animated.
    let item = cell(&t, 20).unwrap();
    Scrollable::ensure_visible(&mut t, item, 0.5, Duration::from_millis(200));
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 1000.0 - 275.0);
    assert_eq!(t.global_rect(item).unwrap().top, 275.0);
}

#[test]
fn scroll_until_visible_finds_far_items() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(1000, 50.0)).unwrap();
    let s = t.find_by_type::<Scrollable>()[0];
    let found = t
        .scroll_until_visible(|t| cell(t, 300).into_iter().collect(), 400.0, s, 100)
        .unwrap()
        .unwrap();
    assert_eq!(t.global_rect(found).unwrap().top, 0.0);
    assert_eq!(pixels(&t), 15_000.0);
}

#[test]
fn keyboard_page_down_scrolls_the_focused_scrollable() {
    let mut t = WidgetTester::new();
    t.pump_widget(DefaultKeyboardActions::new(ListView::builder(
        Some(100),
        |_, i| {
            Some(if i == 0 {
                Focus::new(Cell::new(0, 50.0)).autofocus(true).into_widget()
            } else {
                Cell::new(i, 50.0).into_widget()
            })
        },
    )))
    .unwrap();
    t.pump().unwrap();
    assert!(t.send_key_down_up(LogicalKey::PageDown));
    t.pump_and_settle().unwrap();
    // Page: 80% of 600.
    assert_eq!(pixels(&t), 480.0);
    // A line intent through Actions directly.
    let inside = cell(&t, 12).unwrap();
    let intent = ScrollIntent {
        direction: TraversalDirection::Down,
        kind: ScrollIncrementType::Line,
    };
    assert!(crate::Actions::invoke(
        &mut crate::EventCx::new(t.owner_mut()),
        inside,
        &intent
    ));
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 530.0);
    // The focused first row was dropped when it left the cache area, so
    // keys no longer reach this list. Invoke the intent on a live row.
    let inside = cell(&t, 12).unwrap();
    let intent = ScrollIntent {
        direction: TraversalDirection::Up,
        kind: ScrollIncrementType::Page,
    };
    assert!(crate::Actions::invoke(
        &mut crate::EventCx::new(t.owner_mut()),
        inside,
        &intent
    ));
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 50.0);
}

#[test]
fn bouncing_configuration_overscrolls_and_springs_back() {
    let mut t = WidgetTester::new();
    t.pump_widget(ScrollConfiguration::new(
        ScrollBehavior::bouncing(),
        SingleChildScrollView::new(SizedBox::new(800.0, 1000.0)),
    ))
    .unwrap();
    let mut g = t.start_gesture(Offset::new(400.0, 100.0));
    g.move_by(&mut t, Offset::new(0.0, 100.0));
    g.move_by(&mut t, Offset::new(0.0, 100.0));
    t.pump().unwrap();
    let over = pixels(&t);
    assert!(over < 0.0, "{over}");
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 0.0);
    // Per-widget physics apply on top.
    t.pump_widget(
        SingleChildScrollView::new(SizedBox::new(800.0, 1000.0)).physics(BouncingScrollPhysics::new()),
    )
    .unwrap();
    assert_eq!(pixels(&t), 0.0);
}

// ---------------------------------------------------------------------------
// Scrollbar.

#[test]
fn scrollbar_thumb_geometry() {
    let mut t = WidgetTester::new();
    t.pump_widget(
        Scrollbar::new(SingleChildScrollView::new(SizedBox::new(800.0, 2400.0))).thumb_visibility(true),
    )
    .unwrap();
    let bar = t.find_by_type::<Scrollbar>()[0];
    t.pump().unwrap();
    let widget = t
        .owner()
        .widget(bar)
        .and_then(|w| w.downcast_ref::<Scrollbar>())
        .cloned()
        .unwrap();
    let size = t.size(bar).unwrap();
    let rect = |t: &WidgetTester| {
        t.state::<ScrollbarState, _>(bar, |s| s.thumb_rect(&widget, size))
            .flatten()
    };
    // Thumb 600 * 600 / 2400 = 150 long, 6 wide at the right edge.
    let r = rect(&t).unwrap();
    assert_eq!((r.left, r.top, r.width(), r.height()), (794.0, 0.0, 6.0, 150.0));
    let thumb = t.find_by_type::<crate::ColoredBox>()[0];
    assert_eq!(t.global_rect(thumb), Some(r));
    scrollable(&t).jump_to(&mut t, 900.0);
    t.pump().unwrap();
    t.pump().unwrap();
    assert_eq!(rect(&t).unwrap().top, 225.0);
    scrollable(&t).jump_to(&mut t, 1800.0);
    t.pump().unwrap();
    t.pump().unwrap();
    assert_eq!(rect(&t).unwrap().top, 450.0);
    assert_eq!(
        t.global_rect(t.find_by_type::<crate::ColoredBox>()[0])
            .unwrap()
            .top,
        450.0
    );

    // Dragging the thumb up by 90 px. The thumb's drag recognizer competes
    // with the scrollable's, so the first 20 px (the slop) are spent
    // winning the arena. The other 70 px scroll 70 * 1800 / 450 = 280.
    t.drag_from(Offset::new(797.0, 500.0), Offset::new(0.0, -90.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 1800.0 - 280.0);
    // Tapping the track above the thumb pages up by 480.
    t.tap_at(Offset::new(797.0, 50.0));
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 1800.0 - 280.0 - 480.0);
}

#[test]
fn scrollbar_fades_after_scrolling() {
    let mut t = WidgetTester::new();
    t.pump_widget(Scrollbar::new(SingleChildScrollView::new(SizedBox::new(
        800.0, 2400.0,
    ))))
    .unwrap();
    let bar = t.find_by_type::<Scrollbar>()[0];
    let opacity = |t: &WidgetTester| {
        t.state::<ScrollbarState, _>(bar, ScrollbarState::opacity)
            .unwrap()
    };
    assert_eq!(opacity(&t), 0.0);
    t.scroll_wheel_at(Offset::new(400.0, 300.0), Offset::new(0.0, 100.0));
    t.pump().unwrap();
    assert_eq!(opacity(&t), 1.0);
    t.pump_duration(Duration::from_millis(500)).unwrap();
    assert_eq!(opacity(&t), 1.0);
    t.pump_duration(Duration::from_millis(250)).unwrap();
    let mid = opacity(&t);
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    t.pump_and_settle().unwrap();
    assert_eq!(opacity(&t), 0.0);
}

// ---------------------------------------------------------------------------
// LayoutBuilder and MediaQuery.

#[test]
fn layout_builder_builds_for_its_constraints() {
    let log = new_log();
    let l = log.clone();
    let mut t = WidgetTester::new();
    t.pump_widget(LayoutBuilder::new(move |_, c| {
        push(&l, format!("{}x{}", c.max_width, c.max_height));
        SizedBox::new(c.max_width / 2.0, 10.0).into_widget()
    }))
    .unwrap();
    assert_eq!(take(&log), vec!["800x600"]);
    let lb = t.find_by_type::<LayoutBuilder>()[0];
    assert_eq!(
        t.state::<LayoutBuilderState, _>(lb, LayoutBuilderState::constraints),
        Some(Some(BoxConstraints::tight(Size::new(800.0, 600.0))))
    );
    assert_eq!(t.owner().last_frame_layout_rounds(), 2);
    // Same constraints: no rebuild.
    t.pump().unwrap();
    let rid = t.render_id(lb).unwrap();
    t.owner_mut().render_tree_mut().mark_needs_layout(rid);
    t.pump().unwrap();
    assert!(take(&log).is_empty());
    // New constraints: one rebuild.
    t.set_view_size(Size::new(400.0, 300.0));
    t.pump().unwrap();
    assert_eq!(take(&log), vec!["400x300"]);
    t.pump().unwrap();
    assert!(take(&log).is_empty());
}

#[test]
fn layout_builder_inside_list_items() {
    let mut t = WidgetTester::new();
    t.pump_widget(ListView::builder(Some(100), |_, i| {
        Some(LayoutBuilder::new(move |_, c| Cell::new(i, c.max_width / 10.0).into_widget()).into_widget())
    }))
    .unwrap();
    // Items are 80 high: 850 / 80 -> 11 items (0..=10).
    assert_eq!(cell_ids(&t), (0..11).collect::<Vec<_>>());
    let r = t.global_rect(cell(&t, 3).unwrap()).unwrap();
    assert_eq!((r.top, r.height()), (240.0, 80.0));
    assert!(
        t.owner().last_frame_layout_rounds() <= 4,
        "{}",
        t.owner().last_frame_layout_rounds()
    );
    // Narrower: items get shorter, more are built.
    t.set_view_size(Size::new(400.0, 600.0));
    t.pump().unwrap();
    assert_eq!(cell_ids(&t), (0..22).collect::<Vec<_>>());
}

#[test]
fn media_query_reaches_dependents_and_scales_text() {
    let log = new_log();
    let l = log.clone();
    let probe = Builder::new(move |cx| {
        let data = MediaQuery::of(cx);
        push(
            &l,
            format!(
                "{} {} {}",
                data.size.width, data.text_scale_factor, data.device_pixel_ratio
            ),
        );
        SizedBox::shrink().into_widget()
    });
    let mut t = WidgetTester::new();
    let data = t.media_query_data();
    t.pump_widget_with_media(data, probe.clone()).unwrap();
    assert_eq!(take(&log), vec!["800 1 1"]);
    t.pump_widget_with_media(data.with_text_scale_factor(2.0), probe.clone())
        .unwrap();
    assert_eq!(take(&log), vec!["800 2 1"]);
    // Text reads the scale.
    let text = |scale: f64| {
        MediaQuery::new(
            MediaQueryData::from_view(Size::new(800.0, 600.0), 1.0).with_text_scale_factor(scale),
            crate::Align::new(molt_core::Alignment::TOP_LEFT).child(Text::new("Hello")),
        )
    };
    t.pump_widget(text(1.0)).unwrap();
    let small = t.size(t.find_text("Hello")[0]).unwrap();
    t.pump_widget(text(2.0)).unwrap();
    let big = t.size(t.find_text("Hello")[0]).unwrap();
    assert!((big.height - 2.0 * small.height).abs() < 1.0, "{small:?} {big:?}");
}

// ---------------------------------------------------------------------------
// Semantics.

#[test]
fn semantics_of_a_list_of_tappable_rows() {
    let log = new_log();
    let l = log.clone();
    let mut t = WidgetTester::new();
    t.pump_widget(
        ListView::builder(Some(100), move |_, i| {
            let l = l.clone();
            Some(
                GestureDetector::new()
                    .on_tap(move |_| push(&l, format!("tap {i}")))
                    .child(SizedBox::from_options(None, Some(50.0)).child(Text::new(format!("Row {i}"))))
                    .into_widget(),
            )
        })
        .item_extent(50.0),
    )
    .unwrap();
    let sem = t.semantics();
    let row3 = sem.find_by_label("Row 3").unwrap();
    let node = sem.node(row3).unwrap();
    assert!(node.actions().contains(SemanticsAction::Tap));
    assert!(!node.is_hidden());
    // Row 13 (650..700) is built in the cache area: present but hidden.
    let cached_row = sem.find_by_label("Row 13").unwrap();
    assert!(
        sem.node(cached_row)
            .unwrap()
            .flags()
            .contains(SemanticsFlag::IsHidden)
    );
    assert!(sem.find_by_label("Row 17").is_none());
    // Tap routes to the right callback.
    assert!(t.perform_semantics_action(row3, SemanticsAction::Tap));
    assert_eq!(take(&log), vec!["tap 3"]);
    // The viewport node scrolls: ScrollUp reveals later rows.
    let sem = t.semantics();
    let root = sem.root().unwrap();
    let viewport = sem
        .tree()
        .descendants(root)
        .filter_map(|id| sem.tree().get(id))
        .find(|n| n.actions().contains(SemanticsAction::ScrollUp))
        .map(molt_semantics::SemanticsNode::id)
        .unwrap();
    assert!(
        !sem.node(viewport)
            .unwrap()
            .actions()
            .contains(SemanticsAction::ScrollDown)
    );
    assert!(t.perform_semantics_action(viewport, SemanticsAction::ScrollUp));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 480.0);
    let sem = t.semantics();
    assert!(
        sem.node(viewport)
            .unwrap()
            .actions()
            .contains(SemanticsAction::ScrollDown)
    );
    let row10 = sem.find_by_label("Row 10").unwrap();
    assert!(!sem.node(row10).unwrap().is_hidden());
    assert!(t.perform_semantics_action(viewport, SemanticsAction::ScrollDown));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 0.0);
}

#[test]
fn semantics_widgets_set_properties_and_actions() {
    let log = new_log();
    let (l1, l2) = (log.clone(), log.clone());
    let mut t = WidgetTester::new();
    t.pump_widget(crate::Column::new(vec![
        crate::Semantics::label("Volume", SizedBox::new(100.0, 20.0))
            .container(true)
            .on_increase(move |_| push(&l1, "up"))
            .on_decrease(move |_| push(&l2, "down"))
            .into_widget(),
        crate::ExcludeSemantics::new(Text::new("hidden")).into_widget(),
        crate::MergeSemantics::new(crate::Column::new(vec![
            Text::new("A").into_widget(),
            Text::new("B").into_widget(),
        ]))
        .into_widget(),
        GestureDetector::new()
            .on_tap(|_| {})
            .exclude_from_semantics(true)
            .child(Text::new("plain"))
            .into_widget(),
    ]))
    .unwrap();
    let sem = t.semantics();
    let volume = sem.find_by_label("Volume").unwrap();
    let actions = sem.node(volume).unwrap().actions();
    assert!(actions.contains(SemanticsAction::Increase) && actions.contains(SemanticsAction::Decrease));
    assert!(sem.find_by_label("hidden").is_none());
    assert!(sem.find_by_label("A\nB").is_some(), "{}", sem.debug_dump());
    let plain = sem.find_by_label("plain").unwrap();
    assert!(!sem.node(plain).unwrap().actions().contains(SemanticsAction::Tap));
    assert!(t.perform_semantics_action(volume, SemanticsAction::Increase));
    assert!(t.perform_semantics_action(volume, SemanticsAction::Decrease));
    assert_eq!(take(&log), vec!["up", "down"]);
}

/// Flutter's `_RenderSingleChildViewport` sizes itself to
/// `constraints.constrain(child.size)`, with the main axis unbounded for
/// the child and the cross axis passed through. So under loose
/// constraints a horizontal `SingleChildScrollView` is as wide as its
/// content (up to the maximum), and it fills only tight constraints.
#[test]
fn horizontal_single_child_scroll_view_sizes_like_flutter() {
    use molt_core::{BoxConstraints, Size};
    let content = || crate::SizedBox::new(100.0, 50.0);
    let scroll = |c: crate::SizedBox| {
        crate::SingleChildScrollView::new(c).scroll_direction(molt_core::Axis::Horizontal)
    };
    let mut t = WidgetTester::with_constraints(BoxConstraints::loose(Size::new(400.0, 300.0)));
    t.pump_widget(scroll(content())).unwrap();
    let e = super::find_one::<crate::SingleChildScrollView>(&t);
    assert_eq!(t.size(e), Some(Size::new(100.0, 50.0)));
    // Wider content than the maximum: clamped, and scrollable.
    t.pump_widget(scroll(crate::SizedBox::new(900.0, 50.0))).unwrap();
    let e = super::find_one::<crate::SingleChildScrollView>(&t);
    assert_eq!(t.size(e), Some(Size::new(400.0, 50.0)));
    // Tight constraints: fills them; the child gets the tight height.
    let mut t = WidgetTester::with_size(Size::new(400.0, 300.0));
    t.pump_widget(scroll(content())).unwrap();
    let e = super::find_one::<crate::SingleChildScrollView>(&t);
    assert_eq!(t.size(e), Some(Size::new(400.0, 300.0)));
}
