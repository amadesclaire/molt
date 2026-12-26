//! Snack bars, banners, popup menus, tooltips, drawers and bottom sheets:
//! exact layout, timing, gestures and keys.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, drawn, same_color};
use molt_core::{Offset, Rect, Size};
use molt_material::{
    AppBar, BottomSheet, ColorScheme, DRAWER_SCRIM_COLOR, Drawer, FloatingActionButton, Icon, IconButton,
    Icons, MaterialApp, MaterialBanner, ModalBottomSheetRoute, NavigationBar, NavigationDestination,
    PopupMenuButton, PopupMenuDivider, PopupMenuEntry, PopupMenuItem, Scaffold, ScaffoldHandle,
    ScaffoldMessenger, ScaffoldMessengerHandle, SnackBar, SnackBarAction, SnackBarBehavior,
    SnackBarClosedReason, TextButton, Tooltip, TooltipState, bottom_sheet_should_dismiss,
    popup_menu_transition_values, position_dependent_box, show_modal_bottom_sheet,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{IntoWidget, LogicalKey, Navigator, NavigatorHandle, SizedBox, Text, Widget};

fn navigator(t: &WidgetTester) -> NavigatorHandle {
    Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap()
}

fn messenger(t: &WidgetTester) -> ScaffoldMessengerHandle {
    ScaffoldMessenger::of_element(t.owner(), t.find_by_type::<ScaffoldMessenger>()[0]).unwrap()
}

fn scaffold(t: &WidgetTester) -> ScaffoldHandle {
    Scaffold::of_element(t.owner(), t.find_by_type::<Scaffold>()[0]).unwrap()
}

fn rect_of<W: 'static>(t: &WidgetTester, index: usize) -> Rect {
    t.rect(t.find_by_type::<W>()[index]).unwrap()
}

fn fab() -> Widget {
    FloatingActionButton::new(Icon::new(Icons::add()))
        .on_pressed(|_| {})
        .into_widget()
}

fn scaffold_app() -> Widget {
    MaterialApp::new(
        Scaffold::new()
            .body(SizedBox::expand())
            .floating_action_button(fab()),
    )
    .into_widget()
}

/// The `Material` of the snack bar.
fn snack_rect(t: &WidgetTester) -> Rect {
    let snack = t.find_by_type::<SnackBar>()[0];
    let material = t
        .find_by_type::<molt_material::Material>()
        .into_iter()
        .find(|m| t.owner().descendants(snack).contains(m))
        .unwrap();
    t.rect(material).unwrap()
}

// ---------------------------------------------------------------------------
// Snack bars.

#[test]
fn fixed_snack_bar_pushes_the_fab_up() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).top, 600.0 - 16.0 - 56.0);
    messenger(&t).show_snack_bar(&mut t, SnackBar::new(Text::new("Saved")));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    // 14 + 20 (one line of body medium) + 14 = 48 tall, full width, at
    // the bottom; the button moves up to 16 above it.
    assert_eq!(snack_rect(&t), Rect::from_ltwh(0.0, 552.0, 800.0, 48.0));
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).top, 552.0 - 16.0 - 56.0);
    let ops = drawn(&t);
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 552.0, 800.0, 48.0) && same_color(p.color, s.inverse_surface))));
    // Text starts 16 in, in on-inverse-surface.
    let text = rect_of::<Text>(&t, 0);
    assert_eq!((text.left, text.top), (16.0, 566.0));
}

#[test]
fn snack_bar_grows_in_with_fast_out_slow_in() {
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    messenger(&t).show_snack_bar(&mut t, SnackBar::new(Text::new("Saved")));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(125)).unwrap();
    let (factor, _) = molt_material::snack_bar_transition_values(SnackBarBehavior::Fixed, 0.5, false);
    let visible = 48.0 * factor;
    let snack = rect_of::<SnackBar>(&t, 0);
    assert!(
        (snack.height() - visible).abs() < 1e-6,
        "{} vs {visible}",
        snack.height()
    );
    assert!((rect_of::<FloatingActionButton>(&t, 0).top - (600.0 - visible - 72.0)).abs() < 1e-6);
}

#[test]
fn floating_snack_bar_sits_above_the_fab() {
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    messenger(&t).show_snack_bar(
        &mut t,
        SnackBar::new(Text::new("Saved")).behavior(SnackBarBehavior::Floating),
    );
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    // The button stays; the bar's bottom margin (10) rests on its top.
    let fab_top = 600.0 - 16.0 - 56.0;
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).top, fab_top);
    assert_eq!(
        snack_rect(&t),
        Rect::from_ltwh(15.0, fab_top - 10.0 - 48.0, 770.0, 48.0)
    );
    let ops = drawn(&t);
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, _)
        if r.rect == snack_rect(&t) && r.top_left.x == 4.0)));
}

#[test]
fn snack_bar_sits_above_the_navigation_bar() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new()
            .body(SizedBox::expand())
            .floating_action_button(fab())
            .bottom_navigation_bar(NavigationBar::new(vec![
                NavigationDestination::new(Icon::new(Icons::home()), "Home"),
                NavigationDestination::new(Icon::new(Icons::star()), "Star"),
            ])),
    ))
    .unwrap();
    messenger(&t).show_snack_bar(&mut t, SnackBar::new(Text::new("Saved")));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    assert_eq!(snack_rect(&t), Rect::from_ltwh(0.0, 520.0 - 48.0, 800.0, 48.0));
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).top, 472.0 - 16.0 - 56.0);
}

#[test]
fn snack_bars_queue_and_time_out() {
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    let m = messenger(&t);
    let a = m.show_snack_bar(&mut t, SnackBar::new(Text::new("A"))).unwrap();
    let b = m.show_snack_bar(&mut t, SnackBar::new(Text::new("B"))).unwrap();
    assert_eq!(m.snack_bar_queue(&t), [a, b]);
    t.pump().unwrap();
    // In over 250 ms (it counts as completed on the frame after, as in
    // Flutter), then up for 4 s: still A just before.
    t.pump_duration(Duration::from_millis(250)).unwrap();
    t.pump_duration(Duration::from_millis(16)).unwrap();
    t.pump_duration(Duration::from_millis(3900)).unwrap();
    assert_eq!(m.current_snack_bar(&t), Some(a));
    assert_eq!(t.find_text("A").len(), 1);
    assert!(t.find_text("B").is_empty());
    // After the timeout it goes (250 ms) and B comes in: one at a time.
    t.pump_duration(Duration::from_millis(200)).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let going = m.snack_bar_animation(&t);
    assert!(going > 0.0 && going < 1.0, "{going}");
    assert_eq!(m.current_snack_bar(&t), Some(a));
    t.pump_duration(Duration::from_millis(200)).unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert_eq!(m.current_snack_bar(&t), Some(b));
    assert_eq!(t.find_text("B").len(), 1);
    assert!(t.find_text("A").is_empty());
}

#[test]
fn snack_bar_action_hides_it_with_reason() {
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    let pressed = Rc::new(Cell::new(false));
    let m = messenger(&t);
    {
        let pressed = Rc::clone(&pressed);
        // Show from an event callback (the tester stands in for one).
        let snack = SnackBar::new(Text::new("Deleted"))
            .action(SnackBarAction::new("Undo", move |_| pressed.set(true)));
        let fab_el = t.find_by_type::<FloatingActionButton>()[0];
        let _ = fab_el;
        m.show_snack_bar(&mut t, snack);
    }
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let action = t.find_by_type::<TextButton>()[0];
    let r = t.rect(action).unwrap();
    // The action ends 8 from the right edge.
    assert_eq!(r.right, 800.0 - 8.0);
    t.tap(action);
    t.pump().unwrap();
    assert!(pressed.get());
    t.pump_duration(Duration::from_millis(300)).unwrap();
    assert!(t.find_by_type::<SnackBar>().is_empty());
    assert_eq!(m.current_snack_bar(&t), None);
}

#[test]
fn closed_callback_gets_the_reason() {
    let mut t = WidgetTester::new();
    let reason = Rc::new(Cell::new(None));
    let r2 = Rc::clone(&reason);
    t.pump_widget(MaterialApp::new(Scaffold::new().body(
        molt_widgets::Builder::new(move |cx| {
            let r2 = Rc::clone(&r2);
            let element = cx.element();
            TextButton::new(Text::new("Show"))
                .on_pressed(move |cx| {
                    let m = ScaffoldMessenger::of_element(cx.owner(), element).unwrap();
                    let r3 = Rc::clone(&r2);
                    m.show_snack_bar_with(
                        cx,
                        SnackBar::new(Text::new("Hi")).duration(Duration::from_millis(500)),
                        move |_, why| r3.set(Some(why)),
                    );
                })
                .into_widget()
        }),
    )))
    .unwrap();
    t.tap(t.find_by_type::<TextButton>()[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(reason.get(), Some(SnackBarClosedReason::Timeout));
}

#[test]
fn snack_bar_swipes_away_down() {
    let mut t = WidgetTester::new();
    let reason = Rc::new(Cell::new(None));
    let r2 = Rc::clone(&reason);
    t.pump_widget(MaterialApp::new(Scaffold::new().body(
        molt_widgets::Builder::new(move |cx| {
            let r2 = Rc::clone(&r2);
            let element = cx.element();
            TextButton::new(Text::new("Show"))
                .on_pressed(move |cx| {
                    let m = ScaffoldMessenger::of_element(cx.owner(), element).unwrap();
                    let r3 = Rc::clone(&r2);
                    m.show_snack_bar_with(cx, SnackBar::new(Text::new("Hi")), move |_, why| {
                        r3.set(Some(why));
                    });
                })
                .into_widget()
        }),
    )))
    .unwrap();
    t.tap(t.find_by_type::<TextButton>()[0]);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let snack = snack_rect(&t);
    // Dragged down past 40 % of its height and let go: it slides out and
    // goes at once with the swipe reason.
    t.drag_from(snack.center(), Offset::new(0.0, 40.0));
    t.pump_and_settle().unwrap();
    assert_eq!(reason.get(), Some(SnackBarClosedReason::Swipe));
    assert!(t.find_by_type::<SnackBar>().is_empty());
}

#[test]
fn snack_bar_short_drag_slides_back() {
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    let m = messenger(&t);
    m.show_snack_bar(&mut t, SnackBar::new(Text::new("Saved")));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let before = snack_rect(&t);
    t.drag_from(before.center(), Offset::new(0.0, 8.0));
    t.pump_duration(Duration::from_millis(300)).unwrap();
    t.pump().unwrap();
    assert_eq!(snack_rect(&t), before);
    assert!(m.current_snack_bar(&t).is_some());
}

#[test]
fn fixed_snack_bar_pads_its_content_out_of_the_safe_area() {
    let mut t = WidgetTester::new();
    let data = t
        .media_query_data()
        .with_padding(molt_core::EdgeInsets::ltrb(0.0, 24.0, 0.0, 30.0));
    t.pump_widget_with_media(data, scaffold_app()).unwrap();
    messenger(&t).show_snack_bar(&mut t, SnackBar::new(Text::new("Saved")));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    // The fill reaches the bottom edge; the text stays 14 + 30 above it.
    let snack = snack_rect(&t);
    assert_eq!(snack, Rect::from_ltwh(0.0, 600.0 - 48.0 - 30.0, 800.0, 78.0));
    let text = t.rect(t.find_text("Saved")[0]).unwrap();
    assert_eq!(text.bottom, 600.0 - 30.0 - 14.0);

    // Under a navigation bar the bar takes the padding instead.
    let mut t = WidgetTester::new();
    t.pump_widget_with_media(
        data,
        MaterialApp::new(
            Scaffold::new()
                .body(SizedBox::expand())
                .bottom_navigation_bar(SizedBox::new(f64::INFINITY, 80.0)),
        ),
    )
    .unwrap();
    messenger(&t).show_snack_bar(&mut t, SnackBar::new(Text::new("Saved")));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    assert_eq!(snack_rect(&t), Rect::from_ltwh(0.0, 520.0 - 48.0, 800.0, 48.0));
}

#[test]
fn fab_scales_in_when_added_and_out_when_removed() {
    use molt_material::{FloatingActionButtonTransitionState, fab_entrance_values};
    use molt_widgets::StatefulBuilder;
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(StatefulBuilder::new(
        false,
        |_cx, shown, handle| {
            let mut scaffold = Scaffold::new().body(
                TextButton::new(Text::new("Toggle"))
                    .on_pressed(move |cx| {
                        handle.set_state(cx, |s| s.value = !s.value);
                    })
                    .into_widget(),
            );
            if *shown {
                scaffold = scaffold.floating_action_button(fab());
            }
            scaffold.into_widget()
        },
    )))
    .unwrap();
    assert!(t.find_by_type::<FloatingActionButton>().is_empty());
    let transition = t.find_by_type::<molt_material::FloatingActionButtonTransition>()[0];
    t.tap(t.find_text("Toggle")[0]);
    t.pump().unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let value = t
        .state::<FloatingActionButtonTransitionState, _>(
            transition,
            FloatingActionButtonTransitionState::current_value,
        )
        .unwrap();
    assert!(value > 0.0 && value < 1.0, "{value}");
    let (scale, turns) = fab_entrance_values(value);
    let scale_el = t
        .find_by_type::<molt_widgets::ScaleTransition>()
        .into_iter()
        .find(|e| t.owner().descendants(transition).contains(e))
        .unwrap();
    let w = t
        .owner()
        .widget(scale_el)
        .unwrap()
        .downcast_ref::<molt_widgets::ScaleTransition>()
        .unwrap();
    assert!((w.scale - scale).abs() < 1e-9);
    assert!(turns > 0.875 && turns < 1.0);
    t.pump_and_settle().unwrap();
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).top, 600.0 - 16.0 - 56.0);

    // Removing it scales the old button out before it goes.
    t.tap(t.find_text("Toggle")[0]);
    t.pump().unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert_eq!(t.find_by_type::<FloatingActionButton>().len(), 1);
    let going = t
        .state::<FloatingActionButtonTransitionState, _>(
            transition,
            FloatingActionButtonTransitionState::previous_value,
        )
        .unwrap();
    assert!(going > 0.0 && going < 1.0, "{going}");
    t.pump_and_settle().unwrap();
    assert!(t.find_by_type::<FloatingActionButton>().is_empty());
    assert_eq!(fab_entrance_values(0.0), (0.0, 0.875));
    assert_eq!(fab_entrance_values(1.0), (1.0, 1.0));
}

#[test]
fn fab_present_from_the_start_does_not_animate() {
    let mut t = WidgetTester::new();
    t.pump_widget(scaffold_app()).unwrap();
    assert!(!t.owner().has_active_tickers());
    let transition = t.find_by_type::<molt_material::FloatingActionButtonTransition>()[0];
    let v = t
        .state::<molt_material::FloatingActionButtonTransitionState, _>(
            transition,
            molt_material::FloatingActionButtonTransitionState::current_value,
        )
        .unwrap();
    assert_eq!(v, 1.0);
}

#[test]
fn material_banner_pushes_the_body_down() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new()
            .app_bar(AppBar::new().title(Text::new("Title")))
            .body(SizedBox::expand()),
    ))
    .unwrap();
    let m = messenger(&t);
    m.show_material_banner(
        &mut t,
        MaterialBanner::new(
            Text::new("Offline"),
            [TextButton::new(Text::new("Retry"))
                .on_pressed(|_| {})
                .into_widget()],
        ),
    );
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let banner = rect_of::<MaterialBanner>(&t, 0);
    assert_eq!((banner.left, banner.top, banner.width()), (0.0, 64.0, 800.0));
    // One action: content and action on one row; the row is as tall as
    // the 48 tall button plus the 2 px top padding, and the divider is 0
    // tall.
    assert_eq!(banner.height(), 50.0);
    let body = t
        .find_by_type::<SizedBox>()
        .into_iter()
        .map(|e| t.rect(e).unwrap())
        .find(|r| r.width() == 800.0 && r.top == 114.0)
        .unwrap();
    assert_eq!(body.bottom, 600.0);
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == banner && same_color(p.color, s.surface_container_low))));
    m.hide_current_material_banner(&mut t);
    t.pump_and_settle().unwrap();
    assert!(t.find_by_type::<MaterialBanner>().is_empty());
}

// ---------------------------------------------------------------------------
// Popup menus.

fn menu_items() -> Vec<PopupMenuEntry<i32>> {
    vec![
        PopupMenuItem::new(1, Text::new("One")).into(),
        PopupMenuItem::new(2, Text::new("Two")).into(),
        PopupMenuDivider::new(),
        PopupMenuItem::new(3, Text::new("Three")).into(),
    ]
}

fn menu_app(
    selected: Rc<Cell<Option<i32>>>,
    canceled: Rc<Cell<bool>>,
    align: molt_core::Alignment,
) -> Widget {
    MaterialApp::new(
        Scaffold::new().body(
            molt_widgets::Align::new(align).child(
                PopupMenuButton::new(menu_items)
                    .on_selected(move |_, v| selected.set(Some(v)))
                    .on_canceled(move |_| canceled.set(true)),
            ),
        ),
    )
    .into_widget()
}

/// The menu panel: the `Material` of the open menu (the last one).
fn menu_rect(t: &WidgetTester) -> Rect {
    let all = t.find_by_type::<molt_material::Material>();
    t.rect(*all.last().unwrap()).unwrap()
}

#[test]
fn popup_menu_opens_over_the_button() {
    let s = ColorScheme::light();
    let selected = Rc::new(Cell::new(None));
    let canceled = Rc::new(Cell::new(false));
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(Scaffold::new().body(
        molt_widgets::Padding::new(molt_core::EdgeInsets::ltrb(100.0, 100.0, 0.0, 0.0)).child(
            molt_widgets::Align::new(molt_core::Alignment::TOP_LEFT).child({
                let selected = Rc::clone(&selected);
                let canceled = Rc::clone(&canceled);
                PopupMenuButton::new(menu_items)
                    .on_selected(move |_, v| selected.set(Some(v)))
                    .on_canceled(move |_| canceled.set(true))
            }),
        ),
    )))
    .unwrap();
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    // Three 48 tall items and a 16 tall divider with 8 above and below:
    // 176 tall; the widest label rounds up to 112 (two 56 steps). The
    // menu's top left corner is on the button's, at (100, 100).
    let menu = Rect::from_ltwh(100.0, 100.0, 112.0, 176.0);
    assert_eq!(menu_rect(&t), menu);
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == menu && r.top_left.x == 4.0 && same_color(p.color, s.surface_container))));
    let two = t.rect(t.find_text("Two")[0]).unwrap();
    assert_eq!(two.left, 112.0);
    assert!(two.top > 156.0 && two.bottom < 204.0);
    t.tap(t.find_text("Two")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(selected.get(), Some(2));
    assert!(!canceled.get());
}

#[test]
fn popup_menu_stays_inside_the_screen() {
    let selected = Rc::new(Cell::new(None));
    let canceled = Rc::new(Cell::new(false));
    let mut t = WidgetTester::new();
    t.pump_widget(menu_app(
        Rc::clone(&selected),
        Rc::clone(&canceled),
        molt_core::Alignment::BOTTOM_RIGHT,
    ))
    .unwrap();
    let button = rect_of::<IconButton>(&t, 0);
    assert_eq!(button, Rect::from_ltwh(752.0, 552.0, 48.0, 48.0));
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    // Right-aligned with the button but kept 8 from the right and bottom
    // edges.
    assert_eq!(
        menu_rect(&t),
        Rect::from_ltwh(800.0 - 8.0 - 112.0, 600.0 - 8.0 - 176.0, 112.0, 176.0)
    );
    // Tapping outside cancels.
    t.tap_at(Offset::new(100.0, 100.0));
    t.pump_and_settle().unwrap();
    assert!(canceled.get());
    assert_eq!(selected.get(), None);
}

#[test]
fn popup_menu_keys() {
    let selected = Rc::new(Cell::new(None));
    let canceled = Rc::new(Cell::new(false));
    let mut t = WidgetTester::new();
    t.pump_widget(menu_app(
        Rc::clone(&selected),
        Rc::clone(&canceled),
        molt_core::Alignment::CENTER,
    ))
    .unwrap();
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    // Down, down, down: One, Two, Three (the divider is skipped); up: Two.
    for key in [
        LogicalKey::ArrowDown,
        LogicalKey::ArrowDown,
        LogicalKey::ArrowDown,
        LogicalKey::ArrowUp,
    ] {
        t.send_key_down_up(key);
        t.pump().unwrap();
    }
    t.send_key_down_up(LogicalKey::Enter);
    t.pump_and_settle().unwrap();
    assert_eq!(selected.get(), Some(2));
    // Escape closes without a choice.
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    t.send_key_down_up(LogicalKey::Escape);
    t.pump_and_settle().unwrap();
    assert!(canceled.get());
    assert!(t.find_text("One").is_empty());
}

#[test]
fn popup_menu_animation_values() {
    // Four entries: unit 1 / 5.5.
    let unit = 1.0 / 5.5;
    let (opacity, width, height) = popup_menu_transition_values(4, unit, false);
    assert!((opacity - 3.0 * unit).abs() < 1e-9);
    assert_eq!(width, 1.0);
    assert!((height - 0.25).abs() < 1e-9);
    // Closing runs the first two thirds backwards: at 1/3 of the closing
    // animation the menu is at half of its opening.
    let (_, width, _) = popup_menu_transition_values(4, unit / 2.0 * (2.0 / 3.0), true);
    assert!((width - 0.5).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// Tooltips.

fn tooltip_app(align: molt_core::Alignment) -> Widget {
    MaterialApp::new(Scaffold::new().body(molt_widgets::Align::new(align).child(
        Tooltip::new("Add item", SizedBox::new(40.0, 40.0)).wait_duration(Duration::from_millis(500)),
    )))
    .into_widget()
}

fn tooltip_value(t: &WidgetTester) -> f64 {
    t.state(t.find_by_type::<Tooltip>()[0], TooltipState::value)
        .unwrap()
}

#[test]
fn tooltip_shows_after_hover_wait_and_fades() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(tooltip_app(molt_core::Alignment::CENTER)).unwrap();
    t.hover_at(Offset::new(400.0, 300.0));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(400)).unwrap();
    assert_eq!(tooltip_value(&t), 0.0);
    assert!(t.find_text("Add item").is_empty());
    // The wait runs out in this frame; the fade starts on the next one
    // and takes 150 ms.
    t.pump_duration(Duration::from_millis(150)).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    assert!(tooltip_value(&t) > 0.0 && tooltip_value(&t) < 1.0);
    t.pump_duration(Duration::from_millis(50)).unwrap();
    assert_eq!(tooltip_value(&t), 1.0);
    // Below the child: its center (300) + 24; centered across; at least
    // 24 tall on the inverse surface.
    let label = t.rect(t.find_text("Add item")[0]).unwrap();
    let ops = drawn(&t);
    let tip = ops
        .iter()
        .find_map(|d| match d {
            Drawn::RRect(r, p) if same_color(p.color, s.inverse_surface) => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert_eq!(tip.top, 324.0);
    assert_eq!(tip.height(), 24.0);
    assert!((tip.center().dx - 400.0).abs() < 1e-9);
    assert!((label.center().dx - 400.0).abs() < 1e-9);
    assert_eq!(tip.width(), label.width() + 16.0);
    // Leaving: it stays 100 ms, then fades out over 75 ms.
    t.mouse_exit();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(60)).unwrap();
    assert_eq!(tooltip_value(&t), 1.0);
    t.pump_duration(Duration::from_millis(60)).unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    t.pump().unwrap();
    assert_eq!(tooltip_value(&t), 0.0);
    assert!(t.find_text("Add item").is_empty());
}

#[test]
fn tooltip_goes_above_near_the_bottom() {
    let mut t = WidgetTester::new();
    t.pump_widget(tooltip_app(molt_core::Alignment::BOTTOM_CENTER))
        .unwrap();
    t.long_press_at(Offset::new(400.0, 580.0)).unwrap();
    t.pump_and_settle_with(Duration::from_millis(16), 30).ok();
    let label = t.rect(t.find_text("Add item")[0]).unwrap();
    // Child center 580; above it by 24 with its height.
    assert!(label.bottom <= 580.0 - 24.0);
    assert_eq!(
        position_dependent_box(
            Size::new(800.0, 600.0),
            Size::new(60.0, 24.0),
            Offset::new(400.0, 580.0),
            24.0,
            true,
            10.0
        ),
        Offset::new(370.0, 580.0 - 24.0 - 24.0)
    );
    // It goes 1.5 s after the long press ends.
    t.pump_and_settle().unwrap();
    assert!(t.find_text("Add item").is_empty());
}

#[test]
fn tooltip_long_press_shows_for_show_duration() {
    let mut t = WidgetTester::new();
    t.pump_widget(tooltip_app(molt_core::Alignment::CENTER)).unwrap();
    let mut g = t.start_gesture(Offset::new(400.0, 300.0));
    t.pump_duration(Duration::from_millis(600)).unwrap();
    t.pump().unwrap();
    g.up(&mut t);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(200)).unwrap();
    assert_eq!(tooltip_value(&t), 1.0);
    t.pump_duration(Duration::from_millis(1200)).unwrap();
    assert_eq!(tooltip_value(&t), 1.0);
    // The 1.5 s run out in this frame, then it fades for 75 ms.
    t.pump_duration(Duration::from_millis(400)).unwrap();
    t.pump_duration(Duration::from_millis(40)).unwrap();
    assert!(tooltip_value(&t) > 0.0 && tooltip_value(&t) < 1.0);
    t.pump_duration(Duration::from_millis(40)).unwrap();
    assert_eq!(tooltip_value(&t), 0.0);
    // The overlay entry goes after the frame where the fade ended.
    t.pump().unwrap();
    assert!(t.find_text("Add item").is_empty());
}

// ---------------------------------------------------------------------------
// Drawers.

fn drawer_app() -> Widget {
    MaterialApp::new(
        Scaffold::new()
            .app_bar(AppBar::new().title(Text::new("Title")))
            .drawer(Drawer::new().child(Text::new("Menu")))
            .body(SizedBox::expand()),
    )
    .into_widget()
}

fn drawer_rect(t: &WidgetTester) -> Rect {
    let drawer = t.find_by_type::<Drawer>()[0];
    let material = t
        .find_by_type::<molt_material::Material>()
        .into_iter()
        .find(|m| t.owner().descendants(drawer).contains(m))
        .unwrap();
    t.rect(material).unwrap()
}

#[test]
fn drawer_opens_from_the_menu_button() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(drawer_app()).unwrap();
    // The implied menu button.
    let menu = t.find_by_type::<IconButton>()[0];
    assert_eq!(t.rect(menu).unwrap(), Rect::from_ltwh(4.0, 8.0, 48.0, 48.0));
    t.tap(menu);
    t.pump_and_settle().unwrap();
    assert!(scaffold(&t).is_drawer_open(&t));
    assert_eq!(drawer_rect(&t), Rect::from_ltwh(0.0, 0.0, 360.0, 600.0));
    let ops = drawn(&t);
    // The scrim, black 54 %, over everything; the drawer rounded by 16 on
    // its right side in surface container low.
    assert!(ops.iter().any(|d| matches!(d, Drawn::Rect(r, p)
        if *r == Rect::from_ltwh(0.0, 0.0, 800.0, 600.0) && same_color(p.color, DRAWER_SCRIM_COLOR))));
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 0.0, 360.0, 600.0) && r.top_right.x == 16.0 && r.top_left.x == 0.0
            && same_color(p.color, s.surface_container_low))));
    // Tapping the scrim closes it.
    t.tap_at(Offset::new(600.0, 300.0));
    t.pump_and_settle().unwrap();
    assert!(!scaffold(&t).is_drawer_open(&t));
    assert!(t.find_by_type::<Drawer>().is_empty());
}

#[test]
fn drawer_follows_an_edge_drag_and_settles() {
    let mut t = WidgetTester::new();
    t.pump_widget(drawer_app()).unwrap();
    let mut g = t.start_gesture(Offset::new(5.0, 300.0));
    g.move_by(&mut t, Offset::new(20.0, 0.0));
    t.pump().unwrap();
    g.move_by(&mut t, Offset::new(90.0, 0.0));
    t.pump().unwrap();
    // The drag's slop is taken out; whatever passed it moves the drawer
    // by the same distance.
    let value = scaffold(&t).drawer_value(&t, molt_material::DrawerAlignment::Start);
    let shown = drawer_rect(&t).right;
    assert!((shown - 360.0 * value).abs() < 1e-6, "{shown} vs {value}");
    assert!(value > 0.2 && value < 0.35, "{value}");
    // Released slowly under half way: it closes.
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert!(!scaffold(&t).is_drawer_open(&t));
    // Dragged past half way: it opens.
    t.drag_from(Offset::new(5.0, 300.0), Offset::new(250.0, 0.0));
    t.pump_and_settle().unwrap();
    assert!(scaffold(&t).is_drawer_open(&t));
    assert_eq!(
        scaffold(&t).drawer_value(&t, molt_material::DrawerAlignment::Start),
        1.0
    );
    // A quick fling to the left closes it from anywhere.
    t.fling_from(Offset::new(300.0, 300.0), Offset::new(-60.0, 0.0), 1000.0);
    t.pump_and_settle().unwrap();
    assert!(!scaffold(&t).is_drawer_open(&t));
}

#[test]
fn drawer_scrim_fades_with_the_drawer() {
    let mut t = WidgetTester::new();
    t.pump_widget(drawer_app()).unwrap();
    scaffold(&t).open_drawer(&mut t);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(50)).unwrap();
    let value = scaffold(&t).drawer_value(&t, molt_material::DrawerAlignment::Start);
    assert!(value > 0.0 && value < 1.0);
    #[allow(clippy::cast_possible_truncation)]
    let expected = molt_core::Color::lerp(molt_core::Color::TRANSPARENT, DRAWER_SCRIM_COLOR, value as f32);
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::Rect(r, p)
        if *r == Rect::from_ltwh(0.0, 0.0, 800.0, 600.0) && same_color(p.color, expected))));
    t.pump_and_settle().unwrap();
}

#[test]
fn escape_closes_the_drawer() {
    let mut t = WidgetTester::new();
    t.pump_widget(drawer_app()).unwrap();
    scaffold(&t).open_drawer(&mut t);
    t.pump_and_settle().unwrap();
    assert!(t.send_key_down_up(LogicalKey::Escape));
    t.pump_and_settle().unwrap();
    assert!(!scaffold(&t).is_drawer_open(&t));
}

#[test]
fn end_drawer_comes_from_the_right() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new()
            .app_bar(AppBar::new().title(Text::new("Title")))
            .end_drawer(Drawer::new().child(Text::new("Filters")))
            .body(SizedBox::expand()),
    ))
    .unwrap();
    // The implied end drawer button sits in the actions.
    let button = t.find_by_type::<IconButton>()[0];
    assert_eq!(t.rect(button).unwrap().right, 800.0);
    t.tap(button);
    t.pump_and_settle().unwrap();
    assert!(scaffold(&t).is_end_drawer_open(&t));
    assert_eq!(drawer_rect(&t), Rect::from_ltwh(440.0, 0.0, 360.0, 600.0));
}

// ---------------------------------------------------------------------------
// Bottom sheets.

fn sheet_app() -> Widget {
    MaterialApp::new(Scaffold::new().body(SizedBox::expand())).into_widget()
}

fn sheet_rect(t: &WidgetTester) -> Rect {
    rect_of::<BottomSheet>(t, 0)
}

#[test]
fn modal_bottom_sheet_rises_to_its_height() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(sheet_app()).unwrap();
    let nav = navigator(&t);
    show_modal_bottom_sheet(
        &mut t,
        nav,
        |_| SizedBox::new(f64::INFINITY, 200.0).into_widget(),
        None,
    );
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(125)).unwrap();
    let progress = molt_animation::Curve::transform(&molt_material::BOTTOM_SHEET_CURVE, 0.5);
    assert!((sheet_rect(&t).top - (600.0 - 200.0 * progress)).abs() < 1e-6);
    t.pump_and_settle().unwrap();
    // 640 wide at most, centered; rounded by 28 at the top.
    assert_eq!(sheet_rect(&t), Rect::from_ltwh(80.0, 400.0, 640.0, 200.0));
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(80.0, 400.0, 640.0, 200.0) && r.top_left.x == 28.0
            && r.bottom_left.x == 0.0 && same_color(p.color, s.surface_container_low))));
}

#[test]
fn modal_bottom_sheet_is_at_most_nine_sixteenths_tall() {
    let mut t = WidgetTester::new();
    t.pump_widget(sheet_app()).unwrap();
    let nav = navigator(&t);
    show_modal_bottom_sheet(&mut t, nav, |_| SizedBox::expand().into_widget(), None);
    t.pump_and_settle().unwrap();
    assert_eq!(sheet_rect(&t).height(), 600.0 * 9.0 / 16.0);
    // Scroll controlled sheets may take everything.
    t.tap_at(Offset::new(400.0, 20.0));
    t.pump_and_settle().unwrap();
    nav.push(
        &mut t,
        ModalBottomSheetRoute::new(|_| SizedBox::expand().into_widget()).is_scroll_controlled(true),
        None,
    );
    t.pump_and_settle().unwrap();
    assert_eq!(sheet_rect(&t).height(), 600.0);
}

#[test]
fn bottom_sheet_drag_threshold() {
    assert!(!bottom_sheet_should_dismiss(99.0, 200.0, 0.0));
    assert!(bottom_sheet_should_dismiss(101.0, 200.0, 0.0));
    assert!(bottom_sheet_should_dismiss(10.0, 200.0, 701.0));
    assert!(!bottom_sheet_should_dismiss(10.0, 200.0, 699.0));
    let mut t = WidgetTester::new();
    t.pump_widget(sheet_app()).unwrap();
    let nav = navigator(&t);
    show_modal_bottom_sheet(
        &mut t,
        nav,
        |_| SizedBox::new(f64::INFINITY, 200.0).into_widget(),
        None,
    );
    t.pump_and_settle().unwrap();
    // Dragged down 100 of 200 (half showing, not less) and released
    // slowly: it springs back.
    let mut g = t.start_gesture(Offset::new(400.0, 450.0));
    for _ in 0..10 {
        g.move_by(&mut t, Offset::new(0.0, 10.0));
        t.pump_duration(Duration::from_millis(100)).unwrap();
    }
    assert_eq!(sheet_rect(&t).top, 400.0 + 100.0);
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(sheet_rect(&t).top, 400.0);
    assert_eq!(nav.routes(&t).len(), 2);
    // Dragged down past half: dismissed.
    let mut g = t.start_gesture(Offset::new(400.0, 450.0));
    for _ in 0..13 {
        g.move_by(&mut t, Offset::new(0.0, 10.0));
        t.pump_duration(Duration::from_millis(100)).unwrap();
    }
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(nav.routes(&t).len(), 1);
    assert!(t.find_by_type::<BottomSheet>().is_empty());
    // A fast fling dismisses it however short.
    show_modal_bottom_sheet(
        &mut t,
        nav,
        |_| SizedBox::new(f64::INFINITY, 200.0).into_widget(),
        None,
    );
    t.pump_and_settle().unwrap();
    t.fling_from(Offset::new(400.0, 450.0), Offset::new(0.0, 60.0), 1500.0);
    t.pump_and_settle().unwrap();
    assert_eq!(nav.routes(&t).len(), 1);
}

#[test]
fn bottom_sheet_drag_handle_and_scrim_dismiss() {
    let mut t = WidgetTester::new();
    t.pump_widget(sheet_app()).unwrap();
    let nav = navigator(&t);
    nav.push(
        &mut t,
        ModalBottomSheetRoute::new(|_| SizedBox::new(f64::INFINITY, 100.0).into_widget())
            .show_drag_handle(true),
        None,
    );
    t.pump_and_settle().unwrap();
    // 48 for the handle area above the 100 tall content.
    assert_eq!(sheet_rect(&t), Rect::from_ltwh(80.0, 452.0, 640.0, 148.0));
    let s = ColorScheme::light();
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(384.0, 452.0 + 22.0, 32.0, 4.0) && same_color(p.color, s.on_surface_variant))));
    t.tap_at(Offset::new(400.0, 100.0));
    t.pump_and_settle().unwrap();
    assert_eq!(nav.routes(&t).len(), 1);
}

#[test]
fn persistent_bottom_sheet_lifts_the_fab_halfway() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new()
            .body(SizedBox::expand())
            .floating_action_button(fab())
            .bottom_sheet(BottomSheet::new(SizedBox::new(f64::INFINITY, 100.0))),
    ))
    .unwrap();
    assert_eq!(
        rect_of::<BottomSheet>(&t, 0),
        Rect::from_ltwh(0.0, 500.0, 800.0, 100.0)
    );
    // The button's center sits on the sheet's top edge.
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).top, 500.0 - 28.0);
}
