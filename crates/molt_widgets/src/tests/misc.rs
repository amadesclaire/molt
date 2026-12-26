//! Root handling, frames, errors and leaks.

use std::sync::Arc;

use molt_core::{BoxConstraints, Offset, Size};

use super::{List, Named, Probe, Tag, assert_consistent, new_log, take};
use crate::testing::WidgetTester;
use crate::{
    BuildOwner, ColoredBox, IntoWidget, Key, SizedBox, StatelessWidget, ValueKey, Widget, WidgetKind,
};

#[test]
fn identical_root_twice_does_zero_builds() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let root = Probe::new("p", &log).child(Named::new("n", &log)).into_widget();
    t.pump_widget(root.clone()).unwrap();
    let builds = t.owner().build_count();
    let first = t.display_list().unwrap();
    take(&log);
    t.pump_widget(root.clone()).unwrap();
    t.pump_widget(root).unwrap();
    assert_eq!(t.owner().build_count(), builds);
    assert!(take(&log).is_empty());
    assert!(Arc::ptr_eq(&first, &t.display_list().unwrap()));
}

#[test]
fn root_replacement_by_type_and_key() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Probe::new("a", &log)).unwrap();
    let a = t.owner().root().unwrap();
    // Same type: updated in place.
    t.pump_widget(Probe::new("a", &log)).unwrap();
    assert_eq!(t.owner().root(), Some(a));
    // Different key: replaced.
    t.pump_widget(Probe::new("a", &log).with_key(Key::value(1)))
        .unwrap();
    let b = t.owner().root().unwrap();
    assert_ne!(a, b);
    assert!(!t.owner().contains(a));
    // Different type: replaced.
    t.pump_widget(Tag::new(1)).unwrap();
    assert_ne!(t.owner().root(), Some(b));
    let entries = take(&log);
    assert_eq!(entries.iter().filter(|e| e.ends_with(":dispose")).count(), 2);
    assert_consistent(&t);
}

#[test]
fn clearing_the_root_returns_to_empty() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(List::of([
        Probe::new("a", &log).child(Tag::new(1)).into_widget(),
        Tag::new(2).into_widget(),
    ]))
    .unwrap();
    t.owner_mut().clear_root().unwrap();
    assert_eq!(t.owner().elements_len(), 0);
    assert!(t.owner().render_tree().is_empty());
    assert_eq!(t.owner().root(), None);
    let frame = t.pump().unwrap();
    assert_eq!(frame.size, Size::ZERO);
    assert!(frame.display_list.is_empty());
    // And it can be used again.
    t.pump_widget(Tag::new(3)).unwrap();
    assert_consistent(&t);
}

#[test]
fn placeholder_returns_counts_to_baseline() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(SizedBox::shrink()).unwrap();
    let (elements, renders) = (t.owner().elements_len(), t.owner().render_tree().len());
    for round in 0..3_u32 {
        let big = List::of((0..10).map(|i| {
            Probe::new("p", &log)
                .child(List::of([
                    Tag::new(i).into_widget(),
                    Named::new("n", &log).into_widget(),
                ]))
                .with_key(Key::value(i + round))
        }));
        t.pump_widget(big).unwrap();
        assert!(t.owner().elements_len() > 40);
        t.pump_widget(SizedBox::shrink()).unwrap();
        assert_eq!(t.owner().elements_len(), elements);
        assert_eq!(t.owner().render_tree().len(), renders);
    }
    let entries = take(&log);
    let created = entries.iter().filter(|e| e.ends_with(":create_state")).count();
    let disposed = entries.iter().filter(|e| e.ends_with(":dispose")).count();
    assert_eq!(created, 30);
    assert_eq!(created, disposed);
}

#[test]
fn errors_leave_the_owner_usable() {
    let mut t = WidgetTester::new();
    assert!(
        t.pump_widget(List::of([
            Tag::new(1).with_key(Key::value(1)),
            Tag::new(2).with_key(Key::value(1))
        ]))
        .is_err()
    );
    assert_consistent(&t);
    // Errors do not leak into the next frame.
    assert!(t.pump().is_ok());
    assert!(t.pump_widget(Tag::new(1)).is_ok());
    assert!(t.owner_mut().take_errors().is_empty());
}

#[test]
fn constraints_change_relayouts_the_root() {
    let mut t = WidgetTester::with_size(Size::new(100.0, 50.0));
    let frame = t.pump_widget(ColoredBox::new(molt_core::Color::RED)).unwrap();
    assert_eq!(frame.size, Size::new(100.0, 50.0));
    t.set_constraints(BoxConstraints::tight(Size::new(30.0, 40.0)));
    let frame = t.pump().unwrap();
    assert_eq!(frame.size, Size::new(30.0, 40.0));
    // Unchanged frame: same display list.
    let again = t.pump().unwrap();
    assert!(Arc::ptr_eq(&frame.display_list, &again.display_list));
}

#[test]
fn hit_test_passthrough_and_rects() {
    let mut t = WidgetTester::with_constraints(BoxConstraints::loose(Size::new(800.0, 600.0)));
    t.pump_widget(
        crate::GestureDetector::new()
            .child(List::of([Tag::new(1).into_widget(), Tag::new(2).into_widget()]))
            .behavior(crate::HitTestBehavior::Opaque),
    )
    .unwrap();
    let tags = t.find_by_type::<Tag>();
    let second = t.rect(tags[1]).unwrap();
    assert_eq!(
        (second.left, second.top, second.width(), second.height()),
        (0.0, 10.0, 10.0, 10.0)
    );
    let root = t.owner().render_tree().root().unwrap();
    let result = t.owner().hit_test(Offset::new(5.0, 15.0));
    assert!(result.contains(root));
    assert_eq!(
        result,
        t.owner().render_tree().hit_test(root, Offset::new(5.0, 15.0))
    );
    assert!(t.owner().hit_test(Offset::new(500.0, 500.0)).is_empty());
}

#[test]
fn widget_handle_basics() {
    struct S;
    impl StatelessWidget for S {
        fn build(&self, _cx: &mut crate::BuildCx<'_>) -> Widget {
            SizedBox::shrink().into_widget()
        }
    }
    let a = S.into_widget();
    let b = a.clone();
    assert!(Widget::ptr_eq(&a, &b));
    assert!(Widget::can_update(&a, &S.into_widget()));
    assert!(!Widget::ptr_eq(&a, &S.into_widget()));
    assert!(!Widget::can_update(&a, &SizedBox::shrink().into_widget()));
    let keyed = b.clone().with_key(ValueKey(1));
    assert!(!Widget::ptr_eq(&a, &keyed), "same instance, different key");
    assert!(!Widget::can_update(&a, &keyed));
    assert_eq!(a.kind(), WidgetKind::Stateless);
    assert_eq!(SizedBox::shrink().into_widget().kind(), WidgetKind::RenderObject);
    assert!(a.is::<S>());
    assert!(a.downcast_ref::<S>().is_some());
    assert!(a.downcast_ref::<SizedBox>().is_none());
    assert!(format!("{keyed:?}").contains("ValueKey(1)"));
    assert!(a.type_name().ends_with('S'));
}

#[test]
fn owner_runs_without_tester() {
    let mut owner = BuildOwner::new();
    owner.set_root(Tag::new(4)).unwrap();
    let frame = owner.pump(BoxConstraints::loose(Size::new(50.0, 50.0))).unwrap();
    assert_eq!(frame.size, Size::new(10.0, 10.0));
    assert_eq!(owner.elements_len(), 1);
    assert!(format!("{owner:?}").contains("BuildOwner"));
}

#[test]
fn display_errors() {
    use crate::{BuildError, FrameError, GlobalKey};
    let e = BuildError::DuplicateGlobalKey(GlobalKey::new());
    assert!(e.to_string().contains("duplicate global key"));
    let f = FrameError::from(e.clone());
    assert!(f.to_string().starts_with("build failed"));
    assert!(std::error::Error::source(&f).is_some());
    assert!(
        BuildError::DuplicateKey(Key::value(3))
            .to_string()
            .contains("ValueKey(3)")
    );
}
