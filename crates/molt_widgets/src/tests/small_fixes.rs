//! Small fixes: focus containment in modal routes, primary scroll keys
//! without clients, follower-aware global rects, callbacks queued from
//! ticks, tester focus nodes and the semantics re-exports.

use std::time::Duration;

use molt_core::{Color, Offset, Rect, Size};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, Column, CompositedTransformFollower, CompositedTransformTarget, DefaultKeyboardActions, EventCx,
    Focus, IntoWidget, KeyEventResult, LayerLink, LogicalKey, Navigator, PageRoute, Positioned,
    PrimaryScrollController, RawDialogRoute, ScrollController, SemanticsAction, SemanticsFlag,
    SemanticsProperties, SizedBox, Stack, State, StatefulWidget, TraversalEdgeBehavior, Widget,
};

fn focusable(label: &'static str) -> Widget {
    Focus::new(SizedBox::new(40.0, 40.0)).debug_label(label).into_widget()
}

fn primary(t: &WidgetTester) -> Option<String> {
    t.owner().primary_focus().and_then(|h| h.debug_label(t))
}

#[test]
fn tab_cycles_inside_a_dialog_route_and_never_reaches_the_page() {
    let mut t = WidgetTester::new();
    let app = DefaultKeyboardActions::new(
        Navigator::new().initial_route(PageRoute::new(|_| {
            Column::new([focusable("page a"), focusable("page b")])
                .into_widget()
        })),
    );
    t.pump_widget(app).unwrap();
    let nav = Navigator::of_element(&t, t.find_by_type::<Navigator>()[0]).unwrap();
    t.send_key_down_up(LogicalKey::Tab);
    t.pump().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("page a"));
    nav.push(
        &mut t,
        RawDialogRoute::new(|_| {
            Column::new([focusable("dialog 1"), focusable("dialog 2")])
                .into_widget()
        }),
        None,
    );
    t.pump_and_settle().unwrap();
    let mut seen = Vec::new();
    for _ in 0..5 {
        t.send_key_down_up(LogicalKey::Tab);
        t.pump().unwrap();
        seen.push(primary(&t).unwrap_or_default());
    }
    assert_eq!(seen, ["dialog 1", "dialog 2", "dialog 1", "dialog 2", "dialog 1"]);
    for _ in 0..3 {
        t.send_key_down_up_with(LogicalKey::ShiftLeft, LogicalKey::Tab);
        t.pump().unwrap();
        assert!(primary(&t).is_some_and(|p| p.starts_with("dialog")));
    }
    // Popping gives focus back to the page's scope.
    nav.pop(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("page a"));
}

#[test]
fn a_parent_scope_edge_lets_tab_leave_a_nested_scope() {
    use crate::FocusScope;
    let mut t = WidgetTester::new();
    let tree = FocusScope::new(Column::new([
        focusable("outer a"),
        FocusScope::new(Column::new([focusable("inner 1"), focusable("inner 2")]))
            .traversal_edge_behavior(TraversalEdgeBehavior::ParentScope)
            .skip_traversal(true)
            .into_widget(),
        focusable("outer b"),
    ]))
    .skip_traversal(true);
    t.pump_widget(DefaultKeyboardActions::new(tree)).unwrap();
    let mut seen = Vec::new();
    for _ in 0..6 {
        t.send_key_down_up(LogicalKey::Tab);
        t.pump().unwrap();
        seen.push(primary(&t).unwrap_or_default());
    }
    assert_eq!(
        seen,
        ["outer a", "inner 1", "inner 2", "outer b", "outer a", "inner 1"]
    );
}

#[test]
fn primary_scroll_controller_without_clients_lets_scroll_keys_through() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let controller = ScrollController::new();
    let l = log.clone();
    let tree = Focus::new(
        PrimaryScrollController::new(
            controller,
            Focus::new(SizedBox::new(10.0, 10.0)).autofocus(true).debug_label("leaf"),
        ),
    )
    .on_key_event(move |_, _, event| {
        if event.kind == crate::KeyEventKind::Up {
            return KeyEventResult::Ignored;
        }
        push(&l, format!("outer {:?}", event.logical));
        KeyEventResult::Handled
    });
    t.pump_widget(DefaultKeyboardActions::new(tree)).unwrap();
    assert_eq!(primary(&t).as_deref(), Some("leaf"));
    assert!(t.send_key_down_up(LogicalKey::PageDown));
    assert_eq!(take(&log), ["outer PageDown"]);
}

#[test]
fn tester_global_rect_follows_composited_followers() {
    let mut t = WidgetTester::new();
    let link = LayerLink::new();
    let tree = Stack::new([
        Positioned::new(CompositedTransformTarget::new(link).child(SizedBox::new(20.0, 20.0)))
            .left(100.0)
            .top(50.0)
            .into_widget(),
        CompositedTransformFollower::new(link)
            .offset(Offset::new(5.0, 30.0))
            .child(SizedBox::new(10.0, 10.0).with_key(crate::Key::value("follower")))
            .into_widget(),
    ]);
    t.pump_widget(tree).unwrap();
    let follower = t.find_by_key(&crate::Key::value("follower"))[0];
    assert_eq!(t.global_rect(follower), Some(Rect::from_ltwh(105.0, 80.0, 10.0, 10.0)));
    assert_eq!(t.center(follower), Some(Offset::new(110.0, 85.0)));
}

/// Counts ticks and asks for a callback after the third.
#[derive(Clone)]
struct Ticking {
    log: Log,
}

struct TickingState;

impl StatefulWidget for Ticking {
    type State = TickingState;
    fn create_state(&self) -> TickingState {
        TickingState
    }
}

impl State<Ticking> for TickingState {
    fn init_state(&mut self, _w: &Ticking, cx: &mut BuildCx<'_>) {
        cx.start_ticker();
    }

    fn on_tick(&mut self, w: &Ticking, cx: &mut BuildCx<'_>, elapsed: Duration) {
        if elapsed >= Duration::from_millis(32) {
            cx.stop_ticker();
            let log = w.log.clone();
            let handle = cx.handle::<Self>();
            cx.run_after_ticks(move |ecx: &mut EventCx<'_>| {
                // The state is back in its element: handles work here.
                let mounted = handle.is_mounted(ecx);
                push(&log, format!("after tick, mounted {mounted}"));
            });
        }
    }

    fn build(&mut self, _w: &Ticking, _cx: &mut BuildCx<'_>) -> Widget {
        SizedBox::shrink().into_widget()
    }
}

#[test]
fn callbacks_queued_from_on_tick_run_with_an_event_context_after_the_ticks() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Ticking { log: log.clone() }).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(16)).unwrap();
    assert!(take(&log).is_empty());
    t.pump_duration(Duration::from_millis(16)).unwrap();
    assert_eq!(take(&log), ["after tick, mounted true"]);
}

#[test]
fn tester_focus_nodes_attach_and_take_focus() {
    let mut t = WidgetTester::new();
    let node = t.create_focus_node(Some("made by tester"));
    t.pump_widget(Focus::new(SizedBox::new(10.0, 10.0)).focus_node(node))
        .unwrap();
    node.request_focus(&mut t);
    t.pump().unwrap();
    assert!(node.has_primary_focus(&t));
    let scope = t.create_focus_scope_node(Some("scope"));
    assert_eq!(scope.debug_label(&t).as_deref(), Some("scope"));
}

#[test]
fn semantics_types_are_reexported() {
    let mut properties = SemanticsProperties::default();
    properties.actions.insert(SemanticsAction::Tap);
    properties.button = Some(true);
    let _ = SemanticsFlag::IsButton;
    assert!(properties.actions.contains(SemanticsAction::Tap));
    let _ = (Color::BLACK, Size::ZERO);
}
