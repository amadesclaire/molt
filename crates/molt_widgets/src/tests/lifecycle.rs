//! Lifecycle order, checked against Flutter's `framework.dart`.

use super::{Named, Probe, Tag, assert_consistent, new_log, take};
use crate::testing::WidgetTester;
use crate::{IntoWidget, Key, SizedBox, StateHandle};

use super::ProbeState;

#[test]
fn mount_order_is_create_init_deps_build_parent_first() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("a", &log).child(Probe::new("b", &log).child(Named::new("c", &log))))
        .unwrap();
    assert_eq!(
        take(&log),
        [
            "a:create_state",
            "a:init_state",
            "a:did_change_dependencies",
            "a:build",
            "b:create_state",
            "b:init_state",
            "b:did_change_dependencies",
            "b:build",
            "c:build",
        ]
    );
    assert_consistent(&t);
}

#[test]
fn update_with_same_type_calls_did_update_widget_then_build() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("a", &log).child(Probe::new("b", &log)))
        .unwrap();
    take(&log);
    t.pump_widget(Probe::new("a", &log).child(Probe::new("b", &log)))
        .unwrap();
    assert_eq!(
        take(&log),
        ["a:did_update_widget", "a:build", "b:did_update_widget", "b:build"]
    );
    assert_consistent(&t);
}

#[test]
fn update_with_different_type_replaces_the_element() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("a", &log).child(Probe::new("b", &log)))
        .unwrap();
    take(&log);
    t.pump_widget(Probe::new("a", &log).child(Named::new("n", &log)))
        .unwrap();
    // Flutter's updateChild: deactivate the old child, inflate the new one,
    // and dispose at the end of the build.
    assert_eq!(
        take(&log),
        [
            "a:did_update_widget",
            "a:build",
            "b:deactivate",
            "n:build",
            "b:dispose",
        ]
    );
    assert_consistent(&t);
}

#[test]
fn removal_disposes_children_before_parents() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let tree = Probe::new("a", &log)
        .child(Probe::new("b", &log).child(Probe::new("c", &log).child(Probe::new("d", &log))));
    t.pump_widget(tree).unwrap();
    take(&log);
    t.pump_widget(SizedBox::shrink()).unwrap();
    assert_eq!(
        take(&log),
        [
            // Deactivation runs parent first (Flutter's _deactivateRecursively).
            "a:deactivate",
            "b:deactivate",
            "c:deactivate",
            "d:deactivate",
            // Unmounting runs children first (Flutter's _unmount).
            "d:dispose",
            "c:dispose",
            "b:dispose",
            "a:dispose",
        ]
    );
    assert_eq!(t.owner().elements_len(), 1);
    assert_eq!(t.owner().render_tree().len(), 1);
    assert_consistent(&t);
}

#[test]
fn siblings_dispose_in_order_after_their_own_children() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let list = super::List::of([
        Probe::new("x", &log).child(Probe::new("x1", &log)).into_widget(),
        Probe::new("y", &log).child(Probe::new("y1", &log)).into_widget(),
    ]);
    t.pump_widget(list).unwrap();
    take(&log);
    t.pump_widget(super::List::of([])).unwrap();
    let entries = take(&log);
    let disposes: Vec<&str> = entries
        .iter()
        .filter(|e| e.ends_with(":dispose"))
        .map(String::as_str)
        .collect();
    // Each subtree is unmounted children first. Both roots are at the same
    // depth, so Flutter processes them in reverse of the inactive order.
    let x1 = disposes.iter().position(|e| *e == "x1:dispose").unwrap();
    let x = disposes.iter().position(|e| *e == "x:dispose").unwrap();
    let y1 = disposes.iter().position(|e| *e == "y1:dispose").unwrap();
    let y = disposes.iter().position(|e| *e == "y:dispose").unwrap();
    assert!(x1 < x && y1 < y);
    assert_eq!(disposes.len(), 4);
    assert_consistent(&t);
}

#[test]
fn dispose_runs_exactly_once() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("a", &log)).unwrap();
    t.pump_widget(SizedBox::shrink()).unwrap();
    t.pump().unwrap();
    t.pump_widget(SizedBox::shrink()).unwrap();
    t.owner_mut().clear_root().unwrap();
    let entries = take(&log);
    assert_eq!(entries.iter().filter(|e| *e == "a:dispose").count(), 1);
}

#[test]
fn key_change_recreates_state() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(super::List::of([Probe::new("a", &log).with_key(Key::value(1))]))
        .unwrap();
    let first = t.find_by_type::<Probe>()[0];
    StateHandle::<ProbeState>::new(first).set_state(t.owner_mut(), |s| s.count = 7);
    t.pump().unwrap();
    take(&log);
    t.pump_widget(super::List::of([Probe::new("a", &log).with_key(Key::value(2))]))
        .unwrap();
    assert_eq!(
        take(&log),
        [
            // In a multi-child list the old keyed child sits in the key map
            // and is deactivated after the new children are placed
            // (Flutter's updateChildren).
            "a:create_state",
            "a:init_state",
            "a:did_change_dependencies",
            "a:build",
            "a:deactivate",
            "a:dispose",
        ]
    );
    let second = t.find_by_type::<Probe>()[0];
    assert_ne!(first, second);
    assert!(!t.owner().contains(first));
    assert_eq!(t.state::<ProbeState, _>(second, |s| s.count), Some(0));
    assert_consistent(&t);
}

#[test]
fn render_object_element_unmount_leaves_no_render_nodes() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let deep = super::List::of([
        Named::new("a", &log)
            .child(super::List::of([
                Tag::new(1).into_widget(),
                Tag::new(2).into_widget(),
            ]))
            .into_widget(),
        Tag::new(3).into_widget(),
    ]);
    t.pump_widget(deep).unwrap();
    assert_eq!(t.owner().render_tree().len(), 5);
    t.pump_widget(Tag::new(9)).unwrap();
    assert_eq!(t.owner().render_tree().len(), 1);
    assert_eq!(t.owner().elements_len(), 1);
    assert_consistent(&t);
}

#[test]
fn key_change_of_single_child_deactivates_before_inflating() {
    // Through `update_child` (a component's child), Flutter deactivates the
    // old element before inflating the new one.
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Named::new("n", &log).child(Probe::new("a", &log).with_key(Key::value(1))))
        .unwrap();
    take(&log);
    t.pump_widget(Named::new("n", &log).child(Probe::new("a", &log).with_key(Key::value(2))))
        .unwrap();
    assert_eq!(
        take(&log),
        [
            "n:build",
            "a:deactivate",
            "a:create_state",
            "a:init_state",
            "a:did_change_dependencies",
            "a:build",
            "a:dispose",
        ]
    );
    assert_consistent(&t);
}

#[test]
fn identical_child_widget_is_not_rebuilt() {
    // Probe returns its stored child, the same instance each time, so a
    // rebuild of the probe stops there (Flutter's const-widget short circuit).
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("a", &log).child(Named::new("child", &log)))
        .unwrap();
    take(&log);
    let probe = t.find_by_type::<Probe>()[0];
    StateHandle::<ProbeState>::new(probe).set_state(t.owner_mut(), |s| s.count += 1);
    t.pump().unwrap();
    assert_eq!(take(&log), ["a:build"]);
}

#[test]
fn key_change_under_single_child_render_widget_deactivates_first() {
    // A single-child render widget updates its child with `update_child`,
    // as Flutter's SingleChildRenderObjectElement does.
    let log = new_log();
    let mut t = WidgetTester::new();
    let padded = |key: i32| {
        crate::Padding::new(molt_core::EdgeInsets::all(1.0))
            .child(Probe::new("a", &log).with_key(Key::value(key)))
    };
    t.pump_widget(padded(1)).unwrap();
    take(&log);
    t.pump_widget(padded(2)).unwrap();
    assert_eq!(
        take(&log),
        [
            "a:deactivate",
            "a:create_state",
            "a:init_state",
            "a:did_change_dependencies",
            "a:build",
            "a:dispose",
        ]
    );
    // Dropping the optional child removes it.
    t.pump_widget(crate::Padding::new(molt_core::EdgeInsets::all(1.0)))
        .unwrap();
    assert_eq!(take(&log), ["a:deactivate", "a:dispose"]);
    assert_eq!(t.owner().elements_len(), 1);
    assert_eq!(t.owner().render_tree().len(), 1);
    assert_consistent(&t);
}

/// A stateful leaf that logs its builds and, once armed, marks another
/// element dirty from inside its build.
#[derive(Clone)]
struct Poker {
    name: &'static str,
    log: super::Log,
    target: std::rc::Rc<std::cell::Cell<Option<crate::ElementId>>>,
}

#[derive(Default)]
struct PokerState {
    armed: bool,
    builds: u32,
}

impl crate::StatefulWidget for Poker {
    type State = PokerState;

    fn create_state(&self) -> PokerState {
        PokerState::default()
    }
}

impl crate::State<Poker> for PokerState {
    fn build(&mut self, w: &Poker, cx: &mut crate::BuildCx<'_>) -> crate::Widget {
        use crate::IntoWidget;
        self.builds += 1;
        super::push(&w.log, format!("{}:build", w.name));
        if std::mem::take(&mut self.armed)
            && let Some(target) = w.target.get()
        {
            crate::StateHandle::<PokerState>::new(target).set_state(cx, |s| s.builds += 0);
        }
        crate::SizedBox::shrink().into_widget()
    }
}

/// Flutter's `Element._sort` puts clean elements before dirty ones of the
/// same depth. Without that, an element rebuilt earlier in the pass and
/// marked dirty again by a later sibling's build (while a third sibling is
/// still waiting) sorted in front of the clean one and was skipped.
#[test]
fn an_element_dirtied_again_during_the_pass_is_rebuilt_in_the_same_pass() {
    use std::cell::Cell;
    use std::rc::Rc;
    let log = super::new_log();
    let target = Rc::new(Cell::new(None));
    let poker = |name| Poker {
        name,
        log: log.clone(),
        target: target.clone(),
    };
    let mut t = WidgetTester::new();
    t.pump_widget(super::List::of([
        crate::IntoWidget::into_widget(poker("r")),
        crate::IntoWidget::into_widget(poker("s")),
        crate::IntoWidget::into_widget(poker("u")),
    ]))
    .unwrap();
    let pokers = t.find_by_type::<Poker>();
    let [r, s, u] = [pokers[0], pokers[1], pokers[2]];
    target.set(Some(r));
    super::take(&log);
    // All three dirty, in tree order; `s` re-dirties `r` while `u` waits.
    crate::StateHandle::<PokerState>::new(r).set_state(&mut t, |st| st.builds += 0);
    crate::StateHandle::<PokerState>::new(s).set_state(&mut t, |st| st.armed = true);
    crate::StateHandle::<PokerState>::new(u).set_state(&mut t, |st| st.builds += 0);
    t.pump().unwrap();
    assert_eq!(super::take(&log), ["r:build", "s:build", "r:build", "u:build"]);
    assert!(!t.owner().needs_build());
}
