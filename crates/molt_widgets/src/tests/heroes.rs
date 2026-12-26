//! Hero flights: exact rects at 0, 50 and 100% of a push and a pop,
//! placeholders, mismatched tags, the controller scope, custom tweens and
//! user gesture pops.

use std::time::Duration;

use molt_animation::Curve;
use molt_animation::curves::FAST_OUT_SLOW_IN;
use molt_core::{Alignment, EdgeInsets, Rect};

use crate::heroes::HeroFlightWidget;
use crate::testing::WidgetTester;
use crate::{
    Align, ColoredBox, EventCx, Hero, HeroController, HeroControllerScope, HeroState, IntoWidget, Key,
    Navigator, NavigatorHandle, Padding, PageRoute, PageTransition, SizedBox, StateHandle, Widget,
};

const FROM: Rect = Rect::from_ltwh(10.0, 20.0, 40.0, 40.0);
const TO: Rect = Rect::from_ltwh(700.0, 540.0, 100.0, 60.0);

fn hero(tag: &'static str, width: f64, height: f64) -> Widget {
    Hero::new(
        Key::value(tag),
        SizedBox::from_options(Some(width), Some(height)).child(ColoredBox::new(molt_core::Color::RED)),
    )
    .into_widget()
}

/// The first page: a 40 x 40 hero tagged `tag` at 10, 20.
fn first_page(tag: &'static str) -> Widget {
    Align::new(Alignment::TOP_LEFT)
        .child(Padding::new(EdgeInsets::ltrb(10.0, 20.0, 0.0, 0.0)).child(hero(tag, 40.0, 40.0)))
        .into_widget()
}

/// A 400 ms route whose page slides by its animation (so the page moves
/// while heroes fly) with a 100 x 60 hero tagged `tag` at the bottom right.
fn second_route(tag: &'static str) -> PageRoute {
    PageRoute::new(move |_| {
        Align::new(Alignment::BOTTOM_RIGHT)
            .child(hero(tag, 100.0, 60.0))
            .into_widget()
    })
    .duration(Duration::from_millis(400))
    .transition(PageTransition::custom(|_, a, _, child| {
        crate::FractionalTranslation::new(molt_core::Offset::new(1.0 - a, 0.0))
            .child(child)
            .into_widget()
    }))
}

fn navigator(tag: &'static str) -> Navigator {
    Navigator::new().initial_route(PageRoute::new(move |_| first_page(tag)))
}

fn nav(t: &WidgetTester) -> NavigatorHandle {
    let e = t.find_by_type::<Navigator>()[0];
    Navigator::of_element(t, e).unwrap()
}

fn flight_rect(t: &WidgetTester) -> Option<Rect> {
    let flights = t.find_by_type::<HeroFlightWidget>();
    assert!(flights.len() <= 1, "{flights:?}");
    flights.first().map(|&e| t.global_rect(e).unwrap())
}

fn close_rect(a: Rect, b: Rect) -> bool {
    [
        (a.left, b.left),
        (a.top, b.top),
        (a.right, b.right),
        (a.bottom, b.bottom),
    ]
    .iter()
    .all(|(x, y)| (x - y).abs() < 1e-6)
}

/// The heroes, first route's first, with whether each is a placeholder.
fn in_flight(t: &WidgetTester) -> Vec<bool> {
    t.find_by_type::<Hero>()
        .into_iter()
        .map(|e| {
            StateHandle::<HeroState>::new(e)
                .read(t, HeroState::is_in_flight)
                .unwrap()
        })
        .collect()
}

fn push_second(t: &mut WidgetTester, tag: &'static str) {
    let nav = nav(t);
    nav.push(&mut EventCx::new(t.owner_mut()), second_route(tag), None);
}

#[test]
fn a_push_flies_the_hero_along_the_curved_rect_tween() {
    let mut t = WidgetTester::new();
    t.pump_widget(navigator("h").observer(HeroController::new()))
        .unwrap();
    push_second(&mut t, "h");
    t.pump().unwrap();
    let start = flight_rect(&t).expect("a flight");
    assert!(close_rect(start, FROM), "{start:?}");
    assert_eq!(in_flight(&t), [true, true], "both heroes are placeholders");
    // The placeholders keep their size in both routes.
    let heroes = t.find_by_type::<Hero>();
    assert_eq!(t.size(heroes[0]).unwrap(), FROM.size());
    assert_eq!(t.size(heroes[1]).unwrap(), TO.size());

    t.pump_duration(Duration::from_millis(200)).unwrap();
    let mid = flight_rect(&t).unwrap();
    let curved = FAST_OUT_SLOW_IN.transform(0.5);
    assert!(
        close_rect(mid, Rect::lerp(FROM, TO, curved)),
        "{mid:?} at {curved}"
    );
    // By hand: fastOutSlowIn(0.5) is 0.77558, so the left edge is
    // 10 + 690 * 0.77558 = 545.15 and the width 40 + 60 * 0.77558 = 86.53.
    assert!((curved - 0.775_58).abs() < 1e-5, "{curved}");
    assert!((mid.left - 545.150_53).abs() < 1e-3, "{mid:?}");
    assert!((mid.width() - 86.534_83).abs() < 1e-3, "{mid:?}");

    t.pump_duration(Duration::from_millis(200)).unwrap();
    assert_eq!(flight_rect(&t), None, "the flight ended at 100%");
    assert_eq!(in_flight(&t), [true, false], "the covered hero stays hidden");
    let shown = t.find_by_type::<Hero>()[1];
    assert!(close_rect(t.global_rect(shown).unwrap(), TO));
}

#[test]
fn a_pop_flies_back_from_the_popped_route() {
    let mut t = WidgetTester::new();
    t.pump_widget(navigator("h").observer(HeroController::new()))
        .unwrap();
    push_second(&mut t, "h");
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(400)).unwrap();
    assert_eq!(flight_rect(&t), None);

    let handle = nav(&t);
    assert!(handle.pop(&mut EventCx::new(t.owner_mut())));
    t.pump().unwrap();
    let start = flight_rect(&t).expect("a flight");
    assert!(close_rect(start, TO), "{start:?}");
    assert_eq!(in_flight(&t), [true, true]);
    t.pump_duration(Duration::from_millis(200)).unwrap();
    let mid = flight_rect(&t).unwrap();
    let curved = FAST_OUT_SLOW_IN.transform(0.5);
    assert!(close_rect(mid, Rect::lerp(TO, FROM, curved)), "{mid:?}");
    t.pump_duration(Duration::from_millis(200)).unwrap();
    assert_eq!(flight_rect(&t), None);
    // The route is disposed once its animation reports dismissed.
    t.pump_duration(Duration::from_millis(1)).unwrap();
    let heroes = t.find_by_type::<Hero>();
    assert_eq!(heroes.len(), 1, "the popped route is gone");
    assert_eq!(in_flight(&t), [false], "the hero below shows again");
    assert!(close_rect(t.global_rect(heroes[0]).unwrap(), FROM));
}

#[test]
fn mismatched_tags_and_missing_controllers_do_not_fly() {
    let mut t = WidgetTester::new();
    t.pump_widget(navigator("h").observer(HeroController::new()))
        .unwrap();
    push_second(&mut t, "other");
    t.pump().unwrap();
    assert_eq!(flight_rect(&t), None);
    assert_eq!(in_flight(&t), [false, false]);

    let mut t = WidgetTester::new();
    t.pump_widget(navigator("h")).unwrap();
    push_second(&mut t, "h");
    t.pump().unwrap();
    assert_eq!(flight_rect(&t), None, "no controller, no flight");
}

#[test]
fn a_controller_scope_serves_the_navigator_below() {
    let mut t = WidgetTester::new();
    t.pump_widget(HeroControllerScope::new(HeroController::new(), navigator("h")))
        .unwrap();
    push_second(&mut t, "h");
    t.pump().unwrap();
    assert!(close_rect(flight_rect(&t).unwrap(), FROM));
}

#[test]
fn custom_tweens_shuttles_and_user_gesture_pops() {
    // A controller tween that holds the source rect until the end.
    let mut t = WidgetTester::new();
    let controller = HeroController::with_create_rect_tween(|from, to| {
        std::rc::Rc::new(move |v| if v < 1.0 { from } else { to })
    });
    t.pump_widget(navigator("h").observer(controller)).unwrap();
    push_second(&mut t, "h");
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(200)).unwrap();
    assert!(close_rect(flight_rect(&t).unwrap(), FROM));
    t.pump_duration(Duration::from_millis(200)).unwrap();

    // A pop during a user gesture flies only heroes that opt in.
    let handle = nav(&t);
    handle.did_start_user_gesture(t.owner_mut());
    assert!(handle.is_user_gesture_in_progress(&t));
    assert!(handle.pop(&mut EventCx::new(t.owner_mut())));
    t.pump().unwrap();
    assert_eq!(flight_rect(&t), None);
    handle.did_stop_user_gesture(t.owner_mut());

    // A shuttle builder replaces what flies.
    let mut t = WidgetTester::new();
    let route = PageRoute::new(|_| {
        Align::new(Alignment::BOTTOM_RIGHT)
            .child(
                Hero::new(Key::value("h"), SizedBox::from_options(Some(100.0), Some(60.0)))
                    .flight_shuttle_builder(|_, _, _, _, _| {
                        SizedBox::expand().into_widget().with_key(Key::value("shuttle"))
                    }),
            )
            .into_widget()
    })
    .duration(Duration::from_millis(400));
    t.pump_widget(navigator("h").observer(HeroController::new()))
        .unwrap();
    let handle = nav(&t);
    handle.push(&mut EventCx::new(t.owner_mut()), route, None);
    t.pump().unwrap();
    let shuttle = t.find_by_key(&Key::value("shuttle"));
    assert_eq!(shuttle.len(), 1);
    assert!(close_rect(t.global_rect(shuttle[0]).unwrap(), FROM));
}
