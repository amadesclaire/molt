//! Global keys: lookup, reparenting, duplicates.

use super::{List, Named, Probe, ProbeState, Tag, assert_consistent, count, new_log, render_tags, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, BuildError, ColoredBox, FrameError, GlobalKey, InheritedWidget, IntoWidget, Padding, SizedBox,
    StateHandle, StatefulBuilder, StatefulBuilderState, StatelessWidget, Widget,
};

#[test]
fn lookups_find_element_and_render_object() {
    let log = new_log();
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([
        Tag::new(1).into_widget(),
        Probe::new("p", &log).child(Tag::new(2)).with_key(key),
    ]))
    .unwrap();
    let probe = super::find_one::<Probe>(&t);
    assert_eq!(t.owner().element_for(&key), Some(probe));
    let tag2 = t.find_by_type::<Tag>()[1];
    assert_eq!(t.owner().render_object_for(&key), t.render_id(tag2));
    assert_eq!(t.find_by_key(&key.into()), [probe]);
    // Gone after removal.
    t.pump_widget(List::of([])).unwrap();
    assert_eq!(t.owner().element_for(&key), None);
    assert_eq!(t.owner().render_object_for(&key), None);
}

#[test]
fn moving_between_parents_keeps_state_and_render_object() {
    let log = new_log();
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let keyed = || Probe::new("p", &log).child(Tag::new(7)).with_key(key);
    t.pump_widget(List::of([
        Padding::new(molt_core::EdgeInsets::all(1.0))
            .child(keyed())
            .into_widget(),
        Tag::new(1).into_widget(),
    ]))
    .unwrap();
    let probe = t.owner().element_for(&key).unwrap();
    let render = t.owner().render_object_for(&key).unwrap();
    StateHandle::<ProbeState>::new(probe).set_state(t.owner_mut(), |s| s.count = 99);
    t.pump().unwrap();
    take(&log);

    // Move it from under the Padding to under a new ColoredBox, at the other
    // end of the list.
    t.pump_widget(List::of([
        Tag::new(1).into_widget(),
        ColoredBox::new(molt_core::Color::BLUE)
            .child(keyed())
            .into_widget(),
    ]))
    .unwrap();
    assert_eq!(t.owner().element_for(&key), Some(probe));
    assert_eq!(t.owner().render_object_for(&key), Some(render));
    assert_eq!(t.state::<ProbeState, _>(probe, |s| s.count), Some(99));
    let entries = take(&log);
    assert_eq!(count(&entries, ":create_state"), 0);
    assert_eq!(count(&entries, ":init_state"), 0);
    assert_eq!(count(&entries, ":dispose"), 0);
    assert_eq!(entries[..2], ["p:deactivate", "p:activate"]);
    assert!(entries.contains(&"p:did_update_widget".to_string()));
    // The render object now sits under the ColoredBox's render object.
    let colored = super::find_one::<ColoredBox>(&t);
    let tree = t.owner().render_tree();
    assert_eq!(tree.parent(render), t.render_id(colored));
    assert_eq!(t.owner().parent(probe), Some(colored));
    assert_eq!(t.owner().depth(probe), Some(2));
    assert_eq!(t.owner().elements_len(), 5);
    assert_eq!(t.owner().render_tree().len(), 4);
    assert_consistent(&t);
}

#[test]
fn moving_within_one_parent_uses_the_key_map() {
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([Tag::new(5).with_key(key), Tag::new(6).into_widget()]))
        .unwrap();
    let render = t.owner().render_object_for(&key).unwrap();
    t.pump_widget(List::of([Tag::new(6).into_widget(), Tag::new(5).with_key(key)]))
        .unwrap();
    assert_eq!(t.owner().render_object_for(&key), Some(render));
    let list = super::find_one::<List>(&t);
    assert_eq!(
        render_tags(t.owner().render_tree(), t.render_id(list).unwrap()),
        [6, 5]
    );
    assert_consistent(&t);
}

#[test]
fn moving_deeper_and_shallower_updates_depth() {
    let key = GlobalKey::new();
    let log = new_log();
    let mut t = WidgetTester::new();
    let leaf = || Named::new("leaf", &log).child(Tag::new(1)).with_key(key);
    t.pump_widget(List::of([leaf()])).unwrap();
    let element = t.owner().element_for(&key).unwrap();
    assert_eq!(t.owner().depth(element), Some(1));
    let nested = Padding::new(molt_core::EdgeInsets::ZERO).child(
        Padding::new(molt_core::EdgeInsets::ZERO)
            .child(Padding::new(molt_core::EdgeInsets::ZERO).child(leaf())),
    );
    t.pump_widget(List::of([nested.into_widget()])).unwrap();
    assert_eq!(t.owner().element_for(&key), Some(element));
    assert_eq!(t.owner().depth(element), Some(4));
    t.pump_widget(List::of([leaf()])).unwrap();
    assert_eq!(t.owner().element_for(&key), Some(element));
    assert_eq!(t.owner().depth(element), Some(1));
    assert_consistent(&t);
}

#[test]
fn duplicate_global_keys_are_reported() {
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let result = t.pump_widget(List::of([Tag::new(1).with_key(key), Tag::new(2).with_key(key)]));
    // Siblings with equal keys are caught by the sibling key check first.
    assert_eq!(
        result.unwrap_err(),
        FrameError::Build(BuildError::DuplicateKey(key.into()))
    );
    assert_consistent(&t);
    // The first one keeps the registration.
    let first = t.find_by_type::<Tag>()[0];
    assert_eq!(t.owner().element_for(&key), Some(first));

    // Across different parents too.
    let result = t.pump_widget(List::of([
        Padding::new(molt_core::EdgeInsets::ZERO)
            .child(Tag::new(1).with_key(key))
            .into_widget(),
        ColoredBox::new(molt_core::Color::RED)
            .child(Tag::new(2).with_key(key))
            .into_widget(),
    ]));
    assert_eq!(
        result.unwrap_err(),
        FrameError::Build(BuildError::DuplicateGlobalKey(key))
    );
    assert_consistent(&t);

    // Fixing the tree recovers fully.
    t.pump_widget(List::of([Tag::new(1).with_key(key)])).unwrap();
    assert_eq!(t.owner().elements_len(), 2);
    assert_eq!(t.owner().render_tree().len(), 2);
    assert!(t.owner().element_for(&key).is_some());
    assert_consistent(&t);
}

#[test]
fn duplicate_global_keys_of_different_types_are_reported() {
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let result = t.pump_widget(List::of([
        Tag::new(1).with_key(key),
        SizedBox::shrink().with_key(key),
    ]));
    assert!(result.is_err());
    assert_consistent(&t);
}

/// Reports the inherited value it sees.
struct Value(u32, Widget);

impl InheritedWidget for Value {
    fn child(&self) -> &Widget {
        &self.1
    }
    fn update_should_notify(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

struct ValueReader(super::Log);

impl StatelessWidget for ValueReader {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let v = cx.depend_on::<Value>().map(|v| v.0);
        super::push(&self.0, format!("read:{v:?}"));
        SizedBox::shrink().into_widget()
    }
}

#[test]
fn reparenting_re_resolves_inherited_dependencies() {
    let key = GlobalKey::new();
    let log = new_log();
    let mut t = WidgetTester::new();
    let reader = || ValueReader(log.clone()).with_key(key);
    t.pump_widget(List::of([
        Value(1, List::of([reader()]).into_widget()).into_widget(),
        Value(2, List::of([]).into_widget()).into_widget(),
    ]))
    .unwrap();
    assert_eq!(take(&log), ["read:Some(1)"]);
    let element = t.owner().element_for(&key).unwrap();
    t.pump_widget(List::of([
        Value(1, List::of([]).into_widget()).into_widget(),
        Value(2, List::of([reader()]).into_widget()).into_widget(),
    ]))
    .unwrap();
    assert_eq!(t.owner().element_for(&key), Some(element));
    let entries = take(&log);
    assert_eq!(entries.last().map(String::as_str), Some("read:Some(2)"));
    // Now registered with the second Value only.
    let values = t.find_by_type::<Value>();
    let deps = |e| match &t.owner().elements.get(e).unwrap().kind {
        crate::element::ElementKind::Inherited { dependents } => dependents.clone(),
        _ => unreachable!(),
    };
    assert!(deps(values[0]).is_empty());
    assert_eq!(deps(values[1]).into_iter().collect::<Vec<_>>(), [element]);
    assert_consistent(&t);
}

#[test]
fn stealing_from_a_sibling_that_is_updated_later() {
    // Both wrappers update in place (same type, top of the list), the first
    // one first. It inflates the keyed widget while the element still sits
    // active under the second wrapper, so the element is taken from there
    // (Flutter's _retakeInactiveElement on an active element). When the
    // second wrapper updates, the stolen child is no longer its own.
    let log = new_log();
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let keyed = || Probe::new("p", &log).child(Tag::new(3)).with_key(key);
    let wrapper = |child: Option<Widget>| {
        let mut w = ColoredBox::new(molt_core::Color::RED);
        w.child = child;
        w.into_widget()
    };
    t.pump_widget(List::of([wrapper(None), wrapper(Some(keyed()))]))
        .unwrap();
    let probe = t.owner().element_for(&key).unwrap();
    let render = t.owner().render_object_for(&key).unwrap();
    StateHandle::<ProbeState>::new(probe).set_state(t.owner_mut(), |s| s.count = 5);
    t.pump().unwrap();
    take(&log);

    t.pump_widget(List::of([wrapper(Some(keyed())), wrapper(None)]))
        .unwrap();
    assert_eq!(t.owner().element_for(&key), Some(probe));
    assert_eq!(t.owner().render_object_for(&key), Some(render));
    assert_eq!(t.state::<ProbeState, _>(probe, |s| s.count), Some(5));
    let wrappers = t.find_by_type::<ColoredBox>();
    assert_eq!(t.owner().parent(probe), Some(wrappers[0]));
    assert_eq!(t.owner().children(wrappers[1]), []);
    let entries = take(&log);
    assert_eq!(count(&entries, ":dispose"), 0);
    assert_eq!(count(&entries, ":create_state"), 0);
    assert_eq!(entries[..2], ["p:deactivate", "p:activate"]);
    assert_consistent(&t);
}

#[test]
fn moving_between_components_and_claiming_twice() {
    // Two stateful components hand a keyed child over in one frame (a clean
    // move), then both claim it in one frame (a reported duplicate). The
    // first claimant steals the element from the second while it is still
    // active there, so the second one finds it claimed.
    let log = new_log();
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let holder = StatefulBuilder::new(true, {
        let log = log.clone();
        move |_cx, &hold, _h| {
            if hold {
                Probe::new("p", &log).child(Tag::new(1)).with_key(key)
            } else {
                Tag::new(2).into_widget()
            }
        }
    });
    let taker = StatefulBuilder::new(false, {
        let log = log.clone();
        move |_cx, &take_it, _h| {
            if take_it {
                Probe::new("p", &log).child(Tag::new(1)).with_key(key)
            } else {
                Tag::new(3).into_widget()
            }
        }
    });
    t.pump_widget(List::of([holder.into_widget(), taker.into_widget()]))
        .unwrap();
    let probe = t.owner().element_for(&key).unwrap();
    let builders = t.find_by_type::<StatefulBuilder<bool>>();
    // Release first, then take, in one frame: a clean move.
    StateHandle::<StatefulBuilderState<bool>>::new(builders[0]).set_state(t.owner_mut(), |s| s.value = false);
    StateHandle::<StatefulBuilderState<bool>>::new(builders[1]).set_state(t.owner_mut(), |s| s.value = true);
    t.pump().unwrap();
    assert_eq!(t.owner().element_for(&key), Some(probe));
    assert_eq!(t.owner().parent(probe), Some(builders[1]));
    assert_consistent(&t);
    // Both claim it in one frame: a duplicate, reported, and the tree stays
    // consistent.
    StateHandle::<StatefulBuilderState<bool>>::new(builders[0]).set_state(t.owner_mut(), |s| s.value = true);
    StateHandle::<StatefulBuilderState<bool>>::new(builders[1]).set_state(t.owner_mut(), |s| s.value = false);
    StateHandle::<StatefulBuilderState<bool>>::new(builders[1]).set_state(t.owner_mut(), |s| s.value = true);
    let frame = t.pump();
    assert_eq!(
        frame.unwrap_err(),
        FrameError::Build(BuildError::DuplicateGlobalKey(key))
    );
    assert_consistent(&t);
}
