//! `AnimatedList` and `SliverAnimatedList`: insert and remove sequencing,
//! index mapping while removed items leave, element identity, handles.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::testing::WidgetTester;
use crate::{
    AnimatedList, BuildCx, CustomScrollView, GlobalKey, IntoWidget, Key, SizedBox, SliverAnimatedList,
    SliverAnimatedListState, StateHandle, Widget,
};

type Data = Rc<RefCell<Vec<&'static str>>>;

fn item(name: &'static str, value: f64) -> Widget {
    SizedBox::from_options(None, Some(50.0 * value))
        .into_widget()
        .with_key(Key::value(name))
}

fn builder(data: &Data) -> impl Fn(&mut BuildCx<'_>, usize, f64) -> Widget + 'static {
    let data = data.clone();
    move |_, index, value| item(data.borrow()[index], value)
}

fn top(t: &WidgetTester, name: &'static str) -> Option<f64> {
    let found = t.find_by_key(&Key::value(name));
    found.first().and_then(|&e| t.global_rect(e)).map(|r| r.top)
}

fn height(t: &WidgetTester, name: &'static str) -> Option<f64> {
    let found = t.find_by_key(&Key::value(name));
    found.first().and_then(|&e| t.size(e)).map(|s| s.height)
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

fn setup(names: &[&'static str]) -> (WidgetTester, Data, StateHandle<SliverAnimatedListState>) {
    let data: Data = Rc::new(RefCell::new(names.to_vec()));
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let sliver = SliverAnimatedList::new(names.len(), builder(&data))
        .into_widget()
        .with_key(key);
    t.pump_widget(CustomScrollView::new(vec![sliver])).unwrap();
    let handle = SliverAnimatedListState::handle_of(t.owner(), &key).unwrap();
    (t, data, handle)
}

#[test]
fn insert_animates_in_and_keeps_elements() {
    let (mut t, data, handle) = setup(&["a", "b"]);
    assert!(close(top(&t, "b"), 50.0));
    let b_before = t.find_by_key(&Key::value("b"))[0];

    data.borrow_mut().insert(0, "new");
    assert!(handle.insert_item(t.owner_mut(), 0, None));
    t.pump().unwrap();
    assert!(close(height(&t, "new"), 0.0));
    assert!(close(top(&t, "a"), 0.0));
    t.pump_duration(Duration::from_millis(150)).unwrap();
    assert!(close(height(&t, "new"), 25.0), "{:?}", height(&t, "new"));
    assert!(close(top(&t, "a"), 25.0));
    t.pump_and_settle().unwrap();
    assert!(close(height(&t, "new"), 50.0));
    assert!(close(top(&t, "b"), 100.0));
    // The keyed entry kept b's element through the shift.
    assert_eq!(t.find_by_key(&Key::value("b"))[0], b_before);
    assert_eq!(handle.item_count(t.owner()), Some(3));

    // Out of range does nothing.
    assert!(!handle.insert_item(t.owner_mut(), 9, None));
}

#[test]
fn remove_keeps_the_place_until_it_leaves() {
    let (mut t, data, handle) = setup(&["a", "b", "c"]);
    let removed = data.borrow_mut().remove(1);
    assert_eq!(removed, "b");
    assert!(handle.remove_item(
        t.owner_mut(),
        1,
        move |_, value| item("b-gone", value),
        Some(Duration::from_millis(200)),
    ));
    assert_eq!(handle.item_count(t.owner()), Some(2));
    assert_eq!(handle.entry_count(t.owner()), Some(3));
    t.pump().unwrap();
    assert!(close(height(&t, "b-gone"), 50.0));
    assert!(top(&t, "b").is_none());
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert!(close(height(&t, "b-gone"), 25.0));
    assert!(close(top(&t, "c"), 75.0));

    // Index 1 is now c, even while b leaves before it.
    let gone = data.borrow_mut().remove(1);
    assert_eq!(gone, "c");
    assert!(handle.remove_item(t.owner_mut(), 1, move |_, value| item("c-gone", value), None));
    t.pump().unwrap();
    assert!(close(top(&t, "c-gone"), 75.0));

    // At 200 ms b is at 0 but, as in Flutter, done only past its duration.
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert!(close(height(&t, "b-gone"), 0.0));
    t.pump_duration(Duration::from_millis(1)).unwrap();
    t.pump().unwrap();
    assert!(top(&t, "b-gone").is_none());
    assert_eq!(handle.entry_count(t.owner()), Some(2));
    assert!(close(top(&t, "c-gone"), 50.0));
    t.pump_and_settle().unwrap();
    assert!(top(&t, "c-gone").is_none());
    assert_eq!(handle.entry_count(t.owner()), Some(1));
    assert!(close(height(&t, "a"), 50.0));
}

#[test]
fn removing_an_entering_item_reverses_from_its_value() {
    let (mut t, data, handle) = setup(&["a"]);
    data.borrow_mut().push("z");
    assert!(handle.insert_item(t.owner_mut(), 1, None));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(150)).unwrap();
    assert!(close(height(&t, "z"), 25.0));
    data.borrow_mut().pop();
    assert!(handle.remove_item(t.owner_mut(), 1, move |_, value| item("z-gone", value), None));
    t.pump().unwrap();
    assert!(close(height(&t, "z-gone"), 25.0));
    t.pump_duration(Duration::from_millis(75)).unwrap();
    assert!(close(height(&t, "z-gone"), 12.5), "{:?}", height(&t, "z-gone"));
    t.pump_and_settle().unwrap();
    assert!(top(&t, "z-gone").is_none());
}

#[test]
fn insert_all_remove_all_and_animated_list_handles() {
    let data: Data = Rc::new(RefCell::new(vec!["a"]));
    let key = GlobalKey::new();
    let mut t = WidgetTester::new();
    let found: Rc<RefCell<Option<StateHandle<SliverAnimatedListState>>>> = Rc::default();
    let seen = found.clone();
    let names = data.clone();
    let list = AnimatedList::new(1, move |cx, index, value| {
        *seen.borrow_mut() = AnimatedList::of(cx);
        item(names.borrow()[index], value)
    });
    t.pump_widget(list.into_widget().with_key(key)).unwrap();
    let handle = AnimatedList::handle_of(t.owner(), &key).unwrap();
    assert_eq!(*found.borrow(), Some(handle));

    data.borrow_mut().extend(["b", "c"]);
    assert!(handle.insert_all_items(t.owner_mut(), 1, 2, None));
    t.pump_and_settle().unwrap();
    assert!(close(top(&t, "c"), 100.0));

    data.borrow_mut().clear();
    handle.remove_all_items(t.owner_mut(), |_, value| item("leaving", value), None);
    assert_eq!(handle.item_count(t.owner()), Some(0));
    t.pump().unwrap();
    assert_eq!(t.find_by_key(&Key::value("leaving")).len(), 3);
    t.pump_and_settle().unwrap();
    assert!(t.find_by_key(&Key::value("leaving")).is_empty());
    assert_eq!(handle.entry_count(t.owner()), Some(0));
}
