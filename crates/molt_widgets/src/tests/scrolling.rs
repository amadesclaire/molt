//! Scrollables, scroll views, lazy lists, page views, scrollbars and
//! notifications.

use std::time::Duration;

use molt_core::{Axis, Offset};
use molt_scroll::{ScrollNotification, ScrollNotificationKind};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, ElementId, IntoWidget, LazySliverState, ListView, NotificationListener, ScrollController,
    Scrollable, ScrollableHandle, SingleChildScrollView, SizedBox, State, StatefulWidget, Widget,
};

/// A box of a fixed height that remembers a counter in its state.
#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub(crate) id: usize,
    pub(crate) extent: f64,
    pub(crate) axis: Axis,
}

impl Cell {
    pub(crate) fn new(id: usize, extent: f64) -> Self {
        Self {
            id,
            extent,
            axis: Axis::Vertical,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct CellState {
    pub(crate) counter: u32,
}

impl StatefulWidget for Cell {
    type State = CellState;
    fn create_state(&self) -> CellState {
        CellState::default()
    }
}

impl State<Cell> for CellState {
    fn build(&mut self, widget: &Cell, _cx: &mut BuildCx<'_>) -> Widget {
        match widget.axis {
            Axis::Vertical => SizedBox::from_options(None, Some(widget.extent)).into_widget(),
            Axis::Horizontal => SizedBox::from_options(Some(widget.extent), None).into_widget(),
        }
    }
}

/// The ids of the mounted cells, in tree order.
pub(crate) fn cell_ids(t: &WidgetTester) -> Vec<usize> {
    t.find_by_type::<Cell>()
        .into_iter()
        .filter_map(|e| t.owner().widget(e)?.downcast_ref::<Cell>().map(|c| c.id))
        .collect()
}

/// The element of the cell with `id`.
pub(crate) fn cell(t: &WidgetTester, id: usize) -> Option<ElementId> {
    t.find_by_type::<Cell>().into_iter().find(|&e| {
        t.owner()
            .widget(e)
            .and_then(|w| w.downcast_ref::<Cell>())
            .is_some_and(|c| c.id == id)
    })
}

/// The only scrollable's handle.
pub(crate) fn scrollable(t: &WidgetTester) -> ScrollableHandle {
    let found = t.find_by_type::<Scrollable>();
    assert!(!found.is_empty(), "no scrollable");
    ScrollableHandle::new(found[0])
}

pub(crate) fn pixels(t: &WidgetTester) -> f64 {
    scrollable(t).pixels(t).unwrap_or(f64::NAN)
}

/// A vertical list of `n` cells `extent` high, built lazily.
fn fixed_list(n: usize, extent: f64) -> ListView {
    ListView::builder(Some(n), move |_, i| Some(Cell::new(i, extent).into_widget())).item_extent(extent)
}

fn log_notifications<M>(log: &Log, child: impl IntoWidget<M>) -> Widget {
    let log = log.clone();
    NotificationListener::<ScrollNotification>::new(child.into_widget(), move |_, n| {
        let name = match n.kind() {
            ScrollNotificationKind::ScrollStart => "start",
            ScrollNotificationKind::ScrollUpdate => "update",
            ScrollNotificationKind::Overscroll => "overscroll",
            ScrollNotificationKind::ScrollEnd => "end",
            ScrollNotificationKind::UserScroll => "user",
            ScrollNotificationKind::ScrollMetricsChanged => "metrics",
        };
        push(&log, name);
        false
    })
    .into_widget()
}

// ---------------------------------------------------------------------------
// SingleChildScrollView.

#[test]
fn single_child_scroll_view_drag_scrolls_and_clamps() {
    let mut t = WidgetTester::new();
    t.pump_widget(SingleChildScrollView::new(SizedBox::new(800.0, 2000.0)))
        .unwrap();
    let s = scrollable(&t);
    let m = s.metrics(&t).unwrap();
    assert_eq!(
        (m.min_scroll_extent, m.max_scroll_extent, m.viewport_dimension),
        (0.0, 1400.0, 600.0)
    );
    assert_eq!(pixels(&t), 0.0);

    // Drag up by 300. The recognizer waits for the 20 px touch slop, then
    // reports the whole movement since the down, so all 300 px scroll.
    t.drag_from(Offset::new(400.0, 400.0), Offset::new(0.0, -300.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 300.0);
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 300.0);

    // Dragging far past the end clamps at max (clamping physics).
    t.drag_from(Offset::new(400.0, 500.0), Offset::new(0.0, -5000.0));
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 1400.0);

    // And past the start clamps at 0.
    t.drag_from(Offset::new(400.0, 100.0), Offset::new(0.0, 5000.0));
    t.pump_and_settle().unwrap();
    assert_eq!(pixels(&t), 0.0);
}

#[test]
fn fling_settles_in_range_with_ordered_notifications() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(log_notifications(
        &log,
        SingleChildScrollView::new(SizedBox::new(800.0, 5000.0)),
    ))
    .unwrap();
    take(&log);
    t.fling_from(Offset::new(400.0, 500.0), Offset::new(0.0, -200.0), 2000.0);
    let after_release = pixels(&t);
    t.pump_and_settle().unwrap();
    let rest = pixels(&t);
    assert!(
        rest > after_release,
        "fling carried on: {after_release} -> {rest}"
    );
    assert!((0.0..=4400.0).contains(&rest));
    assert!(!scrollable(&t).is_scrolling(&t).unwrap());
    // Metrics notifications also arrive while the position moves (see the
    // report); only the scroll lifecycle is checked here.
    let entries: Vec<String> = take(&log)
        .into_iter()
        .filter(|e| e != "metrics" && e != "user")
        .collect();
    let first_start = entries.iter().position(|e| e == "start").unwrap();
    let first_update = entries.iter().position(|e| e == "update").unwrap();
    let last_end = entries.iter().rposition(|e| e == "end").unwrap();
    let last_update = entries.iter().rposition(|e| e == "update").unwrap();
    assert!(first_start < first_update, "{entries:?}");
    assert!(last_update < last_end, "{entries:?}");
    assert_eq!(entries.last().map(String::as_str), Some("end"), "{entries:?}");
}

#[test]
fn wheel_scrolls_and_clamps() {
    let mut t = WidgetTester::new();
    t.pump_widget(SingleChildScrollView::new(SizedBox::new(800.0, 1000.0)))
        .unwrap();
    t.scroll_wheel_at(Offset::new(400.0, 300.0), Offset::new(0.0, 120.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 120.0);
    t.scroll_wheel_at(Offset::new(400.0, 300.0), Offset::new(0.0, 1000.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 400.0);
    // A horizontal wheel does not move a vertical scrollable.
    t.scroll_wheel_at(Offset::new(400.0, 300.0), Offset::new(50.0, 0.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 400.0);
}

// ---------------------------------------------------------------------------
// Lazy lists.

#[test]
fn builder_list_builds_viewport_plus_cache_only() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(10_000, 50.0)).unwrap();
    // 600 px viewport + 250 px cache after = 850 px = 17 cells of 50.
    assert_eq!(cell_ids(&t), (0..17).collect::<Vec<_>>());
    assert!(
        t.owner().last_frame_layout_rounds() <= 3,
        "{}",
        t.owner().last_frame_layout_rounds()
    );
    let m = scrollable(&t).metrics(&t).unwrap();
    assert_eq!(m.max_scroll_extent, 10_000.0 * 50.0 - 600.0);

    // Drag up 500: offset 500, cache from 250 to 1350.
    t.drag_from(Offset::new(400.0, 550.0), Offset::new(0.0, -500.0));
    t.pump().unwrap();
    assert_eq!(pixels(&t), 500.0);
    assert_eq!(cell_ids(&t), (5..27).collect::<Vec<_>>());

    let s = scrollable(&t);
    s.jump_to(&mut t, 100_000.0);
    t.pump().unwrap();
    assert_eq!(pixels(&t), 100_000.0);
    // Visible 2000..2012, cache 1995..2016 inclusive.
    assert_eq!(cell_ids(&t), (1995..2017).collect::<Vec<_>>());
    let first = cell(&t, 2000).unwrap();
    assert_eq!(t.global_rect(first).unwrap().top, 0.0);
    assert!(t.owner().last_frame_layout_rounds() <= MAX_ROUNDS_EXPECTED);
}

const MAX_ROUNDS_EXPECTED: usize = 4;

#[test]
fn item_state_survives_small_scrolls_and_drops_far_away() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(1000, 50.0)).unwrap();
    let e = cell(&t, 3).unwrap();
    crate::StateHandle::<CellState>::new(e).set_state(&mut t, |s| s.counter = 7);
    t.pump().unwrap();
    // Scroll 100 px: cell 3 stays built and keeps its state.
    scrollable(&t).jump_to(&mut t, 100.0);
    t.pump().unwrap();
    let e2 = cell(&t, 3).unwrap();
    assert_eq!(e2, e);
    assert_eq!(t.state::<CellState, _>(e2, |s| s.counter), Some(7));
    // Far away it is dropped; coming back builds a fresh one.
    scrollable(&t).jump_to(&mut t, 20_000.0);
    t.pump().unwrap();
    assert!(cell(&t, 3).is_none());
    assert!(!t.owner().contains(e));
    scrollable(&t).jump_to(&mut t, 0.0);
    t.pump().unwrap();
    let e3 = cell(&t, 3).unwrap();
    assert_eq!(t.state::<CellState, _>(e3, |s| s.counter), Some(0));
}

#[test]
fn variable_extent_list_reaches_true_end() {
    // Heights 20, 30, ..., cycling: sum is exact.
    let heights: Vec<f64> = (0..200).map(|i| 20.0 + f64::from(i % 7) * 10.0).collect();
    let total: f64 = heights.iter().sum();
    let h = heights.clone();
    let mut t = WidgetTester::new();
    t.pump_widget(ListView::builder(Some(200), move |_, i| {
        Some(Cell::new(i, h[i]).into_widget())
    }))
    .unwrap();
    let s = scrollable(&t);
    // Steps of 500 px stay within the 600 px viewport plus 250 px cache,
    // so every child is placed next to one already laid out and the
    // offsets are exact (a far jump would place children at estimated
    // offsets, corrected later, as in Flutter).
    for _ in 0..40 {
        let m = s.metrics(&t).unwrap();
        if m.pixels >= m.max_scroll_extent {
            break;
        }
        s.jump_to(&mut t, (m.pixels + 500.0).min(m.max_scroll_extent));
        t.pump().unwrap();
    }
    // The last step aimed at the estimated end, a little past the true
    // end found by that layout; the physics bring the position back.
    t.pump_and_settle().unwrap();
    let m = s.metrics(&t).unwrap();
    assert_eq!(m.max_scroll_extent, total - 600.0);
    assert_eq!(m.pixels, total - 600.0);
    assert!(cell_ids(&t).contains(&199));
    let last = cell(&t, 199).unwrap();
    assert_eq!(t.global_rect(last).unwrap().bottom, 600.0);
}

#[test]
fn builder_without_count_ends_where_builder_returns_none() {
    let mut t = WidgetTester::new();
    t.pump_widget(ListView::builder(None, |_, i| {
        (i < 30).then(|| Cell::new(i, 50.0).into_widget())
    }))
    .unwrap();
    let s = scrollable(&t);
    // Until the builder returns None the extent is unknown (infinite).
    assert_eq!(s.metrics(&t).unwrap().max_scroll_extent, f64::INFINITY);
    s.jump_to(&mut t, 700.0);
    t.pump().unwrap();
    let m = s.metrics(&t).unwrap();
    assert_eq!(m.max_scroll_extent, 30.0 * 50.0 - 600.0);
    assert_eq!(m.pixels, 700.0);
    assert_eq!(cell_ids(&t).last(), Some(&29));
}

#[test]
fn layout_rounds_are_bounded() {
    let mut t = WidgetTester::new();
    t.pump_widget(ListView::builder(Some(10_000), |_, i| {
        Some(Cell::new(i, 20.0 + f64::from(u8::try_from(i % 5).unwrap_or(0)) * 15.0).into_widget())
    }))
    .unwrap();
    let rounds = t.owner().last_frame_layout_rounds();
    assert!((2..=crate::MAX_LAYOUT_ROUNDS).contains(&rounds), "{rounds}");
    scrollable(&t).jump_to(&mut t, 50_000.0);
    t.pump().unwrap();
    let rounds = t.owner().last_frame_layout_rounds();
    assert!(rounds <= crate::MAX_LAYOUT_ROUNDS, "{rounds}");
    // A frame with nothing to do takes one round.
    t.pump().unwrap();
    assert_eq!(t.owner().last_frame_layout_rounds(), 1);
}

#[test]
fn lazy_state_reports_live_indices() {
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(100, 100.0)).unwrap();
    let lazy = t.find_by_type::<crate::SliverFixedExtentList>()[0];
    let live = t
        .state::<LazySliverState, _>(lazy, LazySliverState::live_indices)
        .unwrap();
    assert_eq!(live, (0..9).collect::<Vec<_>>());
}

#[test]
fn controller_jump_and_animate() {
    let c = ScrollController::new();
    let mut t = WidgetTester::new();
    t.pump_widget(fixed_list(1000, 50.0).controller(c)).unwrap();
    assert!(c.has_clients(&t));
    assert_eq!(c.offset(&t), Some(0.0));
    c.animate_to(
        &mut t,
        1234.0,
        Duration::from_millis(300),
        molt_animation::curves::EASE_IN_OUT,
    );
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(150)).unwrap();
    let mid = c.offset(&t).unwrap();
    assert!(mid > 0.0 && mid < 1234.0, "{mid}");
    t.pump_and_settle().unwrap();
    assert_eq!(c.offset(&t), Some(1234.0));
    assert_eq!(cell_ids(&t).first(), Some(&(1234 / 50 - 5)));
}
