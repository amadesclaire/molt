//! Tabs, sliver app bars, navigation rails, expansion tiles, navigation
//! drawers and bottom app bars: exact layout and behavior.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::time::Duration;

use common::{Drawn, drawn, same_color};
use molt_core::{Offset, Rect};
use molt_material::{
    BOTTOM_APP_BAR_HEIGHT, BottomAppBar, ColorScheme, DefaultTabController, ExpansionTile,
    ExpansionTileState, FlexibleSpaceBar, Icon, Icons, MaterialApp, NavigationDrawer,
    NavigationDrawerDestination, NavigationRail, NavigationRailDestination, NavigationRailLabelType,
    NavigationRailState, Scaffold, SliverAppBar, Tab, TabBar, TabBarView, TabController,
    TabIndicatorAnimation, elastic_edge_fraction, flexible_space_t, flexible_space_values,
    navigation_indicator_scale, sliver_app_bar_state,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Column, CustomScrollView, Expanded, IntoWidget, Row, ScrollController, SizedBox, SliverToBoxAdapter,
    StatefulBuilder, Text, Widget,
};

fn rect_of<W: 'static>(t: &WidgetTester, index: usize) -> Rect {
    t.rect(t.find_by_type::<W>()[index]).unwrap()
}

fn text_rect(t: &WidgetTester, text: &str) -> Rect {
    t.rect(t.find_text(text)[0]).unwrap()
}

// ---------------------------------------------------------------------------
// Tabs.

fn tabs_app(bar: TabBar) -> Widget {
    MaterialApp::new(DefaultTabController::new(
        3,
        Scaffold::new().body(Column::new([
            bar.into_widget(),
            Expanded::new(TabBarView::new([
                Text::new("Page 1").into_widget(),
                Text::new("Page 2").into_widget(),
                Text::new("Page 3").into_widget(),
            ]))
            .into_widget(),
        ])),
    ))
    .into_widget()
}

fn three_tabs() -> Vec<Tab> {
    vec![Tab::text("One"), Tab::text("Two"), Tab::text("Three")]
}

fn controller(t: &WidgetTester) -> TabController {
    DefaultTabController::of_element(t.owner(), t.find_by_type::<DefaultTabController>()[0]).unwrap()
}

/// The primary indicator: a rounded rectangle in the primary color.
fn primary_indicator(t: &WidgetTester) -> Rect {
    let s = ColorScheme::light();
    drawn(t)
        .iter()
        .find_map(|d| match d {
            Drawn::RRect(r, p) if same_color(p.color, s.primary) => Some(r.rect),
            _ => None,
        })
        .unwrap()
}

#[test]
fn primary_tab_bar_layout() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(TabBar::new(three_tabs()))).unwrap();
    // 46 tall tabs and the 2 px indicator weight, full width.
    assert_eq!(rect_of::<TabBar>(&t, 0), Rect::from_ltwh(0.0, 0.0, 800.0, 48.0));
    assert_eq!(TabBar::new(three_tabs()).preferred_height(), 48.0);
    // Labels centered in thirds.
    let one = text_rect(&t, "One");
    let three = text_rect(&t, "Three");
    assert!((one.center().dx - 800.0 / 6.0).abs() < 1e-9);
    assert!((three.center().dx - 800.0 * 5.0 / 6.0).abs() < 1e-9);
    assert!((one.center().dy - 23.0).abs() < 1e-9);
    // The primary indicator is as wide as the label, 3 px, rounded on top
    // only; a 1 px divider runs along the bottom.
    let ops = drawn(&t);
    let (indicator, radius) = ops
        .iter()
        .find_map(|d| match d {
            Drawn::RRect(r, p) if same_color(p.color, s.primary) => {
                Some((r.rect, (r.top_left.x, r.bottom_left.x)))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(indicator, Rect::from_ltrb(one.left, 45.0, one.right, 48.0));
    assert_eq!(radius, (3.0, 0.0));
    assert!(ops.iter().any(|d| matches!(d, Drawn::Rect(r, p)
        if *r == Rect::from_ltwh(0.0, 47.0, 800.0, 1.0) && same_color(p.color, s.outline_variant))));
}

#[test]
fn tapping_a_tab_animates_the_indicator_and_the_page() {
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(TabBar::new(three_tabs()))).unwrap();
    let c = controller(&t);
    let one = text_rect(&t, "One");
    let three = text_rect(&t, "Three");
    t.tap(t.find_text("Three")[0]);
    t.pump().unwrap();
    // The index changes at once and the value runs there over 300 ms.
    assert_eq!(c.index(&t), 2);
    assert_eq!(c.previous_index(&t), 0);
    assert!(c.is_index_changing(&t));
    t.pump_duration(Duration::from_millis(150)).unwrap();
    let value = c.value(&t);
    assert!(value > 0.0 && value < 2.0, "{value}");
    t.pump_and_settle().unwrap();
    assert_eq!(c.value(&t), 2.0);
    assert!(!c.is_index_changing(&t));
    assert_eq!(
        primary_indicator(&t),
        Rect::from_ltrb(three.left, 45.0, three.right, 48.0)
    );
    // The view went to the third page.
    assert_eq!(text_rect(&t, "Page 3").left, 0.0);
    assert!(one.left < three.left);
}

#[test]
fn swiping_the_view_drags_the_indicator() {
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(TabBar::new(three_tabs()))).unwrap();
    let c = controller(&t);
    let one = text_rect(&t, "One");
    let two = text_rect(&t, "Two");
    let mut g = t.start_gesture(Offset::new(600.0, 300.0));
    for _ in 0..10 {
        g.move_by(&mut t, Offset::new(-40.0, 0.0));
        t.pump_duration(Duration::from_millis(16)).unwrap();
    }
    // The value follows the page position, and the indicator is that far
    // from the first label to the second.
    let value = c.value(&t);
    let page_left = text_rect(&t, "Page 2").left;
    assert!(
        (value - (1.0 - page_left / 800.0)).abs() < 1e-9,
        "{value} {page_left}"
    );
    assert!(value > 0.3 && value < 0.6, "{value}");
    // Elastic by default: the leading (right) edge runs ahead on a sine,
    // the trailing edge follows on a cosine, so the indicator stretches.
    let indicator = primary_indicator(&t);
    let lead = elastic_edge_fraction(value, true);
    let trail = elastic_edge_fraction(value, false);
    assert!(lead > value && trail < value);
    assert!((indicator.left - (one.left + (two.left - one.left) * trail)).abs() < 1e-9);
    assert!((indicator.right - (one.right + (two.right - one.right) * lead)).abs() < 1e-9);
    assert!(indicator.width() > one.width().max(two.width()));
    // Released past half way: it settles on the second page.
    g.move_by(&mut t, Offset::new(-100.0, 0.0));
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(c.index(&t), 1);
    assert_eq!(c.value(&t), 1.0);
    assert_eq!(text_rect(&t, "Page 2").left, 0.0);
}

#[test]
fn set_index_jumps_the_view() {
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(TabBar::new(three_tabs()))).unwrap();
    let c = controller(&t);
    c.set_index(&mut t, 2);
    t.pump().unwrap();
    t.pump().unwrap();
    assert_eq!(text_rect(&t, "Page 3").left, 0.0);
    assert_eq!(c.value(&t), 2.0);
}

#[test]
fn linear_indicator_keeps_its_edges_in_step() {
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(
        TabBar::new(three_tabs()).indicator_animation(TabIndicatorAnimation::Linear),
    ))
    .unwrap();
    let c = controller(&t);
    let one = text_rect(&t, "One");
    let two = text_rect(&t, "Two");
    t.tap(t.find_text("Two")[0]);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let value = c.value(&t);
    assert!(value > 0.0 && value < 1.0);
    let indicator = primary_indicator(&t);
    assert!((indicator.left - (one.left + (two.left - one.left) * value)).abs() < 1e-9);
    assert!((indicator.right - (one.right + (two.right - one.right) * value)).abs() < 1e-9);
}

#[test]
fn elastic_indicator_moving_left_leads_with_its_left_edge() {
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(TabBar::new(three_tabs()))).unwrap();
    let c = controller(&t);
    t.tap(t.find_text("Two")[0]);
    t.pump_and_settle().unwrap();
    let one = text_rect(&t, "One");
    let two = text_rect(&t, "Two");
    t.tap(t.find_text("One")[0]);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let value = c.value(&t);
    assert!(value > 0.0 && value < 1.0, "{value}");
    let progress = 1.0 - value;
    let indicator = primary_indicator(&t);
    let left = two.left + (one.left - two.left) * elastic_edge_fraction(progress, true);
    let right = two.right + (one.right - two.right) * elastic_edge_fraction(progress, false);
    assert!((indicator.left - left).abs() < 1e-9);
    assert!((indicator.right - right).abs() < 1e-9);
    t.pump_and_settle().unwrap();
    assert_eq!(
        primary_indicator(&t),
        Rect::from_ltrb(one.left, 45.0, one.right, 48.0)
    );
}

#[test]
fn elastic_edge_fraction_ends_meet() {
    for leading in [true, false] {
        assert!(elastic_edge_fraction(0.0, leading).abs() < 1e-12);
        assert!((elastic_edge_fraction(1.0, leading) - 1.0).abs() < 1e-12);
    }
    assert!((elastic_edge_fraction(0.5, true) - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
}

#[test]
fn scrollable_secondary_tabs_start_52_in() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(tabs_app(TabBar::secondary(three_tabs()).scrollable(true)))
        .unwrap();
    let one = text_rect(&t, "One");
    let two = text_rect(&t, "Two");
    // Each tab is its label plus 16 on each side, the first 52 in.
    assert_eq!(one.left, 52.0 + 16.0);
    assert_eq!(two.left, one.right + 32.0);
    // The secondary indicator spans the whole tab and is 2 px.
    let indicator = drawn(&t)
        .iter()
        .find_map(|d| match d {
            Drawn::Rect(r, p) if same_color(p.color, s.primary) => Some(*r),
            _ => None,
        })
        .unwrap();
    assert_eq!(indicator, Rect::from_ltrb(52.0, 46.0, one.right + 16.0, 48.0));
}

#[test]
fn icon_and_text_tabs_are_72_tall() {
    assert_eq!(Tab::text("A").effective_height(), 46.0);
    assert_eq!(Tab::icon(Icon::new(Icons::add())).effective_height(), 46.0);
    assert_eq!(
        Tab::text("A")
            .with_icon(Icon::new(Icons::add()))
            .effective_height(),
        72.0
    );
    assert_eq!(
        TabBar::new([Tab::text("A").with_icon(Icon::new(Icons::add()))]).preferred_height(),
        74.0
    );
}

// ---------------------------------------------------------------------------
// Sliver app bars.

fn sliver_app(bar: SliverAppBar, scroll: ScrollController) -> Widget {
    MaterialApp::new(
        Scaffold::new().body(
            CustomScrollView::new(vec![
                bar.into_widget(),
                SliverToBoxAdapter::new(SizedBox::new(800.0, 3000.0)).into_widget(),
            ])
            .controller(scroll),
        ),
    )
    .into_widget()
}

fn big_bar() -> SliverAppBar {
    SliverAppBar::new()
        .expanded_height(200.0)
        .flexible_space(FlexibleSpaceBar::new().title(Text::new("Big")))
}

/// The bar's `Material` fill: the first full width shape drawn at the top
/// that is shorter than the screen.
fn bar_fill(t: &WidgetTester) -> (Rect, molt_core::Color) {
    drawn(t)
        .iter()
        .find_map(|d| match d {
            Drawn::RRect(r, p) if r.rect.width() == 800.0 && r.rect.top <= 0.0 && r.rect.height() < 600.0 => {
                Some((r.rect, p.color))
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn pinned_sliver_app_bar_collapses_to_the_toolbar() {
    let s = ColorScheme::light();
    let scroll = ScrollController::new();
    let mut t = WidgetTester::new();
    t.pump_widget(sliver_app(big_bar().pinned(true), scroll)).unwrap();
    assert_eq!(big_bar().pinned(true).extents(0.0), (64.0, 200.0));
    // Expanded: 200 tall on the surface; the title sits 72 in and 16 up.
    assert_eq!(
        rect_of::<FlexibleSpaceBar>(&t, 0),
        Rect::from_ltwh(0.0, 0.0, 800.0, 200.0)
    );
    let (fill, color) = bar_fill(&t);
    assert_eq!(fill, Rect::from_ltwh(0.0, 0.0, 800.0, 200.0));
    assert!(same_color(color, s.surface));
    let big = text_rect(&t, "Big");
    assert_eq!(big.left, 72.0);
    assert_eq!(big.bottom, 200.0 - 16.0);
    // Half way.
    scroll.jump_to(&mut t, 68.0);
    t.pump().unwrap();
    assert_eq!(
        rect_of::<FlexibleSpaceBar>(&t, 0),
        Rect::from_ltwh(0.0, 0.0, 800.0, 132.0)
    );
    // Collapsed: the 64 toolbar stays, on the surface container once
    // content is under it.
    scroll.jump_to(&mut t, 500.0);
    t.pump().unwrap();
    assert_eq!(
        rect_of::<FlexibleSpaceBar>(&t, 0),
        Rect::from_ltwh(0.0, 0.0, 800.0, 64.0)
    );
    let (fill, color) = bar_fill(&t);
    assert_eq!(fill, Rect::from_ltwh(0.0, 0.0, 800.0, 64.0));
    assert!(same_color(color, s.surface_container));
}

#[test]
fn unpinned_sliver_app_bar_scrolls_away() {
    let scroll = ScrollController::new();
    let mut t = WidgetTester::new();
    t.pump_widget(sliver_app(big_bar(), scroll)).unwrap();
    scroll.jump_to(&mut t, 170.0);
    t.pump().unwrap();
    // It shrinks to the toolbar, then moves up with the content.
    let rect = rect_of::<FlexibleSpaceBar>(&t, 0);
    assert_eq!(rect.height(), 64.0);
    assert_eq!(rect.bottom, 30.0);
    // With 30 of the toolbar's 64 showing, the toolbar is that opaque.
    assert_eq!(
        sliver_app_bar_state(64.0, 200.0, 170.0, 0.0, 64.0, 0.0, false, false),
        (30.0 / 64.0, false)
    );
    assert_eq!(
        sliver_app_bar_state(64.0, 200.0, 170.0, 0.0, 64.0, 0.0, true, false),
        (1.0, true)
    );
    scroll.jump_to(&mut t, 400.0);
    t.pump().unwrap();
    assert!(t.find_text("Big").is_empty() || text_rect(&t, "Big").bottom <= 0.0);
}

#[test]
fn sliver_app_bar_extents_and_flexible_space_math() {
    let bar = SliverAppBar::new().expanded_height(200.0);
    assert_eq!(bar.extents(24.0), (88.0, 224.0));
    let with_bottom = SliverAppBar::new().bottom(SizedBox::new(0.0, 48.0), 48.0);
    assert_eq!(with_bottom.extents(0.0), (112.0, 112.0));
    let floating_pinned = SliverAppBar::new()
        .bottom(SizedBox::new(0.0, 48.0), 48.0)
        .pinned(true)
        .floating(true)
        .expanded_height(200.0);
    assert_eq!(floating_pinned.extents(0.0), (48.0, 200.0));
    assert_eq!(flexible_space_t(64.0, 200.0, 200.0), 0.0);
    assert_eq!(flexible_space_t(64.0, 200.0, 132.0), 0.5);
    assert_eq!(flexible_space_t(64.0, 200.0, 64.0), 1.0);
    // Expanded: opaque background in place, title at 1.5x.
    assert_eq!(flexible_space_values(0.0, 64.0, 200.0), (1.0, 0.0, 1.5));
    // Collapsed: faded, moved up a quarter of the 136 travel, title at 1x.
    assert_eq!(flexible_space_values(1.0, 64.0, 200.0), (0.0, -34.0, 1.0));
    // The fade only starts over the last 64 of travel.
    assert_eq!(flexible_space_values(0.5, 64.0, 200.0).0, 1.0);
}

// ---------------------------------------------------------------------------
// Navigation rails.

fn rail_app<M>(rail: impl IntoWidget<M>) -> Widget {
    MaterialApp::new(Scaffold::new().body(Row::new([
        rail.into_widget(),
        Expanded::new(SizedBox::expand()).into_widget(),
    ])))
    .into_widget()
}

fn destinations() -> Vec<NavigationRailDestination> {
    vec![
        NavigationRailDestination::new(Icon::new(Icons::home()), Text::new("Home")),
        NavigationRailDestination::new(Icon::new(Icons::search()), Text::new("Search")),
        NavigationRailDestination::new(Icon::new(Icons::settings()), Text::new("Settings")),
    ]
}

fn indicator_rect(t: &WidgetTester) -> Rect {
    let s = ColorScheme::light();
    drawn(t)
        .iter()
        .find_map(|d| match d {
            Drawn::RRect(r, p) if same_color(p.color, s.secondary_container) => Some(r.rect),
            _ => None,
        })
        .unwrap()
}

#[test]
fn navigation_rail_without_labels() {
    let mut t = WidgetTester::new();
    t.pump_widget(rail_app(NavigationRail::new(destinations()).selected_index(1)))
        .unwrap();
    assert_eq!(
        rect_of::<NavigationRail>(&t, 0),
        Rect::from_ltwh(0.0, 0.0, 80.0, 600.0)
    );
    // 56 tall destinations after 8 at the top; the 56 x 32 pill centered.
    assert_eq!(
        indicator_rect(&t),
        Rect::from_ltwh(12.0, 8.0 + 56.0 + 12.0, 56.0, 32.0)
    );
    assert!(t.find_text("Search").is_empty());
}

#[test]
fn navigation_rail_indicator_grows_and_fades_between_destinations() {
    let mut t = WidgetTester::new();
    t.pump_widget(rail_app(StatefulBuilder::new(0usize, |_cx, selected, handle| {
        NavigationRail::new(destinations())
            .selected_index(*selected)
            .on_destination_selected(move |cx, i| {
                handle.set_state(cx, |s| s.value = i);
            })
            .into_widget()
    })))
    .unwrap();
    let rail = t.find_by_type::<NavigationRail>()[0];
    t.tap(t.find_by_type::<Icon>()[1]);
    t.pump().unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(50)).unwrap();
    let (old, new, fade) = t
        .state::<NavigationRailState, _>(rail, |s| (s.selection(0), s.selection(1), s.indicator_opacity(1)))
        .unwrap();
    assert!(old > 0.0 && old < 1.0, "{old} {new} {fade}");
    assert!(new > 0.0 && new < 1.0, "{new}");
    assert!(fade > 0.0 && fade < 1.0, "{fade}");
    // The growing pill is narrower than 56 and centered on the rail.
    let s = ColorScheme::light();
    let pills: Vec<Rect> = drawn(&t)
        .iter()
        .filter_map(|d| match d {
            Drawn::RRect(r, p) if p.color.r == s.secondary_container.r && p.color.a > 0.0 => Some(r.rect),
            _ => None,
        })
        .collect();
    assert_eq!(pills.len(), 2, "{pills:?}");
    let growing = pills[1];
    assert!((growing.width() - 56.0 * navigation_indicator_scale(new)).abs() < 1e-6);
    assert!((growing.center().dx - 40.0).abs() < 1e-9);
    t.pump_and_settle().unwrap();
    assert_eq!(
        indicator_rect(&t),
        Rect::from_ltwh(12.0, 8.0 + 56.0 + 12.0, 56.0, 32.0)
    );
    assert_eq!(navigation_indicator_scale(0.0), 0.0);
    assert!((navigation_indicator_scale(1.0) - 1.0).abs() < 1e-12);
    assert!((navigation_indicator_scale(1e-9) - 0.4).abs() < 1e-6);
}

#[test]
fn navigation_rail_with_all_labels_selects_on_tap() {
    let selected = std::rc::Rc::new(std::cell::Cell::new(None));
    let mut t = WidgetTester::new();
    let sink = std::rc::Rc::clone(&selected);
    t.pump_widget(rail_app(
        NavigationRail::new(destinations())
            .selected_index(0)
            .label_type(NavigationRailLabelType::All)
            .on_destination_selected(move |_, i| sink.set(Some(i))),
    ))
    .unwrap();
    // 6, the 32 pill, 4, the 16 tall label, 6: 64 per destination.
    assert_eq!(indicator_rect(&t), Rect::from_ltwh(12.0, 8.0 + 6.0, 56.0, 32.0));
    let search = text_rect(&t, "Search");
    assert_eq!(search.top, 8.0 + 64.0 + 6.0 + 32.0 + 4.0);
    assert!((search.center().dx - 40.0).abs() < 1e-9);
    t.tap(t.find_text("Settings")[0]);
    assert_eq!(selected.get(), Some(2));
}

#[test]
fn extended_navigation_rail_is_256_wide() {
    let mut t = WidgetTester::new();
    t.pump_widget(rail_app(
        NavigationRail::new(destinations())
            .selected_index(0)
            .extended(true),
    ))
    .unwrap();
    assert_eq!(rect_of::<NavigationRail>(&t, 0).width(), 256.0);
    assert_eq!(text_rect(&t, "Home").left, 80.0);
}

// ---------------------------------------------------------------------------
// Expansion tiles, navigation drawers, bottom app bars.

#[test]
fn expansion_tile_reveals_its_children() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(Scaffold::new().body(Column::new([
        ExpansionTile::new(Text::new("More"), [SizedBox::new(800.0, 100.0).into_widget()]).into_widget(),
    ]))))
    .unwrap();
    let tile = t.find_by_type::<ExpansionTile>()[0];
    assert_eq!(t.rect(tile).unwrap().height(), 56.0);
    t.tap(t.find_text("More")[0]);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let half = t.rect(tile).unwrap().height();
    assert!(half > 56.0 && half < 156.0, "{half}");
    t.pump_and_settle().unwrap();
    assert_eq!(t.rect(tile).unwrap().height(), 156.0);
    assert!(t.state(tile, ExpansionTileState::is_expanded).unwrap());
    assert_eq!(t.state(tile, ExpansionTileState::value).unwrap(), 1.0);
    t.tap(t.find_text("More")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(t.rect(tile).unwrap().height(), 56.0);
}

#[test]
fn navigation_drawer_destinations() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new().body(SizedBox::expand()).drawer(
            NavigationDrawer::new([
                NavigationDrawerDestination::new(Icon::new(Icons::home()), Text::new("Inbox")).into(),
                NavigationDrawerDestination::new(Icon::new(Icons::search()), Text::new("Sent")).into(),
            ])
            .selected_index(1),
        ),
    ))
    .unwrap();
    let scaffold = Scaffold::of_element(t.owner(), t.find_by_type::<Scaffold>()[0]).unwrap();
    scaffold.open_drawer(&mut t);
    t.pump_and_settle().unwrap();
    // 56 tall stadium destinations, 12 in from each side of the 360 drawer.
    let pill = drawn(&t)
        .iter()
        .find_map(|d| match d {
            Drawn::RRect(r, p) if same_color(p.color, s.secondary_container) => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert_eq!(pill.left, 12.0);
    assert_eq!(pill.width(), 360.0 - 24.0);
    assert_eq!(pill.height(), 56.0);
    let sent = text_rect(&t, "Sent");
    assert_eq!(sent.left, 12.0 + 16.0 + 24.0 + 12.0);
    assert!((sent.center().dy - pill.center().dy).abs() < 1e-9);
}

#[test]
fn bottom_app_bar_is_80_tall() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new()
            .body(SizedBox::expand())
            .bottom_navigation_bar(BottomAppBar::new(Row::new([
                Icon::new(Icons::menu()).into_widget()
            ]))),
    ))
    .unwrap();
    assert_eq!(BOTTOM_APP_BAR_HEIGHT, 80.0);
    assert_eq!(
        rect_of::<BottomAppBar>(&t, 0),
        Rect::from_ltwh(0.0, 520.0, 800.0, 80.0)
    );
    // Padded 16 at the start and 12 top and bottom.
    let icon = rect_of::<Icon>(&t, 0);
    assert_eq!(icon.left, 16.0);
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 520.0, 800.0, 80.0) && same_color(p.color, s.surface_container))));
}
