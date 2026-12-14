//! `MaterialApp` routes, `MaterialPageRoute`, the implied back button and
//! dialogs: routes, transitions, focus and exact layout.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, drawn, same_color};
use molt_core::{Offset, Rect};
use molt_material::{
    AlertDialog, AppBar, ColorScheme, Dialog, Icon, IconButton, Icons, MaterialApp, MaterialPageRoute,
    Scaffold, SimpleDialog, SimpleDialogOption, TextButton, dialog_transition_values, show_dialog,
    zoom_enter_values,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    FadeTransition, LogicalKey, Navigator, NavigatorHandle, NavigatorObserver, RouteRef, ScaleTransition,
    SizedBox, Text, Widget,
};

fn navigator(t: &WidgetTester) -> NavigatorHandle {
    Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap()
}

fn page(title: &str) -> Widget {
    use molt_widgets::IntoWidget;
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new(title.to_owned())))
        .body(SizedBox::expand())
        .into_widget()
}

fn routed_app() -> MaterialApp {
    MaterialApp::routed()
        .route("/", |_| page("Home"))
        .route("/a", |_| page("A"))
        .route("/a/b", |_| page("B"))
}

#[test]
fn home_is_the_first_route_without_back_button() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(page("Home"))).unwrap();
    let nav = navigator(&t);
    assert_eq!(nav.routes(&t).len(), 1);
    assert_eq!(nav.routes(&t)[0].name(), Some("/"));
    assert!(t.find_by_type::<IconButton>().is_empty());
}

#[test]
fn named_routes_push_with_back_button_and_pop() {
    let mut t = WidgetTester::new();
    t.pump_widget(routed_app()).unwrap();
    let nav = navigator(&t);
    nav.push_named(&mut t, "/a", None, None).unwrap();
    t.pump_and_settle().unwrap();
    assert_eq!(nav.routes(&t).len(), 2);
    assert_eq!(t.find_text("A").len(), 1);
    // The implied back button sits in the 56 wide leading slot of the
    // 64 tall toolbar: a 48 x 48 icon button centered in it.
    let buttons = t.find_by_type::<IconButton>();
    assert_eq!(buttons.len(), 1);
    assert_eq!(t.rect(buttons[0]).unwrap(), Rect::from_ltwh(4.0, 8.0, 48.0, 48.0));
    t.tap(buttons[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(nav.routes(&t).len(), 1);
    assert!(t.find_text("A").is_empty());
}

#[test]
fn initial_route_stacks_its_parents() {
    let mut t = WidgetTester::new();
    t.pump_widget(routed_app().initial_route("/a/b")).unwrap();
    let names: Vec<_> = navigator(&t)
        .routes(&t)
        .iter()
        .map(|r| r.name().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["/", "/a", "/a/b"]);
    // A route name that does not resolve starts at `/` alone.
    let mut t = WidgetTester::new();
    t.pump_widget(routed_app().initial_route("/x/y")).unwrap();
    assert_eq!(navigator(&t).routes(&t).len(), 1);
}

#[test]
fn on_generate_route_and_observers() {
    struct Log(Rc<RefCell<Vec<String>>>);
    impl NavigatorObserver for Log {
        fn did_push(&self, _: &mut molt_widgets::EventCx<'_>, route: &RouteRef, _: Option<&RouteRef>) {
            self.0
                .borrow_mut()
                .push(format!("push {}", route.name().unwrap_or("?")));
        }
        fn did_pop(&self, _: &mut molt_widgets::EventCx<'_>, route: &RouteRef, _: Option<&RouteRef>) {
            self.0
                .borrow_mut()
                .push(format!("pop {}", route.name().unwrap_or("?")));
        }
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    let app = MaterialApp::new(page("Home"))
        .on_generate_route(|s| {
            let name = s.name.clone()?;
            name.starts_with("/item/").then(|| {
                let title = name.clone();
                Rc::new(MaterialPageRoute::new(move |_| page(&title)).settings(s.clone()))
                    as Rc<dyn molt_widgets::Route>
            })
        })
        .navigator_observer(Log(Rc::clone(&log)));
    let mut t = WidgetTester::new();
    t.pump_widget(app).unwrap();
    let nav = navigator(&t);
    assert!(nav.push_named(&mut t, "/missing", None, None).is_none());
    nav.push_named(&mut t, "/item/7", None, None).unwrap();
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_text("/item/7").len(), 1);
    nav.pop(&mut t);
    t.pump_and_settle().unwrap();
    let log = log.borrow();
    assert!(log.contains(&"push /item/7".to_owned()), "{log:?}");
    assert!(log.contains(&"pop /item/7".to_owned()), "{log:?}");
}

#[test]
fn page_route_zooms_in() {
    let mut t = WidgetTester::new();
    t.pump_widget(routed_app()).unwrap();
    navigator(&t).push_named(&mut t, "/a", None, None).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(150)).unwrap();
    // Halfway: the new page's inner scale and opacity follow the zoom
    // curves at 0.5.
    let (scale, opacity) = zoom_enter_values(0.5, false);
    let scales: Vec<f64> = t
        .find_by_type::<ScaleTransition>()
        .into_iter()
        .filter_map(|e| {
            t.owner()
                .widget(e)?
                .downcast_ref::<ScaleTransition>()
                .map(|w| w.scale)
        })
        .collect();
    assert!(
        scales.iter().any(|s| (s - scale).abs() < 1e-9),
        "{scales:?} vs {scale}"
    );
    let opacities: Vec<f64> = t
        .find_by_type::<FadeTransition>()
        .into_iter()
        .filter_map(|e| {
            t.owner()
                .widget(e)?
                .downcast_ref::<FadeTransition>()
                .map(|w| w.opacity)
        })
        .collect();
    assert!(
        opacities.iter().any(|o| (o - opacity).abs() < 1e-9),
        "{opacities:?} vs {opacity}"
    );
    t.pump_and_settle().unwrap();
}

fn alert() -> Widget {
    use molt_widgets::IntoWidget;
    AlertDialog::new()
        .title(Text::new("Title"))
        .content(Text::new("Body"))
        .actions([
            TextButton::new(Text::new("Cancel"))
                .on_pressed(|_| {})
                .into_widget(),
            TextButton::new(Text::new("OK")).on_pressed(|_| {}).into_widget(),
        ])
        .into_widget()
}

/// The rect of the dialog's `Material`.
fn dialog_box(t: &WidgetTester) -> Rect {
    let dialog = t.find_by_type::<Dialog>()[0];
    let material = t
        .find_by_type::<molt_material::Material>()
        .into_iter()
        .find(|m| t.owner().descendants(dialog).contains(m))
        .unwrap();
    t.rect(material).unwrap()
}

fn open_alert(t: &mut WidgetTester, result: Option<Rc<Cell<Option<i32>>>>) {
    let nav = navigator(t);
    let on_result = result.map(|cell| {
        Rc::new(
            move |_: &mut molt_widgets::EventCx<'_>, value: Option<Rc<dyn std::any::Any>>| {
                cell.set(value.and_then(|v| v.downcast_ref::<i32>().copied()));
            },
        ) as molt_widgets::RouteResultCallback
    });
    show_dialog(t, nav, |_| alert(), on_result).unwrap();
}

#[test]
fn alert_dialog_layout() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(page("Home"))).unwrap();
    open_alert(&mut t, None);
    t.pump_and_settle().unwrap();
    let dialog = dialog_box(&t);
    // 24 + 32 (headline small) + 16 + 20 (body medium) + 24 + 48 (buttons
    // with their padded tap targets) + 24 = 188 tall; the minimum width,
    // 280; centered in 800 x 600.
    assert_eq!(dialog, Rect::from_ltwh(260.0, 206.0, 280.0, 188.0));
    let title = t.rect(t.find_text("Title")[0]).unwrap();
    assert_eq!((title.left, title.top), (284.0, 230.0));
    let body = t.rect(t.find_text("Body")[0]).unwrap();
    assert_eq!((body.left, body.top), (284.0, 278.0));
    // The actions end 24 from the right edge, 8 apart.
    let ok = t.rect(t.find_by_type::<TextButton>()[1]).unwrap();
    let cancel = t.rect(t.find_by_type::<TextButton>()[0]).unwrap();
    assert_eq!(ok.right, 540.0 - 24.0);
    assert_eq!(ok.left - cancel.right, 8.0);
    assert_eq!(ok.bottom, 394.0 - 24.0);
    let ops = drawn(&t);
    // The barrier (black 54 %) and the 28-rounded surface container high box.
    assert!(ops.iter().any(|d| matches!(d, Drawn::Rect(r, p)
        if *r == Rect::from_ltwh(0.0, 0.0, 800.0, 600.0) && p.color.a > 0.5 && p.color.a < 0.56)));
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == dialog && r.top_left.x == 28.0 && same_color(p.color, s.surface_container_high))));
}

#[test]
fn dialog_scales_and_fades_in() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(page("Home"))).unwrap();
    open_alert(&mut t, None);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(75)).unwrap();
    let (scale, opacity) = dialog_transition_values(0.5);
    let dialog = t.find_by_type::<Dialog>()[0];
    let scale_el = t
        .find_by_type::<ScaleTransition>()
        .into_iter()
        .rfind(|e| t.owner().descendants(*e).contains(&dialog))
        .unwrap();
    let w = t
        .owner()
        .widget(scale_el)
        .unwrap()
        .downcast_ref::<ScaleTransition>()
        .unwrap();
    assert!((w.scale - scale).abs() < 1e-9);
    let fade_el = t
        .find_by_type::<FadeTransition>()
        .into_iter()
        .rfind(|e| t.owner().descendants(*e).contains(&dialog))
        .unwrap();
    let w = t
        .owner()
        .widget(fade_el)
        .unwrap()
        .downcast_ref::<FadeTransition>()
        .unwrap();
    assert!((w.opacity - opacity).abs() < 1e-9);
    assert_eq!(dialog_transition_values(0.0), (0.9, 0.0));
    assert_eq!(dialog_transition_values(1.0), (1.0, 1.0));
    t.pump_and_settle().unwrap();
}

#[test]
fn dialog_dismisses_on_barrier_and_escape() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(page("Home"))).unwrap();
    let result = Rc::new(Cell::new(Some(1)));
    open_alert(&mut t, Some(Rc::clone(&result)));
    t.pump_and_settle().unwrap();
    // Tapping inside the dialog does nothing; tapping the barrier pops.
    t.tap_at(Offset::new(300.0, 300.0));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<Dialog>().len(), 1);
    t.tap_at(Offset::new(20.0, 20.0));
    t.pump_and_settle().unwrap();
    assert!(t.find_by_type::<Dialog>().is_empty());
    assert_eq!(result.get(), None);
    open_alert(&mut t, None);
    t.pump_and_settle().unwrap();
    assert!(t.send_key_down_up(LogicalKey::Escape));
    t.pump_and_settle().unwrap();
    assert!(t.find_by_type::<Dialog>().is_empty());
}

#[test]
fn dialog_traps_focus_and_returns_a_result() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(page("Home"))).unwrap();
    let result = Rc::new(Cell::new(None));
    let nav = navigator(&t);
    let on_result = {
        let result = Rc::clone(&result);
        Rc::new(
            move |_: &mut molt_widgets::EventCx<'_>, value: Option<Rc<dyn std::any::Any>>| {
                result.set(value.and_then(|v| v.downcast_ref::<i32>().copied()));
            },
        ) as molt_widgets::RouteResultCallback
    };
    show_dialog(
        &mut t,
        nav,
        move |_| {
            use molt_widgets::IntoWidget;
            SimpleDialog::new([
                SimpleDialogOption::new(Text::new("One"))
                    .on_pressed(move |cx| {
                        nav.pop_with(cx, 1_i32);
                    })
                    .into_widget(),
                SimpleDialogOption::new(Text::new("Two"))
                    .on_pressed(move |cx| {
                        nav.pop_with(cx, 2_i32);
                    })
                    .into_widget(),
            ])
            .title(Text::new("Pick"))
            .into_widget()
        },
        Some(on_result),
    );
    t.pump_and_settle().unwrap();
    // Tab cycles through the two options only (closed loop in the route).
    for _ in 0..5 {
        assert!(t.send_key_down_up(LogicalKey::Tab));
        t.pump().unwrap();
    }
    // Five tabs from nothing focused: One, Two, One, Two, One.
    assert!(t.send_key_down_up(LogicalKey::Enter));
    t.pump_and_settle().unwrap();
    assert_eq!(result.get(), Some(1));
    assert!(t.find_by_type::<SimpleDialog>().is_empty());
}

#[test]
fn back_button_closes_fullscreen_dialog_with_cross() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(page("Home"))).unwrap();
    let nav = navigator(&t);
    nav.push(
        &mut t,
        MaterialPageRoute::new(|_| page("Edit")).fullscreen_dialog(true),
        None,
    );
    t.pump_and_settle().unwrap();
    let icons: Vec<_> = t
        .find_by_type::<Icon>()
        .into_iter()
        .filter_map(|e| {
            t.owner()
                .widget(e)?
                .downcast_ref::<Icon>()
                .map(|i| (*i.icon).clone())
        })
        .collect();
    assert_eq!(icons, [Icons::close()]);
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(nav.routes(&t).len(), 1);
}
