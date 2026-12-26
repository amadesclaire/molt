//! `SliverReorderableList`, `ReorderableList` and `ReorderableListView`:
//! the proxy in the overlay, the gap, the drop animation, `on_reorder`,
//! long press handles and auto-scrolling.

use std::rc::Rc;
use std::time::Duration;

use molt_core::{Offset, Size};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    IntoWidget, Key, Overlay, OverlayEntry, ReorderableDragStartListener, ReorderableList,
    ReorderableListView, ScrollController, SizedBox, SliverReorderableListState, Text, Widget,
};

const ITEM: f64 = 50.0;

fn label(i: usize) -> String {
    format!("item {i}")
}

fn in_overlay(child: Widget) -> Widget {
    Overlay::new(vec![OverlayEntry::new(move |_| child.clone())]).into_widget()
}

/// A list of `n` items, 50 px each, each one a drag handle.
fn list(n: usize, log: &Log, controller: Option<ScrollController>) -> Widget {
    let log = log.clone();
    let mut list = ReorderableList::new(
        n,
        |_cx, i| {
            ReorderableDragStartListener::new(i, SizedBox::new(300.0, ITEM).child(Text::new(label(i))))
                .into_widget()
                .with_key(Key::value(i as u64))
        },
        move |_cx, from, to| push(&log, format!("reorder {from} -> {to}")),
    );
    if let Some(c) = controller {
        list = list.controller(c);
    }
    in_overlay(list.into_widget())
}

fn top_of(t: &WidgetTester, i: usize) -> Option<f64> {
    let found = t.find_text(&label(i));
    found.first().and_then(|&e| t.global_rect(e)).map(|r| r.top)
}

fn list_state<R>(t: &WidgetTester, f: impl FnOnce(&SliverReorderableListState) -> R) -> R {
    let e = super::find_one::<crate::SliverReorderableList>(t);
    t.state::<SliverReorderableListState, _>(e, f).unwrap()
}

/// Drags with moves of `step` until `total` is covered, pumping between.
fn drag_by(t: &mut WidgetTester, from: Offset, total: Offset, steps: u32) -> crate::testing::TestGesture {
    let mut g = t.start_gesture(from);
    let step = total * (1.0 / f64::from(steps));
    for _ in 0..steps {
        g.move_by(t, step);
        t.pump_duration(Duration::from_millis(16)).unwrap();
    }
    g
}

#[test]
fn dragging_an_item_down_opens_a_gap_and_reorders_on_drop() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(300.0, 400.0));
    t.pump_widget(list(5, &log, None)).unwrap();
    assert_eq!(top_of(&t, 2), Some(100.0));
    // Pick up item 0 by its middle and move it 120 px down.
    let mut g = drag_by(&mut t, Offset::new(150.0, 25.0), Offset::new(0.0, 120.0), 6);
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), Some(0));
    assert_eq!(list_state(&t, SliverReorderableListState::insert_index), Some(3));
    // The proxy follows the pointer, in the overlay.
    let proxy = list_state(&t, SliverReorderableListState::proxy_offset).unwrap();
    assert!((proxy.dy - 120.0).abs() < 1e-6, "{proxy:?}");
    // Let the items finish sliding: items 1 and 2 moved up and the gap is
    // at 100..150.
    t.pump_duration(Duration::from_millis(300)).unwrap();
    t.pump().unwrap();
    assert_eq!(top_of(&t, 1), Some(0.0));
    assert_eq!(top_of(&t, 2), Some(50.0));
    assert_eq!(top_of(&t, 3), Some(150.0));
    // The proxy shows a copy of item 0: two "item 0" texts.
    assert_eq!(t.find_text(&label(0)).len(), 2);
    g.up(&mut t);
    t.pump().unwrap();
    assert!(take(&log).is_empty(), "reorder waits for the drop animation");
    t.pump_duration(Duration::from_millis(150)).unwrap();
    t.pump_duration(Duration::from_millis(150)).unwrap();
    t.pump().unwrap();
    assert_eq!(take(&log), ["reorder 0 -> 3"]);
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), None);
    assert_eq!(t.find_text(&label(0)).len(), 1, "the proxy is gone");
    assert!(!t.owner().has_active_tickers());
}

#[test]
fn dragging_up_and_dropping_in_place() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(300.0, 400.0));
    t.pump_widget(list(5, &log, None)).unwrap();
    // Item 3 up by 110 px: over item 1's first half.
    let mut g = drag_by(&mut t, Offset::new(150.0, 175.0), Offset::new(0.0, -110.0), 5);
    assert_eq!(list_state(&t, SliverReorderableListState::insert_index), Some(1));
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(take(&log), ["reorder 3 -> 1"]);
    // A drag that comes back drops in place without a reorder.
    let mut g = drag_by(&mut t, Offset::new(150.0, 75.0), Offset::new(0.0, 60.0), 3);
    g.move_by(&mut t, Offset::new(0.0, -60.0));
    t.pump().unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert!(take(&log).is_empty());
}

#[test]
fn the_proxy_decorator_gets_the_lift_animation() {
    let log = new_log();
    let values = new_log();
    let mut t = WidgetTester::with_size(Size::new(300.0, 400.0));
    let seen = values.clone();
    let reorders = log.clone();
    let view = ReorderableList::new(
        3,
        |_cx, i| {
            ReorderableDragStartListener::new(i, SizedBox::new(300.0, ITEM).child(Text::new(label(i))))
                .into_widget()
                .with_key(Key::value(i as u64))
        },
        move |_cx, from, to| push(&reorders, format!("reorder {from} -> {to}")),
    )
    .map_sliver(move |s| {
        s.proxy_decorator(move |_cx, child, index, value| {
            push(&seen, format!("{index} {value:.2}"));
            child
        })
    });
    t.pump_widget(in_overlay(view.into_widget())).unwrap();
    let mut g = drag_by(&mut t, Offset::new(150.0, 25.0), Offset::new(0.0, 30.0), 2);
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let seen = take(&values);
    assert!(seen.iter().all(|v| v.starts_with("0 ")), "{seen:?}");
    assert_eq!(seen.last().map(String::as_str), Some("0 1.00"), "{seen:?}");
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    // The value runs back down. The proxy is removed in the frame that
    // reaches 0, so 0 itself is never built.
    let seen: Vec<f64> = take(&values)
        .iter()
        .map(|v| v.trim_start_matches("0 ").parse().unwrap())
        .collect();
    assert!(seen.windows(2).all(|w| w[1] <= w[0]), "{seen:?}");
    assert!(seen.last().is_some_and(|v| *v < 0.1), "{seen:?}");
    assert_eq!(t.find_text(&label(0)).len(), 1, "the proxy is gone");
}

#[test]
fn the_list_view_starts_drags_on_a_long_press() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(300.0, 400.0));
    let reorders = log.clone();
    let children: Vec<Widget> = (0..4)
        .map(|i| {
            SizedBox::new(300.0, ITEM)
                .child(Text::new(label(i)))
                .into_widget()
                .with_key(Key::value(i as u64))
        })
        .collect();
    let view = ReorderableListView::new(children, move |_cx, from, to| {
        push(&reorders, format!("reorder {from} -> {to}"));
    })
    .header(SizedBox::new(300.0, 20.0));
    t.pump_widget(in_overlay(view.into_widget())).unwrap();
    assert_eq!(top_of(&t, 0), Some(20.0), "below the header");
    // A quick drag scrolls (or does nothing) but does not reorder.
    let mut g = drag_by(&mut t, Offset::new(150.0, 45.0), Offset::new(0.0, 100.0), 4);
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), None);
    // Hold, then move item 0 to the end.
    let mut g = t.start_gesture(Offset::new(150.0, 45.0));
    t.pump_duration(Duration::from_millis(600)).unwrap();
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), Some(0));
    // 208 px, past the end of the last item: at exactly 200 px the proxy
    // only touches its edge, which Flutter's rule does not count as past.
    for _ in 0..8 {
        g.move_by(&mut t, Offset::new(0.0, 26.0));
        t.pump_duration(Duration::from_millis(16)).unwrap();
    }
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(take(&log), ["reorder 0 -> 4"]);
}

#[test]
fn dragging_near_the_bottom_edge_scrolls_the_list() {
    let log = new_log();
    let controller = ScrollController::new();
    let mut t = WidgetTester::with_size(Size::new(300.0, 200.0));
    t.pump_widget(list(20, &log, Some(controller))).unwrap();
    assert_eq!(controller.offset(&t), Some(0.0));
    // Item 1 dragged so its proxy pokes 10 px past the bottom edge.
    let mut g = drag_by(&mut t, Offset::new(150.0, 75.0), Offset::new(0.0, 110.0), 5);
    let before = controller.offset(&t).unwrap();
    for _ in 0..10 {
        t.pump_duration(Duration::from_millis(20)).unwrap();
    }
    let after = controller.offset(&t).unwrap();
    // 10 px of overdrag scrolls about 10 px every 20 ms.
    assert!(after - before > 50.0, "before {before}, after {after}");
    // The gap followed: the insertion index grew as the list scrolled.
    let insert = list_state(&t, SliverReorderableListState::insert_index).unwrap();
    assert!(insert > 3, "{insert}");
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    let entries = take(&log);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert!(entries[0].starts_with("reorder 1 -> "), "{entries:?}");
}

#[test]
fn start_listeners_outside_a_list_do_nothing() {
    let mut t = WidgetTester::new();
    let ran = Rc::new(std::cell::Cell::new(0));
    t.pump_widget(ReorderableDragStartListener::new(0, SizedBox::new(50.0, 50.0)))
        .unwrap();
    t.drag_from(Offset::new(25.0, 25.0), Offset::new(0.0, 100.0));
    t.pump().unwrap();
    assert_eq!(ran.get(), 0);
}

#[test]
fn stateful_reorder_updates_item_positions_and_supports_repeat_drags() {
    let mut t = WidgetTester::with_size(Size::new(300.0, 400.0));
    let view = crate::StatefulBuilder::new(vec!["A", "B", "C", "D"], |_cx, items, handle| {
        let items = items.clone();
        ReorderableList::new(
            items.len(),
            move |_cx, i| {
                let text = items[i];
                ReorderableDragStartListener::new(i, SizedBox::new(300.0, ITEM).child(Text::new(text)))
                    .into_widget()
                    .with_key(Key::value(text))
            },
            move |cx, from, mut to| {
                handle.set_state(cx, |s| {
                    if from < to {
                        to -= 1;
                    }
                    let moved = s.value.remove(from);
                    s.value.insert(to, moved);
                });
            },
        )
        .into_widget()
    });
    t.pump_widget(in_overlay(view.into_widget())).unwrap();
    let top = |t: &WidgetTester, name: &str| {
        t.find_text(name)
            .first()
            .and_then(|&e| t.global_rect(e))
            .map(|r| r.top)
    };
    assert_eq!(top(&t, "A"), Some(0.0));
    assert_eq!(top(&t, "B"), Some(50.0));
    assert_eq!(top(&t, "C"), Some(100.0));

    // Move "A" down past "B" and "C": [B, C, A, D].
    let mut g = drag_by(&mut t, Offset::new(150.0, 25.0), Offset::new(0.0, 120.0), 6);
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(top(&t, "B"), Some(0.0));
    assert_eq!(top(&t, "C"), Some(50.0));
    assert_eq!(top(&t, "A"), Some(100.0));
    assert_eq!(top(&t, "D"), Some(150.0));

    // Drag "D" (now at index 3) up to the top: [D, B, C, A].
    let mut g = drag_by(&mut t, Offset::new(150.0, 175.0), Offset::new(0.0, -160.0), 8);
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(top(&t, "D"), Some(0.0));
    assert_eq!(top(&t, "B"), Some(50.0));
    assert_eq!(top(&t, "C"), Some(100.0));
    assert_eq!(top(&t, "A"), Some(150.0));
}

#[test]
fn horizontal_reorder_and_start_end_callbacks() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(400.0, 100.0));
    let (on_start, on_end, on_reorder) = (log.clone(), log.clone(), log.clone());
    let view = ReorderableList::new(
        4,
        |_cx, i| {
            ReorderableDragStartListener::new(i, SizedBox::new(ITEM, 100.0).child(Text::new(label(i))))
                .into_widget()
                .with_key(Key::value(i as u64))
        },
        move |_cx, from, to| push(&on_reorder, format!("reorder {from} -> {to}")),
    )
    .scroll_direction(molt_core::Axis::Horizontal)
    .map_sliver(move |s| {
        s.on_reorder_start(move |_cx, i| push(&on_start, format!("start {i}")))
            .on_reorder_end(move |_cx, i| push(&on_end, format!("end {i}")))
    });
    t.pump_widget(in_overlay(view.into_widget())).unwrap();

    let mut g = drag_by(&mut t, Offset::new(25.0, 50.0), Offset::new(120.0, 0.0), 6);
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), Some(0));
    assert_eq!(list_state(&t, SliverReorderableListState::insert_index), Some(3));
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(take(&log), ["start 0", "end 3", "reorder 0 -> 3"]);
}

#[test]
fn cancel_item_drag_restores_items_without_reordering() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(300.0, 400.0));
    let inner = list(4, &log, None);
    let view = crate::Focus::new(inner)
        .autofocus(true)
        .on_key_event(|cx, _node, event| {
            if event.kind == crate::KeyEventKind::Down && event.logical == crate::LogicalKey::Escape {
                let owner = cx.owner();
                if let Some(root) = owner.root() {
                    for e in owner.descendants(root) {
                        if owner
                            .widget(e)
                            .is_some_and(Widget::is::<crate::SliverReorderableList>)
                        {
                            crate::cancel_item_drag(cx, crate::StateHandle::new(e));
                            return crate::KeyEventResult::Handled;
                        }
                    }
                }
            }
            crate::KeyEventResult::Ignored
        });
    t.pump_widget(view).unwrap();
    let mut g = drag_by(&mut t, Offset::new(150.0, 25.0), Offset::new(0.0, 120.0), 6);
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), Some(0));
    t.send_key_down_up(crate::LogicalKey::Escape);
    t.pump_and_settle().unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert!(take(&log).is_empty());
    assert_eq!(list_state(&t, SliverReorderableListState::drag_index), None);
    assert_eq!(t.find_text(&label(0)).len(), 1);
    assert_eq!(top_of(&t, 0), Some(0.0));
    assert_eq!(top_of(&t, 1), Some(50.0));
    assert_eq!(top_of(&t, 2), Some(100.0));
}
