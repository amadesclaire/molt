//! Keyboard focus, key events, traversal, shortcuts and actions.

use molt_core::{Alignment, Color, Offset};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    Action, Actions, ActivateIntent, Align, Builder, CallbackShortcuts, CharacterActivator, ColoredBox,
    DefaultKeyboardActions, EventCx, Focus, FocusHandle, FocusScope, FocusState, FocusTraversalGroup,
    FocusableActionDetector, GestureDetector, Intent, IntoWidget, KeyEvent, KeyEventResult, LogicalKey,
    Modifiers, Positioned, Shortcuts, SingleActivator, SizedBox, Stack, StatefulBuilder, StatelessWidget,
    TraversalPolicy, UnfocusDisposition, Widget,
};

/// The focus node attached by the `Focus` labeled `label`.
fn node(t: &WidgetTester, label: &str) -> FocusHandle {
    for element in t.find_by_type::<Focus>() {
        if let Some(handle) = t.state::<FocusState, _>(element, FocusState::node).flatten()
            && handle.debug_label(t).as_deref() == Some(label)
        {
            return handle;
        }
    }
    panic!("no focus node labeled {label}");
}

fn primary(t: &WidgetTester) -> Option<String> {
    t.owner().primary_focus().and_then(|h| h.debug_label(t))
}

/// A 50 x 50 focusable box that logs focus changes.
fn focusable(label: &'static str, log: &Log) -> Focus {
    let log = log.clone();
    Focus::new(SizedBox::new(50.0, 50.0).child(ColoredBox::new(Color::RED)))
        .debug_label(label)
        .on_focus_change(move |_, focused| push(&log, format!("{label} {focused}")))
}

fn at<M>(left: f64, top: f64, child: impl IntoWidget<M>) -> Widget {
    Positioned::new(child).left(left).top(top).into_widget()
}

#[test]
fn nothing_focused_means_the_root_scope() {
    let mut t = WidgetTester::new();
    t.pump_widget(SizedBox::new(10.0, 10.0)).unwrap();
    assert_eq!(t.owner().primary_focus(), Some(t.owner().root_focus_scope()));
    assert_eq!(primary(&t).as_deref(), Some("Root Focus Scope"));
}

#[test]
fn autofocus_focuses_the_first_autofocus_node() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Stack::new([
        at(0.0, 0.0, focusable("a", &log)),
        at(100.0, 0.0, focusable("b", &log).autofocus(true)),
        at(200.0, 0.0, focusable("c", &log).autofocus(true)),
    ]))
    .unwrap();
    assert_eq!(primary(&t).as_deref(), Some("b"));
    assert_eq!(
        take(&log),
        ["b true"],
        "the second autofocus is ignored: the scope has a focused child"
    );
    assert!(node(&t, "b").has_primary_focus(&t));
    assert!(t.owner().root_focus_scope().has_focus(&t));
    // Rebuilding does not autofocus again.
    node(&t, "a").request_focus(&mut t);
    t.pump().unwrap();
    assert_eq!(take(&log), ["b false", "a true"]);
    t.pump_widget(Stack::new([
        at(0.0, 0.0, focusable("a", &log)),
        at(100.0, 0.0, focusable("b", &log).autofocus(true)),
        at(200.0, 0.0, focusable("c", &log).autofocus(true)),
    ]))
    .unwrap();
    assert_eq!(primary(&t).as_deref(), Some("a"));
}

#[test]
fn focus_requested_from_a_tap_callback_and_dependents_rebuild() {
    let log = new_log();
    let builds = new_log();
    let mut t = WidgetTester::new();
    let b = builds.clone();
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(focusable("field", &log).child(Builder::new(move |cx| {
            let node = Focus::maybe_of(cx).unwrap();
            push(&b, format!("build {}", Focus::has_focus_of(cx)));
            GestureDetector::new()
                .behavior(crate::HitTestBehavior::Opaque)
                .on_tap(move |cx| node.request_focus(cx))
                .child(SizedBox::new(50.0, 50.0))
                .into_widget()
        }))),
    )
    .unwrap();
    assert_eq!(take(&builds), ["build false"]);
    t.tap_at(Offset::new(10.0, 10.0));
    // Applied right after the event.
    assert_eq!(take(&log), ["field true"]);
    assert_eq!(primary(&t).as_deref(), Some("field"));
    t.pump().unwrap();
    assert_eq!(
        take(&builds),
        ["build true"],
        "Focus::has_focus_of registered a dependency"
    );
    // Unfocus.
    node(&t, "field").unfocus(&mut t, UnfocusDisposition::Scope);
    t.pump().unwrap();
    assert_eq!(take(&log), ["field false"]);
    assert_eq!(take(&builds), ["build false"]);
    assert_eq!(primary(&t).as_deref(), Some("Root Focus Scope"));
}

/// Four boxes declared out of order; reading order is a, b, c / d.
fn grid(log: &Log) -> Widget {
    DefaultKeyboardActions::new(Stack::new([
        at(200.0, 0.0, focusable("c", log)),
        at(0.0, 5.0, focusable("a", log)),
        at(0.0, 100.0, focusable("d", log)),
        at(100.0, 0.0, focusable("b", log)),
    ]))
    .into_widget()
}

#[test]
fn tab_moves_in_reading_order_and_wraps() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(grid(&log)).unwrap();
    assert_eq!(primary(&t).as_deref(), Some("App Scope"));
    let mut order = Vec::new();
    for _ in 0..5 {
        assert!(t.send_key_down_up(LogicalKey::Tab));
        order.push(primary(&t).unwrap());
    }
    assert_eq!(order, ["a", "b", "c", "d", "a"]);
    assert!(t.send_key_down_up_with(LogicalKey::ShiftLeft, LogicalKey::Tab));
    assert_eq!(primary(&t).as_deref(), Some("d"));
    assert!(t.send_key_down_up_with(LogicalKey::ShiftLeft, LogicalKey::Tab));
    assert_eq!(primary(&t).as_deref(), Some("c"));
    assert_eq!(
        take(&log).len(),
        13,
        "a gain for the first move, then a loss and a gain per move"
    );
}

#[test]
fn arrow_keys_move_focus_directionally() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(grid(&log)).unwrap();
    // With nothing focused in the scope, Down picks the topmost.
    t.send_key_down_up(LogicalKey::ArrowDown);
    let first = primary(&t).unwrap();
    assert!(first == "b" || first == "c", "{first}");
    node(&t, "a").request_focus(&mut t);
    t.pump().unwrap();
    t.send_key_down_up(LogicalKey::ArrowRight);
    assert_eq!(primary(&t).as_deref(), Some("b"));
    t.send_key_down_up(LogicalKey::ArrowRight);
    assert_eq!(primary(&t).as_deref(), Some("c"));
    t.send_key_down_up(LogicalKey::ArrowDown);
    assert_eq!(
        primary(&t).as_deref(),
        Some("d"),
        "out of band: the closest edge wins"
    );
    t.send_key_down_up(LogicalKey::ArrowUp);
    assert_eq!(primary(&t).as_deref(), Some("a"));
    // Nothing to the left: focus stays.
    t.send_key_down_up(LogicalKey::ArrowLeft);
    assert_eq!(primary(&t).as_deref(), Some("a"));
}

#[test]
fn traversal_groups_keep_their_members_together() {
    let log = new_log();
    let mut t = WidgetTester::new();
    // A widget-order group on the right holds y (above) and x (below) in
    // declaration order x, y; reading order outside: a, group, b.
    t.pump_widget(DefaultKeyboardActions::new(Stack::new([
        at(0.0, 0.0, focusable("a", &log)),
        at(
            100.0,
            0.0,
            FocusTraversalGroup::with_policy(
                TraversalPolicy::WidgetOrder,
                SizedBox::new(60.0, 200.0).child(Stack::new([
                    at(0.0, 100.0, focusable("x", &log)),
                    at(0.0, 0.0, focusable("y", &log)),
                ])),
            ),
        ),
        at(300.0, 20.0, focusable("b", &log)),
    ])))
    .unwrap();
    let mut order = Vec::new();
    for _ in 0..4 {
        t.send_key_down_up(LogicalKey::Tab);
        order.push(primary(&t).unwrap());
    }
    assert_eq!(order, ["a", "x", "y", "b"]);
}

#[test]
fn skip_traversal_and_unfocusable_nodes_are_passed_over() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(DefaultKeyboardActions::new(Stack::new([
        at(0.0, 0.0, focusable("a", &log)),
        at(100.0, 0.0, focusable("skip", &log).skip_traversal(true)),
        at(200.0, 0.0, focusable("off", &log).can_request_focus(false)),
        at(300.0, 0.0, focusable("b", &log)),
        at(
            400.0,
            0.0,
            Focus::new(focusable("hidden", &log))
                .debug_label("no descendants")
                .can_request_focus(false)
                .descendants_are_focusable(false),
        ),
    ])))
    .unwrap();
    let mut order = Vec::new();
    for _ in 0..3 {
        t.send_key_down_up(LogicalKey::Tab);
        order.push(primary(&t).unwrap());
    }
    assert_eq!(order, ["a", "b", "a"]);
    // A skipped node can still be focused directly; one that cannot be
    // focused cannot.
    node(&t, "skip").request_focus(&mut t);
    node(&t, "off").request_focus(&mut t);
    node(&t, "hidden").request_focus(&mut t);
    t.pump().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("skip"));
}

#[test]
fn scopes_restore_their_last_focused_child() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Stack::new([
        at(
            0.0,
            0.0,
            FocusScope::new(SizedBox::new(200.0, 60.0).child(Stack::new([
                at(0.0, 0.0, focusable("a1", &log)),
                at(60.0, 0.0, focusable("a2", &log)),
            ])))
            .debug_label("A"),
        ),
        at(
            0.0,
            100.0,
            FocusScope::new(focusable("b1", &log)).debug_label("B"),
        ),
    ]))
    .unwrap();
    node(&t, "a2").request_focus(&mut t);
    t.pump().unwrap();
    node(&t, "b1").request_focus(&mut t);
    t.pump().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("b1"));
    assert_eq!(node(&t, "A").focused_child(&t), Some(node(&t, "a2")));
    node(&t, "A").request_focus(&mut t);
    t.pump().unwrap();
    assert_eq!(
        primary(&t).as_deref(),
        Some("a2"),
        "the scope gives focus back to a2"
    );
    assert!(node(&t, "A").has_focus(&t));
    assert!(!node(&t, "B").has_focus(&t));
    take(&log);

    // Unfocus with the scope disposition focuses the scope and clears its
    // history; with previously-focused-child it goes back in history.
    node(&t, "a1").request_focus(&mut t);
    t.pump().unwrap();
    node(&t, "a1").unfocus(&mut t, UnfocusDisposition::PreviouslyFocusedChild);
    t.pump().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("a2"));
    node(&t, "a2").unfocus(&mut t, UnfocusDisposition::Scope);
    t.pump().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("A"));
    assert_eq!(node(&t, "A").focused_child(&t), None);
}

#[test]
fn unmounting_the_focused_widget_moves_focus_back_in_its_scope() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let item_log = log.clone();
    let widget = StatefulBuilder::new(3_usize, move |_cx, count, _| {
        let children: Vec<Widget> = ["a", "b", "c"][..*count]
            .iter()
            .enumerate()
            .map(|(i, label)| {
                at(
                    60.0 * f64::from(u8::try_from(i).unwrap()),
                    0.0,
                    focusable(label, &item_log),
                )
            })
            .collect();
        FocusScope::new(Stack::new(children))
            .debug_label("S")
            .into_widget()
    });
    t.pump_widget(widget).unwrap();
    let builder = super::find_one::<StatefulBuilder<usize>>(&t);
    let set = |t: &mut WidgetTester, n: usize| {
        crate::StateHandle::<crate::StatefulBuilderState<usize>>::new(builder).set_state(t, |s| s.value = n);
        t.pump().unwrap();
    };
    node(&t, "a").request_focus(&mut t);
    t.pump().unwrap();
    node(&t, "c").request_focus(&mut t);
    t.pump().unwrap();
    take(&log);
    // Remove c: focus returns to a, the previously focused child.
    set(&mut t, 2);
    assert_eq!(primary(&t).as_deref(), Some("a"));
    assert_eq!(take(&log), ["a true"], "a removed node gets no callback");
    // Remove both: the scope itself gets focus.
    set(&mut t, 0);
    assert_eq!(primary(&t).as_deref(), Some("S"));
    assert!(take(&log).is_empty());
}

#[test]
fn removing_a_focused_scope_falls_back_to_the_root() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let item_log = log.clone();
    let widget = StatefulBuilder::new(true, move |_cx, show, _| {
        if *show {
            FocusScope::new(focusable("inner", &item_log))
                .debug_label("S")
                .into_widget()
        } else {
            SizedBox::shrink().into_widget()
        }
    });
    t.pump_widget(widget).unwrap();
    let builder = super::find_one::<StatefulBuilder<bool>>(&t);
    node(&t, "inner").request_focus(&mut t);
    t.pump().unwrap();
    crate::StateHandle::<crate::StatefulBuilderState<bool>>::new(builder)
        .set_state(&mut t, |s| s.value = false);
    t.pump().unwrap();
    assert_eq!(primary(&t).as_deref(), Some("Root Focus Scope"));
    assert!(t.owner().focus.nodes.len() == 1, "only the root node is left");
}

#[test]
fn key_events_bubble_from_the_primary_focus_until_handled() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let handler = |name: &'static str, log: &Log| {
        let log = log.clone();
        move |_: &mut EventCx<'_>, _: FocusHandle, event: &KeyEvent| {
            if event.kind != crate::KeyEventKind::Down {
                return KeyEventResult::Ignored;
            }
            push(&log, name);
            match (name, event.text.as_deref()) {
                ("middle", Some("h")) => KeyEventResult::Handled,
                ("middle", Some("s")) => KeyEventResult::SkipRemainingHandlers,
                _ => KeyEventResult::Ignored,
            }
        }
    };
    t.pump_widget(
        Focus::new(
            Focus::new(
                Focus::new(SizedBox::new(10.0, 10.0))
                    .debug_label("inner")
                    .autofocus(true)
                    .on_key_event(handler("inner", &log)),
            )
            .debug_label("middle")
            .on_key_event(handler("middle", &log)),
        )
        .debug_label("outer")
        .on_key_event(handler("outer", &log)),
    )
    .unwrap();
    assert_eq!(primary(&t).as_deref(), Some("inner"));
    assert!(!t.send_key_down_up(LogicalKey::Character("x".into())));
    assert_eq!(take(&log), ["inner", "middle", "outer"]);
    assert!(t.send_key_down_up(LogicalKey::Character("h".into())));
    assert_eq!(take(&log), ["inner", "middle"]);
    assert!(!t.send_key_down_up(LogicalKey::Character("s".into())));
    assert_eq!(take(&log), ["inner", "middle"]);
    // Held keys are tracked.
    t.send_key_event(KeyEvent::down(LogicalKey::ControlLeft));
    assert!(t.owner().hardware_keyboard().modifiers().control());
    t.send_key_event(KeyEvent::up(LogicalKey::ControlLeft));
    assert!(t.owner().hardware_keyboard().modifiers().is_empty());
}

#[derive(Clone, Debug)]
struct SaveIntent;
impl Intent for SaveIntent {}

#[derive(Clone, Debug)]
struct HelpIntent;
impl Intent for HelpIntent {}

#[derive(Clone, Debug)]
struct NamedIntent(&'static str);
impl Intent for NamedIntent {}

struct Logging {
    log: Log,
    enabled: bool,
}

impl Action<NamedIntent> for Logging {
    fn invoke(&self, _cx: &mut EventCx<'_>, intent: &NamedIntent) {
        push(&self.log, intent.0);
    }

    fn is_enabled(&self, _intent: &NamedIntent) -> bool {
        self.enabled
    }
}

#[test]
fn shortcuts_invoke_actions_from_the_focused_widget() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let (a, b, c) = (log.clone(), log.clone(), log.clone());
    t.pump_widget(
        Shortcuts::new(
            Actions::new(
                CallbackShortcuts::new(
                    Focus::new(SizedBox::new(10.0, 10.0))
                        .debug_label("target")
                        .autofocus(true),
                )
                .bind(SingleActivator::new(LogicalKey::F(5)), move |_| {
                    push(&c, "refresh");
                }),
            )
            .on::<SaveIntent>(move |_, _| push(&a, "save"))
            .on::<HelpIntent>(move |_, _| push(&b, "help")),
        )
        .bind(
            SingleActivator::new(LogicalKey::Character("s".into())).control(),
            SaveIntent,
        )
        .bind(CharacterActivator::new("?"), HelpIntent),
    )
    .unwrap();
    // `s` alone is not the shortcut.
    assert!(!t.send_key_down_up(LogicalKey::Character("s".into())));
    assert!(t.send_key_down_up_with(LogicalKey::ControlLeft, LogicalKey::Character("s".into())));
    assert_eq!(take(&log), ["save"]);
    // Modifiers reported by the platform count too.
    assert!(t.send_key_event(
        KeyEvent::down(LogicalKey::Character("s".into())).with_modifiers(Modifiers::CONTROL)
    ));
    t.send_key_event(KeyEvent::up(LogicalKey::Character("s".into())));
    assert_eq!(take(&log), ["save"]);
    // A character activator matches the typed text, shift or not.
    let question = KeyEvent::down(LogicalKey::Character("/".into()))
        .with_text(Some("?".into()))
        .with_modifiers(Modifiers::SHIFT);
    assert!(t.send_key_event(question));
    assert_eq!(take(&log), ["help"]);
    assert!(t.send_key_down_up(LogicalKey::F(5)));
    assert_eq!(take(&log), ["refresh"]);
}

#[derive(Clone, Debug)]
struct OuterIntent;
impl Intent for OuterIntent {}

#[test]
fn disabled_actions_let_the_key_fall_through() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let x = || SingleActivator::new(LogicalKey::Character("x".into()));
    let build = |inner_enabled: bool, log: &Log| {
        let outer_log = log.clone();
        Shortcuts::new(
            Actions::new(
                Shortcuts::new(
                    Actions::new(
                        Focus::new(SizedBox::new(10.0, 10.0))
                            .debug_label("target")
                            .autofocus(true),
                    )
                    .action(Logging {
                        log: log.clone(),
                        enabled: inner_enabled,
                    }),
                )
                .bind(x(), NamedIntent("inner")),
            )
            .action(Logging {
                log: log.clone(),
                enabled: true,
            })
            .on::<OuterIntent>(move |_, _| push(&outer_log, "outer")),
        )
        .bind(x(), OuterIntent)
    };
    t.pump_widget(build(true, &log)).unwrap();
    assert_eq!(primary(&t).as_deref(), Some("target"));
    assert!(t.send_key_down_up(LogicalKey::Character("x".into())));
    assert_eq!(
        take(&log),
        ["inner"],
        "the inner shortcut and its enabled action win"
    );

    t.pump_widget(build(false, &log)).unwrap();
    assert!(t.send_key_down_up(LogicalKey::Character("x".into())));
    assert_eq!(
        take(&log),
        ["outer"],
        "the inner shortcut's nearest action is disabled, so the key goes on to the outer shortcut"
    );

    // Actions::invoke passes over the disabled action to the enabled one
    // further up. (A shortcut does not: it asks only the nearest action.)
    let target = node(&t, "target").element(&t).unwrap();
    assert!(!Actions::is_enabled(&t, target, &NamedIntent("direct")));
    let mut cx = EventCx::new(t.owner_mut());
    assert!(Actions::invoke(&mut cx, target, &NamedIntent("direct")));
    assert_eq!(take(&log), ["direct"]);
}

/// A minimal button: tap or Enter/Space (through `ActivateIntent`)
/// presses it. Focus comes from traversal, not from tapping.
#[derive(Clone)]
struct Button {
    label: &'static str,
    enabled: bool,
    log: Log,
}

impl StatelessWidget for Button {
    fn build(&self, _cx: &mut crate::BuildCx<'_>) -> Widget {
        let (a, b) = (self.log.clone(), self.log.clone());
        let label = self.label;
        let enabled = self.enabled;
        let mut tap =
            GestureDetector::new().child(SizedBox::new(80.0, 40.0).child(ColoredBox::new(Color::BLUE)));
        if enabled {
            tap = tap.on_tap(move |_| push(&a, format!("{label} tap")));
        }
        FocusableActionDetector::new(tap)
            .enabled(enabled)
            .on::<ActivateIntent>(move |_, _| push(&b, format!("{label} activate")))
            .into_widget()
    }
}

#[test]
fn button_activates_by_tap_and_by_enter_or_space() {
    let log = new_log();
    let mut t = WidgetTester::new();
    let button = |label, enabled, left| {
        at(
            left,
            0.0,
            Button {
                label,
                enabled,
                log: log.clone(),
            },
        )
    };
    t.pump_widget(DefaultKeyboardActions::new(Stack::new([
        button("ok", true, 0.0),
        button("off", false, 100.0),
        button("cancel", true, 200.0),
    ])))
    .unwrap();
    t.tap_at(Offset::new(10.0, 10.0));
    assert_eq!(take(&log), ["ok tap"]);
    assert_eq!(
        primary(&t).as_deref(),
        Some("App Scope"),
        "tapping does not focus"
    );
    // Nothing focused inside: Enter finds no action.
    assert!(!t.send_key_down_up(LogicalKey::Enter));
    t.send_key_down_up(LogicalKey::Tab);
    assert!(t.send_key_down_up(LogicalKey::Enter));
    assert!(t.send_key_down_up(LogicalKey::Space));
    assert_eq!(take(&log), ["ok activate", "ok activate"]);
    // The disabled button is skipped by traversal.
    t.send_key_down_up(LogicalKey::Tab);
    assert!(t.send_key_down_up(LogicalKey::NumpadEnter));
    assert_eq!(take(&log), ["cancel activate"]);
    t.tap_at(Offset::new(110.0, 10.0));
    assert!(take(&log).is_empty());
}

#[test]
fn losing_app_focus_parks_focus_and_regaining_restores_it() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(focusable("a", &log).autofocus(true)).unwrap();
    assert_eq!(take(&log), ["a true"]);
    t.send_key_event(KeyEvent::down(LogicalKey::ShiftLeft));
    t.owner_mut().set_app_focused(false);
    assert_eq!(primary(&t).as_deref(), Some("Root Focus Scope"));
    assert_eq!(take(&log), ["a false"]);
    assert!(
        t.owner().hardware_keyboard().modifiers().is_empty(),
        "held keys are forgotten"
    );
    t.owner_mut().set_app_focused(true);
    assert_eq!(primary(&t).as_deref(), Some("a"));
    assert_eq!(take(&log), ["a true"]);
}
