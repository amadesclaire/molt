//! `set_state`, state handles, taps and the counter example.

use molt_core::{Color, Offset, Rect, Size};
use molt_paint::DrawOp;

use super::{List, Named, Probe, ProbeState, Tag, assert_consistent, count, new_log, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, BuildError, ColoredBox, FrameError, GestureDetector, IntoWidget, SizedBox, State, StateHandle,
    StatefulBuilder, StatefulBuilderState, StatefulWidget, Widget,
};

/// Flutter's counter example: tapping grows a colored box.
struct Counter;

struct CounterState {
    count: u32,
}

impl StatefulWidget for Counter {
    type State = CounterState;

    fn create_state(&self) -> CounterState {
        CounterState { count: 0 }
    }
}

fn counter_color(count: u32) -> Color {
    if count.is_multiple_of(2) {
        Color::RED
    } else {
        Color::BLUE
    }
}

impl State<Counter> for CounterState {
    fn build(&mut self, _widget: &Counter, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        GestureDetector::new()
            .on_tap(move |ecx| {
                handle.set_state(ecx, |s| s.count += 1);
            })
            .child(
                SizedBox::new(10.0 + 10.0 * f64::from(self.count), 20.0)
                    .child(ColoredBox::new(counter_color(self.count))),
            )
            .into_widget()
    }
}

fn rects(list: &molt_paint::DisplayList) -> Vec<(Rect, Color)> {
    list.ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, paint } => Some((*rect, paint.color)),
            _ => None,
        })
        .collect()
}

#[test]
fn counter_end_to_end() {
    let mut t = WidgetTester::new();
    // Loose constraints so the SizedBox decides its own size.
    t.set_constraints(molt_core::BoxConstraints::loose(Size::new(800.0, 600.0)));
    let first = t.pump_widget(Counter).unwrap();
    assert_eq!(first.size, Size::new(10.0, 20.0));
    assert_eq!(
        rects(&first.display_list),
        [(Rect::from_ltwh(0.0, 0.0, 10.0, 20.0), Color::RED)]
    );
    let counter = super::find_one::<Counter>(&t);
    let colored = super::find_one::<ColoredBox>(&t);
    let render_before = t.render_id(colored).unwrap();

    // A tap outside the box hits nothing.
    assert_eq!(t.tap_at(Offset::new(500.0, 500.0)), 0);
    assert_eq!(t.tap_at(Offset::new(5.0, 5.0)), 1);
    assert!(t.owner().is_dirty(counter));
    let second = t.pump().unwrap();
    assert_eq!(t.state::<CounterState, _>(counter, |s| s.count), Some(1));
    assert_eq!(second.size, Size::new(20.0, 20.0));
    assert_eq!(
        rects(&second.display_list),
        [(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0), Color::BLUE)]
    );
    // The render object was updated in place.
    assert_eq!(t.render_id(colored), Some(render_before));
    assert_eq!(t.size(colored), Some(Size::new(20.0, 20.0)));

    t.tap(colored);
    t.tap(colored);
    let third = t.pump().unwrap();
    assert_eq!(third.size, Size::new(40.0, 20.0));
    assert_eq!(
        rects(&third.display_list),
        [(Rect::from_ltwh(0.0, 0.0, 40.0, 20.0), Color::BLUE)]
    );
    assert_consistent(&t);
}

/// A stateful node that logs its builds and builds a fresh logging child
/// each time.
fn fresh(name: &'static str, child: &'static str, log: &super::Log) -> Widget {
    let log = log.clone();
    StatefulBuilder::new(0_u32, move |_cx, _v, _h| {
        super::push(&log, format!("{name}:build"));
        Named::new(child, &log).into_widget()
    })
    .into_widget()
}

#[test]
fn set_state_rebuilds_only_that_subtree() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let tree = Named::new("root", &log).child(List::of([
        fresh("a", "a_child", &log),
        fresh("b", "b_child", &log),
    ]));
    t.pump_widget(tree).unwrap();
    take(&log);
    let nodes = t.find_by_type::<StatefulBuilder<u32>>();
    let builds = t.owner().build_count();
    let handle = StateHandle::<StatefulBuilderState<u32>>::new(nodes[0]);
    assert!(handle.set_state(t.owner_mut(), |s| s.value += 1));
    t.pump().unwrap();
    assert_eq!(take(&log), ["a:build", "a_child:build"]);
    assert_eq!(t.owner().build_count(), builds + 2);
    assert_eq!(
        t.state::<StatefulBuilderState<u32>, _>(nodes[0], |s| s.value),
        Some(1)
    );
    assert_eq!(
        t.state::<StatefulBuilderState<u32>, _>(nodes[1], |s| s.value),
        Some(0)
    );
    // Several set_state calls before a pump rebuild once.
    handle.set_state(t.owner_mut(), |s| s.value += 1);
    handle.set_state(t.owner_mut(), |s| s.value += 1);
    t.pump().unwrap();
    assert_eq!(take(&log), ["a:build", "a_child:build"]);
    assert_consistent(&t);
}

#[test]
fn state_survives_parent_rebuilds() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let child_log = log.clone();
    let widget = StatefulBuilder::new(0_u32, move |_cx, _v, _h| {
        Probe::new("child", &child_log).into_widget()
    });
    t.pump_widget(widget).unwrap();
    let builder = super::find_one::<StatefulBuilder<u32>>(&t);
    let child = super::find_one::<Probe>(&t);
    StateHandle::<ProbeState>::new(child).set_state(t.owner_mut(), |s| s.count = 41);
    t.pump().unwrap();
    take(&log);
    // Rebuild the parent: the child gets a new widget of the same type.
    StateHandle::<StatefulBuilderState<u32>>::new(builder).set_state(t.owner_mut(), |s| s.value += 1);
    t.pump().unwrap();
    assert_eq!(take(&log), ["child:did_update_widget", "child:build"]);
    assert_eq!(super::find_one::<Probe>(&t), child);
    assert_eq!(t.state::<ProbeState, _>(child, |s| s.count), Some(41));
}

#[test]
fn state_resets_when_type_changes() {
    let mut t = WidgetTester::new();
    let log = new_log();
    t.pump_widget(List::of([Probe::new("p", &log).into_widget()]))
        .unwrap();
    let probe = super::find_one::<Probe>(&t);
    StateHandle::<ProbeState>::new(probe).set_state(t.owner_mut(), |s| s.count = 3);
    t.pump_widget(List::of([Named::new("n", &log).into_widget()]))
        .unwrap();
    t.pump_widget(List::of([Probe::new("p", &log).into_widget()]))
        .unwrap();
    let again = super::find_one::<Probe>(&t);
    assert_ne!(probe, again);
    assert_eq!(t.state::<ProbeState, _>(again, |s| s.count), Some(0));
}

#[test]
fn stale_and_mistyped_handles_are_no_ops() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("p", &log)).unwrap();
    let probe = super::find_one::<Probe>(&t);
    let handle = StateHandle::<ProbeState>::new(probe);
    assert!(handle.is_mounted(&t));
    // Wrong state type.
    let wrong = StateHandle::<StatefulBuilderState<u8>>::new(probe);
    assert!(!wrong.set_state(t.owner_mut(), |s| s.value = 1));
    assert_eq!(wrong.read(&t, |s| s.value), None);
    assert!(!t.owner().is_dirty(probe));
    // Not a stateful element at all.
    t.pump_widget(SizedBox::shrink()).unwrap();
    let sized = super::find_one::<SizedBox>(&t);
    assert!(!StateHandle::<ProbeState>::new(sized).set_state(t.owner_mut(), |s| s.count = 1));
    // Element gone.
    assert!(!handle.is_mounted(&t));
    assert!(!handle.set_state(t.owner_mut(), |s| s.count = 1));
    assert_eq!(handle.read(t.owner(), |s| s.count), None);
    assert!(t.pump().is_ok());
}

/// A state that calls `set_state` on itself during build.
struct SelfSetter;
struct SelfSetterState {
    builds: u32,
}

impl StatefulWidget for SelfSetter {
    type State = SelfSetterState;
    fn create_state(&self) -> SelfSetterState {
        SelfSetterState { builds: 0 }
    }
}

impl State<SelfSetter> for SelfSetterState {
    fn build(&mut self, _widget: &SelfSetter, cx: &mut BuildCx<'_>) -> Widget {
        self.builds += 1;
        let handle = cx.handle::<Self>();
        let ran = handle.set_state(cx, |s| s.builds += 100);
        assert!(!ran);
        Tag::new(self.builds).into_widget()
    }
}

#[test]
fn set_state_during_own_build_is_ignored_with_an_error() {
    let mut t = WidgetTester::new();
    let err = t.pump_widget(SelfSetter).unwrap_err();
    let element = super::find_one::<SelfSetter>(&t);
    assert_eq!(err, FrameError::Build(BuildError::SetStateDuringBuild(element)));
    assert_eq!(t.state::<SelfSetterState, _>(element, |s| s.builds), Some(1));
    assert!(!t.owner().is_dirty(element));
    // The owner stays usable, and the error does not repeat on a clean pump.
    assert!(t.pump().is_ok());
    assert_consistent(&t);
}

/// Builds child `Probe`s and marks a sibling dirty from build, which is
/// allowed (Flutter allows marking elements in the build scope).
struct Poker {
    target: StateHandle<ProbeState>,
}

impl crate::StatelessWidget for Poker {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        self.target.set_state(cx, |s| s.count += 1);
        SizedBox::shrink().into_widget()
    }
}

#[test]
fn set_state_on_another_element_during_build_schedules_it() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([Probe::new("p", &log).into_widget()]))
        .unwrap();
    let probe = super::find_one::<Probe>(&t);
    take(&log);
    let handle = StateHandle::<ProbeState>::new(probe);
    // Same Probe widget instance would short circuit, so give a new one.
    t.pump_widget(List::of([
        Probe::new("p", &log).into_widget(),
        Poker { target: handle }.into_widget(),
    ]))
    .unwrap();
    // The probe is updated by the list, then marked dirty by the poker
    // (built after it), so the same build scope rebuilds it again.
    assert_eq!(t.state::<ProbeState, _>(probe, |s| s.count), Some(1));
    let entries = take(&log);
    assert_eq!(entries, ["p:did_update_widget", "p:build", "p:build"]);
    assert_eq!(count(&entries, "p:build"), 2);
    assert!(!t.owner().is_dirty(probe));
    assert_consistent(&t);
}

#[test]
fn set_state_from_callback_needs_a_pump() {
    let mut t = WidgetTester::new();
    t.pump_widget(Counter).unwrap();
    let counter = super::find_one::<Counter>(&t);
    let builds = t.owner().build_count();
    t.tap_at(Offset::new(1.0, 1.0));
    assert_eq!(t.owner().build_count(), builds);
    assert_eq!(t.state::<CounterState, _>(counter, |s| s.count), Some(1));
    t.pump().unwrap();
    assert_eq!(t.owner().build_count(), builds + 1);
}

#[test]
fn stateful_builder_holds_its_value() {
    let mut t = WidgetTester::new();
    t.set_constraints(molt_core::BoxConstraints::loose(Size::new(800.0, 600.0)));
    let widget = StatefulBuilder::new(1.0_f64, |_cx, value, handle| {
        GestureDetector::new()
            .on_tap(move |ecx| {
                handle.set_state(ecx, |s| s.value *= 2.0);
            })
            .child(SizedBox::new(*value, *value))
            .behavior(crate::HitTestBehavior::Opaque)
            .into_widget()
    });
    assert_eq!(t.pump_widget(widget).unwrap().size, Size::new(1.0, 1.0));
    t.tap_at(Offset::new(0.5, 0.5));
    assert_eq!(t.pump().unwrap().size, Size::new(2.0, 2.0));
    t.tap_at(Offset::new(0.5, 0.5));
    assert_eq!(t.pump().unwrap().size, Size::new(4.0, 4.0));
}

/// A tappable node of fixed width that logs its builds and builds a fresh
/// logging child each time.
fn tappable(name: &'static str, child: &'static str, log: &super::Log) -> Widget {
    let log = log.clone();
    StatefulBuilder::new(0_u32, move |_cx, _v, handle| {
        super::push(&log, format!("{name}:build"));
        GestureDetector::new()
            .on_tap(move |ecx| {
                handle.set_state(ecx, |s| s.value += 1);
            })
            .behavior(crate::HitTestBehavior::Opaque)
            .child(SizedBox::new(50.0, 50.0).child(Named::new(child, &log)))
            .into_widget()
    })
    .into_widget()
}

#[test]
fn tap_rebuilds_only_the_tapped_subtree() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Named::new("root", &log).child(crate::Row::new([
        tappable("a", "a_child", &log),
        tappable("b", "b_child", &log),
    ])))
    .unwrap();
    take(&log);
    let builds = t.owner().build_count();
    // The row lays the two 50 px boxes side by side, centered vertically
    // on the 600 px surface; tap the second.
    assert_eq!(t.tap_at(Offset::new(75.0, 300.0)), 1);
    t.pump().unwrap();
    assert_eq!(take(&log), ["b:build", "b_child:build"]);
    assert_eq!(t.owner().build_count(), builds + 2);
    let nodes = t.find_by_type::<StatefulBuilder<u32>>();
    assert_eq!(
        t.state::<StatefulBuilderState<u32>, _>(nodes[0], |s| s.value),
        Some(0)
    );
    assert_eq!(
        t.state::<StatefulBuilderState<u32>, _>(nodes[1], |s| s.value),
        Some(1)
    );
    assert_consistent(&t);
}

/// Marks its parent dirty from its own build, once.
struct MarkParent {
    parent: StateHandle<StatefulBuilderState<u32>>,
}

impl crate::StatelessWidget for MarkParent {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let value = self.parent.read(cx, |s| s.value);
        if value == Some(0) {
            self.parent.set_state(cx, |s| s.value = 1);
        }
        SizedBox::shrink().into_widget()
    }
}

#[test]
fn marking_an_ancestor_during_build_rebuilds_it_in_the_same_scope() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let builder_log = log.clone();
    t.pump_widget(StatefulBuilder::new(0_u32, move |cx, value, _h| {
        super::push(&builder_log, format!("parent:build:{value}"));
        let parent = cx.handle::<StatefulBuilderState<u32>>();
        MarkParent { parent }.into_widget()
    }))
    .unwrap();
    // The child bumped the parent during the first build; the parent ran
    // again in the same scope and nothing is left dirty.
    assert_eq!(take(&log), ["parent:build:0", "parent:build:1"]);
    let parent = super::find_one::<StatefulBuilder<u32>>(&t);
    assert!(!t.owner().is_dirty(parent));
    assert_consistent(&t);
}

#[test]
fn dirty_element_removed_by_its_parent_is_not_rebuilt() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let child_log = log.clone();
    t.pump_widget(StatefulBuilder::new(true, move |_cx, &show, _h| {
        if show {
            Probe::new("child", &child_log).into_widget()
        } else {
            Tag::new(1).into_widget()
        }
    }))
    .unwrap();
    take(&log);
    let parent = super::find_one::<StatefulBuilder<bool>>(&t);
    let child = super::find_one::<Probe>(&t);
    // Mark the child first, then the parent, which drops the child.
    StateHandle::<ProbeState>::new(child).set_state(t.owner_mut(), |s| s.count += 1);
    StateHandle::<StatefulBuilderState<bool>>::new(parent).set_state(t.owner_mut(), |s| s.value = false);
    t.pump().unwrap();
    assert_eq!(take(&log), ["child:deactivate", "child:dispose"]);
    assert!(!t.owner().contains(child));
    assert_consistent(&t);
}

#[test]
fn state_handles_hash_by_element_and_build_cx_reads_the_owner() {
    use crate::{BuildCx, IntoWidget, State, StateHandle, StatefulWidget, Widget};
    use std::collections::HashSet;

    struct Reader;
    struct ReaderState(Option<usize>);
    impl StatefulWidget for Reader {
        type State = ReaderState;
        fn create_state(&self) -> ReaderState {
            ReaderState(None)
        }
    }
    impl State<Reader> for ReaderState {
        fn build(&mut self, _w: &Reader, cx: &mut BuildCx<'_>) -> Widget {
            let element = cx.element();
            self.0 = cx.owner().depth(element);
            crate::SizedBox::shrink().into_widget()
        }
    }

    let mut t = crate::testing::WidgetTester::new();
    t.pump_widget(crate::Center::new().child(Reader)).unwrap();
    let e = super::find_one::<Reader>(&t);
    assert_eq!(
        t.state::<ReaderState, _>(e, |s| s.0).flatten(),
        t.owner().depth(e)
    );
    let mut set = HashSet::new();
    set.insert(StateHandle::<ReaderState>::new(e));
    assert!(set.contains(&StateHandle::<ReaderState>::new(e)));
    assert!(!set.insert(StateHandle::<ReaderState>::new(e)));
}
