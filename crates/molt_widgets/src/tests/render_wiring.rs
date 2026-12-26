//! Render tree wiring through component elements, render object
//! replacement, `UpdateKind`, and parent data.

use std::sync::Arc;

use molt_core::Size;
use molt_render::{FlexParentData, StackParentData};

use super::{List, Named, Other, Tag, TagBox, assert_consistent, new_log, render_tags};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, ColoredBox, Expanded, Flexible, GlobalKey, IntoWidget, Key, Positioned, Row, SizedBox, Stack,
    State, StateHandle, StatefulBuilder, StatefulBuilderState, StatefulWidget, StatelessWidget, Widget,
};

/// A stateless component wrapping a tag.
#[derive(Clone)]
struct Wrapped(u32);

impl StatelessWidget for Wrapped {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        Tag::new(self.0).into_widget()
    }
}

/// Two levels of components around a tag.
#[derive(Clone)]
struct DoubleWrapped(u32);

impl StatelessWidget for DoubleWrapped {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        Wrapped(self.0).into_widget()
    }
}

fn list_tags(t: &WidgetTester) -> Vec<u32> {
    let list = super::find_one::<List>(t);
    render_tags(t.owner().render_tree(), t.render_id(list).unwrap())
}

#[test]
fn components_are_transparent_to_the_render_tree() {
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([
        Tag::new(1).into_widget(),
        Wrapped(2).into_widget(),
        DoubleWrapped(3).into_widget(),
        Tag::new(4).into_widget(),
    ]))
    .unwrap();
    assert_eq!(list_tags(&t), [1, 2, 3, 4]);
    assert_consistent(&t);
}

#[test]
fn insert_remove_and_move_across_component_boundaries() {
    let mut t = WidgetTester::new();
    let w = |items: &[(u32, u8)]| {
        List::of(items.iter().map(|&(id, kind)| {
            let widget = match kind {
                0 => Tag::new(id).into_widget(),
                1 => Wrapped(id).into_widget(),
                _ => DoubleWrapped(id).into_widget(),
            };
            widget.with_key(Key::value(id))
        }))
    };
    let steps: &[&[(u32, u8)]] = &[
        &[(1, 0), (2, 1), (3, 2)],
        &[(0, 2), (1, 0), (2, 1), (3, 2)],
        &[(0, 2), (2, 1), (3, 2)],
        &[(3, 2), (0, 2), (2, 1)],
        &[(2, 1), (5, 1), (3, 2), (6, 0), (0, 2)],
        &[(6, 0), (5, 1)],
        &[],
        &[(9, 2)],
    ];
    for step in steps {
        t.pump_widget(w(step)).unwrap();
        let expected: Vec<u32> = step.iter().map(|&(id, _)| id).collect();
        assert_eq!(list_tags(&t), expected);
        assert_consistent(&t);
    }
}

/// Switches its built render widget type when told to.
struct Switcher;
struct SwitcherState {
    other: bool,
}

impl StatefulWidget for Switcher {
    type State = SwitcherState;
    fn create_state(&self) -> SwitcherState {
        SwitcherState { other: false }
    }
}

impl State<Switcher> for SwitcherState {
    fn build(&mut self, _widget: &Switcher, _cx: &mut BuildCx<'_>) -> Widget {
        if self.other {
            Other(2).into_widget()
        } else {
            Wrapped(2).into_widget()
        }
    }
}

#[test]
fn replaced_render_object_keeps_its_position() {
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([
        Tag::new(1).into_widget(),
        Switcher.into_widget(),
        Tag::new(3).into_widget(),
    ]))
    .unwrap();
    assert_eq!(list_tags(&t), [1, 2, 3]);
    let switcher = super::find_one::<Switcher>(&t);
    let before = t.render_id(switcher).unwrap();
    let handle = StateHandle::<SwitcherState>::new(switcher);
    handle.set_state(t.owner_mut(), |s| s.other = true);
    t.pump().unwrap();
    assert_eq!(list_tags(&t), [1, 1002, 3]);
    let after = t.render_id(switcher).unwrap();
    assert_ne!(before, after);
    assert!(!t.owner().render_tree().contains(before));
    handle.set_state(t.owner_mut(), |s| s.other = false);
    t.pump().unwrap();
    assert_eq!(list_tags(&t), [1, 2, 3]);
    assert_eq!(t.owner().render_tree().len(), 4);
    assert_consistent(&t);
}

#[test]
fn replaced_first_child_goes_first() {
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([Switcher.into_widget(), Tag::new(3).into_widget()]))
        .unwrap();
    let switcher = super::find_one::<Switcher>(&t);
    StateHandle::<SwitcherState>::new(switcher).set_state(t.owner_mut(), |s| s.other = true);
    t.pump().unwrap();
    assert_eq!(list_tags(&t), [1002, 3]);
    assert_consistent(&t);
}

#[test]
fn root_render_object_follows_root_replacement() {
    let mut t = WidgetTester::new();
    t.pump_widget(Wrapped(1)).unwrap();
    let first = t.owner().render_tree().root().unwrap();
    t.pump_widget(Other(5)).unwrap();
    let second = t.owner().render_tree().root().unwrap();
    assert_ne!(first, second);
    assert_eq!(
        t.owner()
            .render_tree()
            .object::<super::OtherBox>(second)
            .map(|o| o.tag),
        Some(5)
    );
    assert_eq!(t.owner().render_tree().len(), 1);
    assert_consistent(&t);
}

#[test]
fn update_kind_controls_dirty_flags() {
    let mut t = WidgetTester::new();
    let tag = |id: u32, size: f64| {
        StatefulBuilder::new((id, size), |_cx, &(id, size), _h| {
            List::of([Tag {
                tag: id,
                size: Size::new(size, size),
            }
            .into_widget()])
            .into_widget()
        })
    };
    let first = t.pump_widget(tag(1, 10.0)).unwrap();
    let builder = super::find_one::<StatefulBuilder<(u32, f64)>>(&t);
    let handle = StateHandle::<StatefulBuilderState<(u32, f64)>>::new(builder);
    let leaf = super::find_one::<Tag>(&t);
    let leaf_render = t.render_id(leaf).unwrap();

    // Rebuild with equal values: nothing gets dirty, the list is reused.
    handle.set_state(t.owner_mut(), |_| {});
    t.owner_mut().build_scope().unwrap();
    assert!(!t.owner().render_tree().needs_layout(leaf_render));
    assert!(!t.owner().render_tree().needs_paint(leaf_render));
    let second = t.pump().unwrap();
    assert!(Arc::ptr_eq(&first.display_list, &second.display_list));

    // A paint-only property.
    handle.set_state(t.owner_mut(), |s| s.value.0 = 2);
    t.owner_mut().build_scope().unwrap();
    assert!(!t.owner().render_tree().needs_layout(leaf_render));
    assert!(t.owner().render_tree().needs_paint(leaf_render));
    let third = t.pump().unwrap();
    assert!(!Arc::ptr_eq(&second.display_list, &third.display_list));
    assert_eq!(
        t.owner()
            .render_tree()
            .object::<TagBox>(leaf_render)
            .map(|r| r.tag),
        Some(2)
    );

    // A layout property.
    handle.set_state(t.owner_mut(), |s| s.value.1 = 20.0);
    t.owner_mut().build_scope().unwrap();
    assert!(t.owner().render_tree().needs_layout(leaf_render));
    t.pump().unwrap();
    assert_eq!(t.size(leaf), Some(Size::new(20.0, 20.0)));
    assert_eq!(t.render_id(leaf), Some(leaf_render));
}

#[test]
fn parent_data_is_applied_through_components() {
    let mut t = WidgetTester::new();
    t.pump_widget(Row::new([
        SizedBox::new(10.0, 10.0).into_widget(),
        Expanded::new(Named::new("n", &new_log()).child(ColoredBox::new(molt_core::Color::RED)))
            .flex(2.0)
            .into_widget(),
    ]))
    .unwrap();
    let colored = super::find_one::<ColoredBox>(&t);
    let id = t.render_id(colored).unwrap();
    let tree = t.owner().render_tree();
    assert_eq!(
        tree.parent_data::<FlexParentData>(id),
        Some(&FlexParentData::tight(2.0))
    );
    // The expanded child fills the rest of the row.
    assert_eq!(t.size(colored).map(|s| s.width), Some(790.0));
    let sized = super::find_one::<SizedBox>(&t);
    assert_eq!(
        tree.parent_data::<FlexParentData>(t.render_id(sized).unwrap()),
        None
    );
    assert_consistent(&t);
}

#[test]
fn parent_data_updates_without_spurious_relayout() {
    let mut t = WidgetTester::new();
    let row = |flex: f64| {
        Row::new([
            Flexible::new(SizedBox::new(10.0, 10.0)).flex(flex).into_widget(),
            SizedBox::new(5.0, 5.0).into_widget(),
        ])
    };
    t.pump_widget(row(1.0)).unwrap();
    let sized = t.find_by_type::<SizedBox>()[0];
    let id = t.render_id(sized).unwrap();
    let parent = t.owner().render_tree().parent(id).unwrap();
    // Same data: no relayout of the flex.
    t.owner_mut().set_root(row(1.0)).unwrap();
    assert!(!t.owner().render_tree().needs_layout(parent));
    t.pump().unwrap();
    // New data: the flex relayouts.
    t.owner_mut().set_root(row(3.0)).unwrap();
    assert!(t.owner().render_tree().needs_layout(parent));
    assert_eq!(
        t.owner().render_tree().parent_data::<FlexParentData>(id),
        Some(&FlexParentData::loose(3.0))
    );
    t.pump().unwrap();
}

#[test]
fn parent_data_is_cleared_when_a_moved_child_loses_its_parent_data_widget() {
    let mut t = WidgetTester::new();
    let key = GlobalKey::new();
    let leaf = || ColoredBox::new(molt_core::Color::RED).with_key(key);
    t.pump_widget(Stack::new([Positioned::new(leaf())
        .left(5.0)
        .top(6.0)
        .into_widget()]))
        .unwrap();
    let id = t.owner().render_object_for(&key).unwrap();
    assert_eq!(
        t.owner()
            .render_tree()
            .parent_data::<StackParentData>(id)
            .map(|d| (d.left, d.top)),
        Some((Some(5.0), Some(6.0)))
    );
    assert_eq!(
        t.rect(t.owner().element_for(&key).unwrap())
            .map(|r| (r.left, r.top)),
        Some((5.0, 6.0))
    );
    // Same stack, child no longer wrapped: the global key moves it and the
    // positioning is cleared from the same render node.
    t.pump_widget(Stack::new([leaf()])).unwrap();
    assert_eq!(t.owner().render_object_for(&key), Some(id));
    assert_eq!(t.owner().render_tree().parent_data::<StackParentData>(id), None);
    assert_consistent(&t);
}

#[test]
fn multiple_parent_data_widgets_are_reported() {
    let mut t = WidgetTester::new();
    let result = t.pump_widget(Row::new([
        Expanded::new(Flexible::new(SizedBox::shrink())).into_widget()
    ]));
    assert!(matches!(
        result,
        Err(crate::FrameError::Build(crate::BuildError::MultipleParentData(_)))
    ));
    // The nearest one wins.
    let sized = super::find_one::<SizedBox>(&t);
    let id = t.render_id(sized).unwrap();
    assert_eq!(
        t.owner().render_tree().parent_data::<FlexParentData>(id),
        Some(&FlexParentData::loose(1.0))
    );
}
