//! Keyed and unkeyed child reconciliation (`update_children`).

use std::collections::HashMap;

use molt_render::RenderId;

use super::{List, Tag, assert_consistent, render_tags};
use crate::testing::WidgetTester;
use crate::{BuildCx, BuildError, ElementId, FrameError, IntoWidget, Key, State, StatefulWidget, Widget};

/// A stateful list item. Its state remembers the id it was created with.
#[derive(Clone)]
struct Item {
    id: u32,
}

struct ItemState {
    created_as: u32,
}

impl StatefulWidget for Item {
    type State = ItemState;
    fn create_state(&self) -> ItemState {
        ItemState { created_as: self.id }
    }
}

impl State<Item> for ItemState {
    fn build(&mut self, widget: &Item, _cx: &mut BuildCx<'_>) -> Widget {
        Tag::new(widget.id).into_widget()
    }
}

fn keyed(ids: &[u32]) -> List {
    List::of(ids.iter().map(|&id| Item { id }.with_key(Key::value(id))))
}

fn unkeyed(ids: &[u32]) -> List {
    List::of(ids.iter().map(|&id| Item { id }.into_widget()))
}

struct Snapshot {
    elements: HashMap<u32, ElementId>,
    renders: HashMap<u32, RenderId>,
}

fn snapshot(t: &WidgetTester, ids: &[u32]) -> Snapshot {
    let mut elements = HashMap::new();
    let mut renders = HashMap::new();
    for &id in ids {
        let found = t.find_by_key(&Key::value(id));
        assert_eq!(found.len(), 1, "key {id} should match one element");
        elements.insert(id, found[0]);
        renders.insert(id, t.render_id(found[0]).unwrap());
    }
    Snapshot { elements, renders }
}

/// Checks render order, counts, and that each id's state was created for
/// that id.
fn check(t: &WidgetTester, ids: &[u32]) {
    let list = super::find_one::<List>(t);
    let list_render = t.render_id(list).unwrap();
    assert_eq!(render_tags(t.owner().render_tree(), list_render), ids);
    // One list element, plus an Item and a Tag element per id.
    assert_eq!(t.owner().elements_len(), 1 + 2 * ids.len());
    assert_eq!(t.owner().render_tree().len(), 1 + ids.len());
    for &id in ids {
        let element = t.find_by_key(&Key::value(id))[0];
        assert_eq!(t.state::<ItemState, _>(element, |s| s.created_as), Some(id));
    }
    assert_consistent(t);
}

fn assert_survivors(before: &Snapshot, after: &Snapshot) {
    for (id, element) in &after.elements {
        if let Some(old) = before.elements.get(id) {
            assert_eq!(old, element, "element for key {id} was recreated");
            assert_eq!(
                before.renders[id], after.renders[id],
                "render for key {id} was recreated"
            );
        }
    }
}

fn step(t: &mut WidgetTester, from: &[u32], to: &[u32]) {
    let before = snapshot(t, from);
    t.pump_widget(keyed(to)).unwrap();
    check(t, to);
    let after = snapshot(t, to);
    assert_survivors(&before, &after);
}

#[test]
fn reorder_keeps_identity() {
    let mut t = WidgetTester::new();
    t.pump_widget(keyed(&[1, 2, 3, 4, 5])).unwrap();
    check(&t, &[1, 2, 3, 4, 5]);
    step(&mut t, &[1, 2, 3, 4, 5], &[5, 4, 3, 2, 1]);
    step(&mut t, &[5, 4, 3, 2, 1], &[3, 5, 1, 4, 2]);
}

#[test]
fn insert_at_start_middle_and_end() {
    let mut t = WidgetTester::new();
    t.pump_widget(keyed(&[2, 4])).unwrap();
    step(&mut t, &[2, 4], &[1, 2, 4]);
    step(&mut t, &[1, 2, 4], &[1, 2, 3, 4]);
    step(&mut t, &[1, 2, 3, 4], &[1, 2, 3, 4, 5]);
    step(&mut t, &[1, 2, 3, 4, 5], &[0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn remove_from_start_middle_and_end() {
    let mut t = WidgetTester::new();
    t.pump_widget(keyed(&[1, 2, 3, 4, 5])).unwrap();
    step(&mut t, &[1, 2, 3, 4, 5], &[2, 3, 4, 5]);
    step(&mut t, &[2, 3, 4, 5], &[2, 4, 5]);
    step(&mut t, &[2, 4, 5], &[2, 4]);
    step(&mut t, &[2, 4], &[]);
    step(&mut t, &[], &[7]);
}

#[test]
fn swap_two() {
    let mut t = WidgetTester::new();
    t.pump_widget(keyed(&[1, 2, 3])).unwrap();
    step(&mut t, &[1, 2, 3], &[1, 3, 2]);
    step(&mut t, &[1, 3, 2], &[2, 3, 1]);
}

#[test]
fn unkeyed_children_match_by_position() {
    let mut t = WidgetTester::new();
    t.pump_widget(unkeyed(&[1, 2, 3])).unwrap();
    let items = t.find_by_type::<Item>();
    t.pump_widget(unkeyed(&[3, 1, 2])).unwrap();
    // Same elements, same positions: the states stay where they were and
    // the widgets moved through them.
    assert_eq!(t.find_by_type::<Item>(), items);
    let created: Vec<u32> = items
        .iter()
        .map(|&e| t.state::<ItemState, _>(e, |s| s.created_as).unwrap())
        .collect();
    assert_eq!(created, [1, 2, 3]);
    let list = super::find_one::<List>(&t);
    assert_eq!(
        render_tags(t.owner().render_tree(), t.render_id(list).unwrap()),
        [3, 1, 2]
    );
    // Shrinking drops the tail.
    t.pump_widget(unkeyed(&[9, 8])).unwrap();
    assert_eq!(t.find_by_type::<Item>(), items[..2]);
    assert_eq!(t.owner().elements_len(), 5);
    assert_consistent(&t);
}

#[test]
fn mixed_keyed_and_unkeyed() {
    let mut t = WidgetTester::new();
    let mixed = |order: &[(u32, bool)]| {
        List::of(order.iter().map(|&(id, k)| {
            let w = Item { id }.into_widget();
            if k { w.with_key(Key::value(id)) } else { w }
        }))
    };
    t.pump_widget(mixed(&[(1, false), (2, true), (3, false), (4, true)]))
        .unwrap();
    let k2 = t.find_by_key(&Key::value(2_u32))[0];
    let k4 = t.find_by_key(&Key::value(4_u32))[0];
    t.pump_widget(mixed(&[(4, true), (5, false), (2, true)])).unwrap();
    assert_eq!(t.find_by_key(&Key::value(2_u32)), [k2]);
    assert_eq!(t.find_by_key(&Key::value(4_u32)), [k4]);
    let list = super::find_one::<List>(&t);
    assert_eq!(
        render_tags(t.owner().render_tree(), t.render_id(list).unwrap()),
        [4, 5, 2]
    );
    assert_eq!(t.owner().elements_len(), 7);
    assert_consistent(&t);
}

#[test]
fn identical_children_are_not_rebuilt() {
    let mut t = WidgetTester::new();
    let a = Item { id: 1 }.with_key(Key::value(1));
    let b = Item { id: 2 }.with_key(Key::value(2));
    t.pump_widget(List::of([a.clone(), b.clone()])).unwrap();
    let builds = t.owner().build_count();
    t.pump_widget(List::of([b, a])).unwrap();
    assert_eq!(
        t.owner().build_count(),
        builds,
        "moved identical widgets must not rebuild"
    );
    let list = super::find_one::<List>(&t);
    assert_eq!(
        render_tags(t.owner().render_tree(), t.render_id(list).unwrap()),
        [2, 1]
    );
    assert_consistent(&t);
}

#[test]
fn duplicate_keys_are_reported() {
    let mut t = WidgetTester::new();
    let result = t.pump_widget(keyed(&[1, 1, 2]));
    assert_eq!(
        result.unwrap_err(),
        FrameError::Build(BuildError::DuplicateKey(Key::value(1_u32)))
    );
    // Still consistent, and the next frame is fine.
    assert_consistent(&t);
    t.pump_widget(keyed(&[2, 1])).unwrap();
    check(&t, &[2, 1]);
}

/// A tiny deterministic generator (64-bit LCG, high bits).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from(self.0 >> 33).unwrap()
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next()).unwrap() % n.max(1)
    }
}

#[test]
fn randomized_keyed_edits() {
    for seed in [1_u64, 7, 42, 2024] {
        let mut rng = Lcg(seed);
        let mut t = WidgetTester::new();
        let mut ids: Vec<u32> = (0..6).collect();
        let mut next_id = 100;
        t.pump_widget(keyed(&ids)).unwrap();
        for _ in 0..150 {
            let before_ids = ids.clone();
            match rng.below(7) {
                0 => {
                    let at = rng.below(ids.len() + 1);
                    ids.insert(at, next_id);
                    next_id += 1;
                }
                1 if !ids.is_empty() => {
                    let at = rng.below(ids.len());
                    ids.remove(at);
                }
                2 if ids.len() > 1 => {
                    let (a, b) = (rng.below(ids.len()), rng.below(ids.len()));
                    ids.swap(a, b);
                }
                3 if !ids.is_empty() => {
                    let from = rng.below(ids.len());
                    let id = ids.remove(from);
                    let to = rng.below(ids.len() + 1);
                    ids.insert(to, id);
                }
                4 => {
                    // Shuffle (Fisher-Yates).
                    for i in (1..ids.len()).rev() {
                        let j = rng.below(i + 1);
                        ids.swap(i, j);
                    }
                }
                5 => {
                    // Replace a random run with new ids.
                    if !ids.is_empty() {
                        let start = rng.below(ids.len());
                        let end = (start + rng.below(3) + 1).min(ids.len());
                        for slot in &mut ids[start..end] {
                            *slot = next_id;
                            next_id += 1;
                        }
                    }
                }
                _ => {
                    if ids.len() > 12 || rng.below(10) == 0 {
                        ids.clear();
                    } else {
                        ids.push(next_id);
                        next_id += 1;
                    }
                }
            }
            step(&mut t, &before_ids, &ids);
        }
    }
}
