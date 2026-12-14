//! Navigator, routes, dialogs and popup menu layout tests.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{BoxConstraints, EdgeInsets, Offset, Size, TextDirection};

use super::overlay::{color, painted_colors};
use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, ColoredBox, DEFAULT_DIALOG_BARRIER_COLOR, DefaultKeyboardActions, EventCx, Focus, FocusHandle,
    IntoWidget, LogicalKey, ModalRoute, Navigator, NavigatorHandle, NavigatorObserver, PageRoute,
    PageTransition, PopScope, PopupMenuLayout, RawDialogRoute, RelativeRect, RouteRef, RouteSettings,
    SizedBox, State, StateHandle, StatefulWidget, Widget, WillPopScope,
};

/// A page that paints `n`'s color, holds a counter and logs its creation.
#[derive(Clone)]
struct Page {
    n: u8,
    log: Log,
}

struct PageState {
    count: u32,
    focus: Option<FocusHandle>,
}

impl StatefulWidget for Page {
    type State = PageState;

    fn create_state(&self) -> PageState {
        PageState {
            count: 0,
            focus: None,
        }
    }
}

impl State<Page> for PageState {
    fn init_state(&mut self, widget: &Page, cx: &mut BuildCx<'_>) {
        push(&widget.log, format!("init {}", widget.n));
        self.focus = Some(cx.create_focus_node(Some("page")));
    }

    fn build(&mut self, widget: &Page, _cx: &mut BuildCx<'_>) -> Widget {
        let mut focus = Focus::new(ColoredBox::new(color(widget.n)).child(SizedBox::expand()));
        if let Some(node) = self.focus {
            focus = focus.focus_node(node);
        }
        focus.into_widget()
    }
}

/// A linear page route that logs `(name, animation, secondary)` from its
/// transition.
fn route(name: &'static str, n: u8, log: &Log, values: &Log) -> PageRoute {
    let page = Page { n, log: log.clone() };
    let values = values.clone();
    PageRoute::new(move |_| page.clone().into_widget())
        .name(name)
        .duration(Duration::from_millis(300))
        .transition(PageTransition::custom(move |_, a, s, child| {
            push(&values, format!("{name} {a:.3} {s:.3}"));
            child
        }))
}

fn last_value(values: &Log, name: &str) -> Option<String> {
    values
        .borrow()
        .iter()
        .rev()
        .find(|v| v.starts_with(&format!("{name} ")))
        .cloned()
}

fn app(navigator: Navigator) -> Widget {
    DefaultKeyboardActions::new(navigator).into_widget()
}

fn nav(tester: &WidgetTester) -> NavigatorHandle {
    Navigator::of_element(tester, tester.find_by_type::<Navigator>()[0]).expect("navigator")
}

fn names(tester: &WidgetTester) -> Vec<String> {
    nav(tester)
        .routes(tester)
        .iter()
        .map(|r| r.name().unwrap_or("?").to_owned())
        .collect()
}

fn page_count(tester: &WidgetTester, n: u8) -> Option<u32> {
    tester
        .find_by_type::<Page>()
        .into_iter()
        .find(|&e| {
            tester
                .owner()
                .widget(e)
                .and_then(Widget::downcast_ref::<Page>)
                .is_some_and(|p| p.n == n)
        })
        .and_then(|e| tester.state::<PageState, _>(e, |s| s.count))
}

fn page_element(tester: &WidgetTester, n: u8) -> crate::ElementId {
    tester
        .find_by_type::<Page>()
        .into_iter()
        .find(|&e| {
            tester
                .owner()
                .widget(e)
                .and_then(Widget::downcast_ref::<Page>)
                .is_some_and(|p| p.n == n)
        })
        .expect("page")
}

fn setup(log: &Log, values: &Log) -> WidgetTester {
    let mut tester = WidgetTester::new();
    tester
        .pump_widget(app(Navigator::new().initial_route(route("a", 1, log, values))))
        .unwrap();
    tester
}

#[test]
fn push_and_pop_animate_at_exact_times() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    assert_eq!(last_value(&values, "a").as_deref(), Some("a 1.000 0.000"));
    let navigator = nav(&tester);
    navigator.push(&mut tester, route("b", 2, &log, &values), None);
    tester.pump().unwrap();
    assert_eq!(last_value(&values, "b").as_deref(), Some("b 0.000 0.000"));
    assert_eq!(last_value(&values, "a").as_deref(), Some("a 1.000 0.000"));
    tester.pump_duration(Duration::from_millis(150)).unwrap();
    assert_eq!(last_value(&values, "b").as_deref(), Some("b 0.500 0.000"));
    assert_eq!(last_value(&values, "a").as_deref(), Some("a 1.000 0.500"));
    tester.pump_duration(Duration::from_millis(150)).unwrap();
    assert_eq!(last_value(&values, "b").as_deref(), Some("b 1.000 0.000"));
    assert_eq!(last_value(&values, "a").as_deref(), Some("a 1.000 1.000"));
    // Like Flutter's interpolation, the run is done just past its duration.
    tester.pump_duration(Duration::from_millis(1)).unwrap();
    let ticking: Vec<&str> = tester
        .owner()
        .tickers
        .keys()
        .filter_map(|&e| tester.owner().widget(e).map(Widget::type_name))
        .collect();
    assert!(ticking.is_empty(), "{ticking:?}");

    assert!(navigator.pop(&mut tester));
    tester.pump().unwrap();
    tester.pump_duration(Duration::from_millis(75)).unwrap();
    assert_eq!(last_value(&values, "b").as_deref(), Some("b 0.750 0.000"));
    assert_eq!(last_value(&values, "a").as_deref(), Some("a 1.000 0.750"));
    tester.pump_duration(Duration::from_millis(225)).unwrap();
    assert_eq!(last_value(&values, "a").as_deref(), Some("a 1.000 0.000"));
    assert_eq!(
        tester.find_by_type::<Page>().len(),
        2,
        "b is gone just past the duration"
    );
    tester.pump_duration(Duration::from_millis(1)).unwrap();
    assert_eq!(tester.find_by_type::<Page>().len(), 1, "b was disposed");
    assert_eq!(names(&tester), vec!["a"]);
}

#[test]
fn pop_hands_the_result_to_the_push_callback() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let result: Rc<RefCell<Vec<Option<i32>>>> = Rc::default();
    let r = result.clone();
    let navigator = nav(&tester);
    navigator.push(
        &mut tester,
        route("b", 2, &log, &values),
        Some(Rc::new(move |_: &mut EventCx<'_>, value: crate::RouteResult| {
            r.borrow_mut()
                .push(value.and_then(|v| v.downcast_ref::<i32>().copied()));
        })),
    );
    tester.pump_and_settle().unwrap();
    assert!(result.borrow().is_empty());
    assert!(navigator.pop_with(&mut tester, 42_i32));
    assert_eq!(*result.borrow(), vec![Some(42)], "delivered at pop time");
    tester.pump_and_settle().unwrap();
    assert_eq!(*result.borrow(), vec![Some(42)]);
}

#[test]
fn lower_route_keeps_state_and_is_not_painted_under_an_opaque_route() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    StateHandle::<PageState>::new(page_element(&tester, 1)).set_state(&mut tester, |s| s.count = 7);
    tester.pump().unwrap();
    let navigator = nav(&tester);
    navigator.push(&mut tester, route("b", 2, &log, &values), None);
    tester.pump().unwrap();
    // While b animates in, a is still painted below it.
    assert_eq!(painted_colors(&tester), vec![color(1), color(2)]);
    tester.pump_and_settle().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(2)]);
    assert_eq!(page_count(&tester, 1), Some(7), "a stays built offstage");
    // Taps reach only the top route.
    let hit = tester.owner().hit_test(Offset::new(10.0, 10.0));
    let a_box = tester.render_id(page_element(&tester, 1)).unwrap();
    assert!(!hit.contains(a_box));
    navigator.pop(&mut tester);
    tester.pump_and_settle().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(1)]);
    assert_eq!(page_count(&tester, 1), Some(7));
    assert_eq!(take(&log), vec!["init 1", "init 2"]);
}

#[test]
fn lower_route_is_painted_under_a_popup() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    let dialog = RawDialogRoute::new(|_| {
        crate::Center::new()
            .child(ColoredBox::new(color(3)).child(SizedBox::new(100.0, 100.0)))
            .into_widget()
    });
    crate::show_general_dialog(&mut tester, navigator, dialog, None);
    tester.pump().unwrap();
    tester.pump_duration(Duration::from_millis(100)).unwrap();
    let colors = painted_colors(&tester);
    assert_eq!(colors[0], color(1));
    assert_eq!(colors[2], color(3));
    // The barrier fades in with Flutter's `ease` curve.
    let half = molt_animation::Curve::transform(&molt_animation::curves::EASE, 0.5);
    assert!((f64::from(colors[1].a) - f64::from(DEFAULT_DIALOG_BARRIER_COLOR.a) * half).abs() < 1e-3);
    tester.pump_and_settle().unwrap();
    assert_eq!(
        painted_colors(&tester),
        vec![color(1), DEFAULT_DIALOG_BARRIER_COLOR, color(3)]
    );
}

#[test]
fn pop_until_replace_and_push_and_remove_until() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    for (name, n) in [("b", 2), ("c", 3), ("d", 4)] {
        navigator.push(&mut tester, route(name, n, &log, &values), None);
    }
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a", "b", "c", "d"]);
    navigator.pop_until(&mut tester, |r| r.name() == Some("b"));
    assert_eq!(names(&tester), vec!["a", "b"]);
    tester.pump_and_settle().unwrap();
    assert_eq!(tester.find_by_type::<Page>().len(), 2);

    let replaced: Log = new_log();
    let r = replaced.clone();
    navigator.push(
        &mut tester,
        route("e", 5, &log, &values),
        Some(Rc::new(move |_: &mut EventCx<'_>, value: crate::RouteResult| {
            push(
                &r,
                format!("{:?}", value.and_then(|v| v.downcast_ref::<&str>().copied())),
            );
        })),
    );
    tester.pump_and_settle().unwrap();
    navigator.push_replacement(
        &mut tester,
        route("f", 6, &log, &values),
        None,
        Some(Rc::new("gone")),
    );
    assert_eq!(take(&replaced), vec!["Some(\"gone\")"]);
    assert_eq!(names(&tester), vec!["a", "b", "f"]);
    tester.pump().unwrap();
    // The replaced route stays painted under the new one until it is in.
    assert_eq!(painted_colors(&tester), vec![color(5), color(6)]);
    tester.pump_and_settle().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(6)]);
    assert_eq!(tester.find_by_type::<Page>().len(), 3);

    navigator.push_and_remove_until(&mut tester, route("g", 7, &log, &values), None, |r| {
        r.name() == Some("a")
    });
    assert_eq!(names(&tester), vec!["a", "g"]);
    tester.pump_and_settle().unwrap();
    assert_eq!(tester.find_by_type::<Page>().len(), 2);
}

#[test]
fn named_routes_resolve_through_table_generator_and_unknown() {
    let log = new_log();
    let l = log.clone();
    let navigator = Navigator::new()
        .route("/", |_| {
            ColoredBox::new(color(1)).child(SizedBox::expand()).into_widget()
        })
        .route("/b", |_| {
            ColoredBox::new(color(2)).child(SizedBox::expand()).into_widget()
        })
        .on_generate_route(move |settings: &RouteSettings| {
            (settings.name.as_deref() == Some("/gen")).then(|| {
                let arg = settings
                    .arguments
                    .as_ref()
                    .and_then(|a| a.downcast_ref::<u32>())
                    .copied()
                    .unwrap_or(0);
                push(&l, format!("generate {arg}"));
                let route: Rc<dyn crate::Route> =
                    Rc::new(PageRoute::new(|_| SizedBox::expand().into_widget()).settings(settings.clone()));
                route
            })
        })
        .on_unknown_route(|settings: &RouteSettings| {
            let route: Rc<dyn crate::Route> = Rc::new(
                PageRoute::new(|_| SizedBox::expand().into_widget()).settings(RouteSettings::named(format!(
                    "unknown {}",
                    settings.name.as_deref().unwrap_or("")
                ))),
            );
            Some(route)
        });
    let mut tester = WidgetTester::new();
    tester.pump_widget(app(navigator)).unwrap();
    assert_eq!(names(&tester), vec!["/"]);
    let handle = nav(&tester);
    assert!(handle.push_named(&mut tester, "/b", None, None).is_some());
    assert!(
        handle
            .push_named(&mut tester, "/gen", Some(Rc::new(9_u32)), None)
            .is_some()
    );
    assert!(handle.push_named(&mut tester, "/nope", None, None).is_some());
    assert_eq!(names(&tester), vec!["/", "/b", "/gen", "unknown /nope"]);
    assert_eq!(take(&log), vec!["generate 9"]);
    tester.pump_and_settle().unwrap();
}

#[test]
fn pop_scope_vetoes_maybe_pop_but_not_pop() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    let l = log.clone();
    let vetoing = PageRoute::new(move |_| {
        let l = l.clone();
        PopScope::new(false, SizedBox::expand())
            .on_pop_invoked(move |_, did_pop| push(&l, format!("invoked {did_pop}")))
            .into_widget()
    })
    .name("guarded");
    navigator.push(&mut tester, vetoing, None);
    tester.pump_and_settle().unwrap();
    take(&log);
    assert!(navigator.maybe_pop(&mut tester), "handled by the veto");
    assert_eq!(take(&log), vec!["invoked false"]);
    assert_eq!(names(&tester), vec!["a", "guarded"]);
    assert!(navigator.pop(&mut tester));
    assert_eq!(take(&log), vec!["invoked true"]);
    assert_eq!(names(&tester), vec!["a"]);
}

#[test]
fn will_pop_scope_answers_maybe_pop() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    let allow = Rc::new(std::cell::Cell::new(false));
    let a = allow.clone();
    let guarded = PageRoute::new(move |_| {
        let a = a.clone();
        WillPopScope::new(move |_| a.get(), SizedBox::expand()).into_widget()
    })
    .name("guarded");
    navigator.push(&mut tester, guarded, None);
    tester.pump_and_settle().unwrap();
    assert!(navigator.maybe_pop(&mut tester));
    assert_eq!(names(&tester), vec!["a", "guarded"]);
    allow.set(true);
    assert!(navigator.maybe_pop(&mut tester));
    assert_eq!(names(&tester), vec!["a"]);
}

fn dialog(dismissible: bool, n: u8) -> RawDialogRoute {
    RawDialogRoute::new(move |_| {
        crate::Center::new()
            .child(ColoredBox::new(color(n)).child(SizedBox::new(100.0, 100.0)))
            .into_widget()
    })
    .barrier_dismissible(dismissible)
    .settings(RouteSettings::named(format!("dialog {n}")))
}

#[test]
fn escape_pops_a_dismissible_dialog_but_not_a_page() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    navigator.push(&mut tester, route("b", 2, &log, &values), None);
    tester.pump_and_settle().unwrap();
    tester.send_key_down_up(LogicalKey::Escape);
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a", "b"]);

    navigator.push(&mut tester, dialog(false, 3), None);
    tester.pump_and_settle().unwrap();
    tester.send_key_down_up(LogicalKey::Escape);
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a", "b", "dialog 3"]);
    navigator.pop(&mut tester);
    tester.pump_and_settle().unwrap();

    navigator.push(&mut tester, dialog(true, 4), None);
    tester.pump_and_settle().unwrap();
    tester.send_key_down_up(LogicalKey::Escape);
    assert_eq!(names(&tester), vec!["a", "b"]);
    tester.pump_and_settle().unwrap();
    assert_eq!(painted_colors(&tester), vec![color(2)]);
}

#[test]
fn barrier_tap_dismisses_only_a_dismissible_dialog() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    navigator.push(&mut tester, dialog(false, 3), None);
    tester.pump_and_settle().unwrap();
    tester.tap_at(Offset::new(10.0, 10.0));
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a", "dialog 3"]);
    // A tap on the dialog itself does not reach the barrier.
    navigator.pop(&mut tester);
    tester.pump_and_settle().unwrap();
    navigator.push(&mut tester, dialog(true, 4), None);
    tester.pump_and_settle().unwrap();
    tester.tap_at(Offset::new(400.0, 300.0));
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a", "dialog 4"]);
    tester.tap_at(Offset::new(10.0, 10.0));
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a"]);
}

#[test]
fn focus_returns_to_the_previous_route_after_pop() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let node = tester
        .state::<PageState, _>(page_element(&tester, 1), |s| s.focus)
        .flatten()
        .unwrap();
    node.request_focus(&mut tester);
    tester.pump().unwrap();
    assert!(node.has_primary_focus(&tester));
    let navigator = nav(&tester);
    navigator.push(&mut tester, route("b", 2, &log, &values), None);
    tester.pump_and_settle().unwrap();
    assert!(!node.has_focus(&tester), "the new route's scope took focus");
    let b_node = tester
        .state::<PageState, _>(page_element(&tester, 2), |s| s.focus)
        .flatten()
        .unwrap();
    b_node.request_focus(&mut tester);
    tester.pump().unwrap();
    assert!(b_node.has_primary_focus(&tester));
    navigator.pop(&mut tester);
    tester.pump_and_settle().unwrap();
    assert!(node.has_primary_focus(&tester));
}

/// Logs observer calls.
struct Observer(Log);

fn describe(route: &RouteRef) -> String {
    route.name().unwrap_or("?").to_owned()
}

fn describe_opt(route: Option<&RouteRef>) -> String {
    route.map_or_else(|| "-".to_owned(), describe)
}

impl NavigatorObserver for Observer {
    fn did_push(&self, _cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        push(
            &self.0,
            format!("push {} over {}", describe(route), describe_opt(previous)),
        );
    }

    fn did_pop(&self, _cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        push(
            &self.0,
            format!("pop {} to {}", describe(route), describe_opt(previous)),
        );
    }

    fn did_remove(&self, _cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        push(
            &self.0,
            format!("remove {} above {}", describe(route), describe_opt(previous)),
        );
    }

    fn did_replace(&self, _cx: &mut EventCx<'_>, new_route: Option<&RouteRef>, old_route: Option<&RouteRef>) {
        push(
            &self.0,
            format!(
                "replace {} with {}",
                describe_opt(old_route),
                describe_opt(new_route)
            ),
        );
    }
}

#[test]
fn observers_see_history_changes_in_order() {
    let (log, values, calls) = (new_log(), new_log(), new_log());
    let mut tester = WidgetTester::new();
    tester
        .pump_widget(app(Navigator::new()
            .initial_route(route("a", 1, &log, &values))
            .observer(Observer(calls.clone()))))
        .unwrap();
    assert_eq!(take(&calls), vec!["push a over -"]);
    let navigator = nav(&tester);
    navigator.push(&mut tester, route("b", 2, &log, &values), None);
    let c = navigator
        .push(&mut tester, route("c", 3, &log, &values), None)
        .unwrap();
    navigator.pop(&mut tester);
    navigator.push(&mut tester, route("d", 4, &log, &values), None);
    navigator.push_replacement(&mut tester, route("e", 5, &log, &values), None, None);
    let b = navigator.routes(&tester)[1].id;
    navigator.remove_route(&mut tester, b);
    navigator.push_and_remove_until(&mut tester, route("f", 6, &log, &values), None, |_| false);
    assert_eq!(
        take(&calls),
        vec![
            "push b over a",
            "push c over b",
            "pop c to b",
            "push d over b",
            "replace d with e",
            "remove b above a",
            "push f over e",
            "remove e above a",
            "remove a above -",
        ]
    );
    assert!(!navigator.remove_route(&mut tester, c), "c is gone");
    assert_eq!(names(&tester), vec!["f"]);
    tester.pump_and_settle().unwrap();
    assert_eq!(tester.find_by_type::<Page>().len(), 1);
}

#[test]
fn popping_the_last_route_is_refused() {
    let (log, values) = (new_log(), new_log());
    let mut tester = setup(&log, &values);
    let navigator = nav(&tester);
    assert!(!navigator.can_pop(&tester));
    assert!(!navigator.pop(&mut tester));
    assert!(!navigator.maybe_pop(&mut tester));
    tester.send_key_down_up(LogicalKey::Escape);
    tester.pump_and_settle().unwrap();
    assert_eq!(names(&tester), vec!["a"]);
}

#[test]
fn modal_route_of_reports_the_enclosing_route() {
    let seen = new_log();
    let s = seen.clone();
    let route = PageRoute::new(move |cx| {
        let data = ModalRoute::of(cx).unwrap();
        push(
            &s,
            format!(
                "{} {} {}",
                data.settings.name.unwrap_or_default(),
                data.is_current,
                data.animation
            ),
        );
        SizedBox::expand().into_widget()
    })
    .name("x");
    let mut tester = WidgetTester::new();
    tester
        .pump_widget(app(Navigator::new().initial_route(route)))
        .unwrap();
    assert_eq!(take(&seen), vec!["x true 1"]);
    let navigator = nav(&tester);
    navigator.push(
        &mut tester,
        PageRoute::new(|_| SizedBox::expand().into_widget()),
        None,
    );
    tester.pump_and_settle().unwrap();
    // The page depends on the route, so it rebuilt as the route above
    // animated in (its secondary animation changed).
    let seen = take(&seen);
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|e| e == "x false 1"), "{seen:?}");
}

#[test]
fn page_transitions_have_flutter_values() {
    let (offset, opacity) = crate::fade_upwards_values(0.5);
    assert!((offset.dy - 0.25 * (1.0 - 0.774_6)).abs() < 2e-3);
    assert!(
        (opacity - molt_animation::Curve::transform(&molt_animation::curves::EASE_IN, 0.5)).abs() < 1e-12
    );
    assert_eq!(crate::fade_upwards_values(1.0), (Offset::ZERO, 1.0));
    let (primary, secondary) = crate::cupertino_values(1.0, 1.0);
    assert_eq!(primary, Offset::ZERO);
    assert!((secondary.dx + 1.0 / 3.0).abs() < 1e-12);
    assert_eq!(
        crate::cupertino_values(0.0, 0.0),
        (Offset::new(1.0, 0.0), Offset::new(-0.0, 0.0))
    );
    assert_eq!(
        PageTransition::Cupertino.default_duration(),
        Duration::from_millis(500)
    );
    assert_eq!(
        PageTransition::FadeUpwards.default_duration(),
        Duration::from_millis(300)
    );
}

#[test]
fn popup_menu_position_table() {
    let screen = Size::new(800.0, 600.0);
    let child = Size::new(200.0, 300.0);
    // (button rect as left, top, right, bottom; selected; direction) ->
    // menu origin.
    let cases: [(RelativeRect, Option<usize>, TextDirection, Offset); 7] = [
        // Closer to the left: grows right from the button's left edge.
        (
            RelativeRect::from_ltrb(100.0, 50.0, 600.0, 520.0),
            None,
            TextDirection::Ltr,
            Offset::new(100.0, 50.0),
        ),
        // Closer to the right: grows left, aligned to the right edge.
        (
            RelativeRect::from_ltrb(600.0, 50.0, 100.0, 520.0),
            None,
            TextDirection::Ltr,
            Offset::new(500.0, 50.0),
        ),
        // Centered: reading direction decides.
        (
            RelativeRect::from_ltrb(350.0, 50.0, 350.0, 520.0),
            None,
            TextDirection::Ltr,
            Offset::new(350.0, 50.0),
        ),
        (
            RelativeRect::from_ltrb(350.0, 50.0, 350.0, 520.0),
            None,
            TextDirection::Rtl,
            Offset::new(250.0, 50.0),
        ),
        // Too low: pushed up to 8 px from the bottom.
        (
            RelativeRect::from_ltrb(10.0, 500.0, 750.0, 60.0),
            None,
            TextDirection::Ltr,
            Offset::new(10.0, 292.0),
        ),
        // Too far left: pushed to 8 px from the left; too high: 8 px from top.
        (
            RelativeRect::from_ltrb(2.0, -40.0, 790.0, 600.0),
            None,
            TextDirection::Ltr,
            Offset::new(8.0, 8.0),
        ),
        // Selected item 2 (heights 40, 50, 60) centered on a 40 px button
        // at y 300: 300 + 20 - (8 + 40 + 50 + 30) = 192.
        (
            RelativeRect::from_ltrb(100.0, 300.0, 600.0, 260.0),
            Some(2),
            TextDirection::Ltr,
            Offset::new(100.0, 192.0),
        ),
    ];
    for (position, selected, direction, expected) in cases {
        let mut layout = PopupMenuLayout::new(position);
        layout.item_heights = vec![40.0, 50.0, 60.0];
        layout.selected_index = selected;
        layout.text_direction = direction;
        assert_eq!(layout.position_for_child(screen, child), expected, "{position:?}");
    }
    let mut padded = PopupMenuLayout::new(RelativeRect::from_ltrb(0.0, 0.0, 790.0, 590.0));
    padded.padding = EdgeInsets {
        left: 10.0,
        top: 24.0,
        right: 0.0,
        bottom: 0.0,
    };
    assert_eq!(padded.position_for_child(screen, child), Offset::new(18.0, 32.0));
    assert_eq!(
        padded.constraints_for_child(BoxConstraints::tight(screen)),
        BoxConstraints::new(0.0, 800.0 - 26.0, 0.0, 600.0 - 40.0)
    );
}
