//! Inherited widgets and dependencies.

use std::rc::Rc;

use super::{List, Log, Named, Tag, assert_consistent, new_log, push, take};
use crate::element::ElementKind;
use crate::testing::WidgetTester;
use crate::{
    BuildCx, ElementId, InheritedWidget, IntoWidget, SizedBox, State, StateHandle, StatefulBuilder,
    StatefulBuilderState, StatefulWidget, StatelessWidget, Widget,
};

/// An inherited value. Notifies when the value changes.
struct Theme {
    value: u32,
    child: Widget,
}

impl InheritedWidget for Theme {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.value != old.value
    }
}

/// Another inherited type, to check lookups are per type.
struct Locale {
    child: Widget,
}

impl InheritedWidget for Locale {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, _old: &Self) -> bool {
        true
    }
}

/// A stateless dependent: logs the theme value it sees.
struct Reader {
    name: &'static str,
    log: Log,
}

impl StatelessWidget for Reader {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let value = cx.depend_on::<Theme>().map(|t| t.value);
        push(&self.log, format!("{}:build:{value:?}", self.name));
        SizedBox::shrink().into_widget()
    }
}

/// A stateful dependent that reads in `did_change_dependencies`.
struct StatefulReader {
    log: Log,
}

struct StatefulReaderState {
    log: Log,
    seen: Option<u32>,
}

impl StatefulWidget for StatefulReader {
    type State = StatefulReaderState;
    fn create_state(&self) -> StatefulReaderState {
        StatefulReaderState {
            log: self.log.clone(),
            seen: None,
        }
    }
}

impl State<StatefulReader> for StatefulReaderState {
    fn did_change_dependencies(&mut self, cx: &mut BuildCx<'_>) {
        self.seen = cx.depend_on::<Theme>().map(|t| t.value);
        push(&self.log, format!("sr:did_change_dependencies:{:?}", self.seen));
    }

    fn build(&mut self, _widget: &StatefulReader, _cx: &mut BuildCx<'_>) -> Widget {
        push(&self.log, format!("sr:build:{:?}", self.seen));
        SizedBox::shrink().into_widget()
    }
}

/// A host whose state holds the theme value and whose subtree is one
/// shared widget instance, so only dependents rebuild (the `const` child
/// pattern).
fn host(subtree: Widget) -> StatefulBuilder<u32> {
    StatefulBuilder::new(1_u32, move |_cx, value, _h| {
        Theme {
            value: *value,
            child: subtree.clone(),
        }
        .into_widget()
    })
}

fn set_theme(t: &mut WidgetTester, value: u32) {
    let host = super::find_one::<StatefulBuilder<u32>>(t);
    StateHandle::<StatefulBuilderState<u32>>::new(host).set_state(t.owner_mut(), |s| s.value = value);
    t.pump().unwrap();
}

fn dependents(t: &WidgetTester, inherited: ElementId) -> usize {
    match &t.owner().elements.get(inherited).unwrap().kind {
        ElementKind::Inherited { dependents } => dependents.len(),
        _ => panic!("not an inherited element"),
    }
}

#[test]
fn dependents_rebuild_only_when_notified() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let subtree = List::of([
        Reader {
            name: "r",
            log: log.clone(),
        }
        .into_widget(),
        Named::new("plain", &log).into_widget(),
        Named::new("deep", &log)
            .child(Named::new("deeper", &log).child(Reader {
                name: "r2",
                log: log.clone(),
            }))
            .into_widget(),
    ])
    .into_widget();
    t.pump_widget(host(subtree)).unwrap();
    assert_eq!(
        take(&log),
        [
            "r:build:Some(1)",
            "plain:build",
            "deep:build",
            "deeper:build",
            "r2:build:Some(1)"
        ]
    );
    let theme = super::find_one::<Theme>(&t);
    assert_eq!(dependents(&t, theme), 2);

    set_theme(&mut t, 2);
    // Only the dependents rebuild, even the one below an identical subtree.
    assert_eq!(take(&log), ["r:build:Some(2)", "r2:build:Some(2)"]);

    set_theme(&mut t, 2);
    assert_eq!(take(&log), Vec::<String>::new());
    assert_consistent(&t);
}

#[test]
fn stateful_dependents_get_did_change_dependencies() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(host(StatefulReader { log: log.clone() }.into_widget()))
        .unwrap();
    assert_eq!(
        take(&log),
        ["sr:did_change_dependencies:Some(1)", "sr:build:Some(1)"]
    );
    set_theme(&mut t, 5);
    assert_eq!(
        take(&log),
        ["sr:did_change_dependencies:Some(5)", "sr:build:Some(5)"]
    );
    set_theme(&mut t, 5);
    assert!(take(&log).is_empty());
}

#[test]
fn nearest_ancestor_of_the_same_type_shadows() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let inner = Theme {
        value: 20,
        child: Reader {
            name: "r",
            log: log.clone(),
        }
        .into_widget(),
    }
    .into_widget();
    t.pump_widget(host(inner)).unwrap();
    assert_eq!(take(&log), ["r:build:Some(20)"]);
    // The outer theme changes, but the reader depends on the inner one.
    set_theme(&mut t, 7);
    assert!(take(&log).is_empty());
}

#[test]
fn lookups_are_per_type_and_get_inherited_does_not_depend() {
    struct Peek {
        log: Log,
    }
    impl StatelessWidget for Peek {
        fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
            let theme = cx.get_inherited::<Theme>().map(|t| t.value);
            let locale = cx.get_inherited::<Locale>().is_some();
            push(&self.log, format!("peek:{theme:?}:{locale}"));
            SizedBox::shrink().into_widget()
        }
    }
    let log = new_log();
    let mut t = WidgetTester::new();
    let subtree = Locale {
        child: Peek { log: log.clone() }.into_widget(),
    }
    .into_widget();
    t.pump_widget(host(subtree)).unwrap();
    assert_eq!(take(&log), ["peek:Some(1):true"]);
    set_theme(&mut t, 3);
    assert!(
        take(&log).is_empty(),
        "get_inherited must not register a dependency"
    );
    let theme = super::find_one::<Theme>(&t);
    assert_eq!(dependents(&t, theme), 0);
}

#[test]
fn missing_ancestor_returns_none() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Reader {
        name: "r",
        log: log.clone(),
    })
    .unwrap();
    assert_eq!(take(&log), ["r:build:None"]);
}

#[test]
fn dependency_is_dropped_when_the_dependent_unmounts() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let make = |with_reader: bool| {
        let child = if with_reader {
            Reader {
                name: "r",
                log: log.clone(),
            }
            .into_widget()
        } else {
            Tag::new(1).into_widget()
        };
        Theme { value: 1, child }
    };
    t.pump_widget(make(true)).unwrap();
    let theme = super::find_one::<Theme>(&t);
    assert_eq!(dependents(&t, theme), 1);
    t.pump_widget(make(false)).unwrap();
    assert_eq!(super::find_one::<Theme>(&t), theme);
    assert_eq!(dependents(&t, theme), 0);
    assert_consistent(&t);
}

#[test]
fn notifications_skip_removed_dependents() {
    // The dependent is removed in the same build in which the theme
    // changes: no rebuild of a dead element, no stale dependents.
    let log = new_log();
    let mut t = WidgetTester::new();
    let make = |value: u32, with_reader: bool| Theme {
        value,
        child: List::of(if with_reader {
            vec![
                Reader {
                    name: "r",
                    log: log.clone(),
                }
                .into_widget(),
            ]
        } else {
            vec![]
        })
        .into_widget(),
    };
    t.pump_widget(make(1, true)).unwrap();
    take(&log);
    t.pump_widget(make(2, false)).unwrap();
    assert!(take(&log).is_empty());
    let theme = super::find_one::<Theme>(&t);
    assert_eq!(dependents(&t, theme), 0);
    assert_consistent(&t);
}

#[test]
fn depend_on_returns_the_shared_widget() {
    struct Grab {
        out: Rc<std::cell::RefCell<Option<Rc<Theme>>>>,
    }
    impl StatelessWidget for Grab {
        fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
            *self.out.borrow_mut() = cx.depend_on::<Theme>();
            SizedBox::shrink().into_widget()
        }
    }
    let out = Rc::new(std::cell::RefCell::new(None));
    let mut t = WidgetTester::new();
    t.pump_widget(Theme {
        value: 9,
        child: Grab { out: out.clone() }.into_widget(),
    })
    .unwrap();
    let theme = super::find_one::<Theme>(&t);
    let widget = std::ptr::from_ref(t.owner().widget(theme).unwrap().downcast_ref::<Theme>().unwrap());
    let got = out.borrow().clone().unwrap();
    assert_eq!(got.value, 9);
    assert!(std::ptr::eq(Rc::as_ptr(&got), widget));
}
