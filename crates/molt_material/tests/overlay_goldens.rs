//! Golden images of dialogs, snack bars, menus, tooltips, drawers, bottom
//! sheets, tabs, sliver app bars and navigation rails in the light and
//! dark baseline themes. Run with `UPDATE_GOLDENS=1` to regenerate them.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::time::Duration;

use molt_core::{Affine, EdgeInsets, Offset, Size};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_material::{
    AlertDialog, AppBar, DefaultTabController, FlexibleSpaceBar, FloatingActionButton, Icon, IconButton,
    Icons, ListTile, MaterialApp, ModalBottomSheetRoute, NavigationDrawer, NavigationDrawerDestination,
    NavigationRail, NavigationRailDestination, NavigationRailLabelType, PopupMenuButton, PopupMenuDivider,
    PopupMenuEntry, PopupMenuItem, Scaffold, ScaffoldMessenger, SliverAppBar, SnackBar, SnackBarAction, Tab,
    TabBar, TabBarView, TextButton, ThemeData, Tooltip, show_dialog,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Center, Column, CustomScrollView, Expanded, IntoWidget, Navigator, Padding, Row, ScrollController,
    SizedBox, SliverToBoxAdapter, Text, Widget,
};

/// Pumps `home` in a `MaterialApp` with `theme` at `width` x `height`,
/// settles, runs `act` (which settles when it should), and renders the
/// frame.
fn render(theme: ThemeData, width: u32, height: u32, home: Widget, act: fn(&mut WidgetTester)) -> Vec<u8> {
    let mut t = WidgetTester::with_size(Size::new(f64::from(width), f64::from(height)));
    t.pump_widget(MaterialApp::new(home).theme(theme)).unwrap();
    t.pump_and_settle().unwrap();
    act(&mut t);
    let list = t.display_list().unwrap();
    let mut scene = vello::Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

fn nothing(_: &mut WidgetTester) {}

fn body_text() -> Widget {
    Padding::new(EdgeInsets::all(16.0))
        .child(Text::new("Content behind the overlay."))
        .into_widget()
}

// ---------------------------------------------------------------------------
// Scenes.

fn dialog_page() -> Widget {
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new("Dialogs")))
        .body(body_text())
        .into_widget()
}

fn open_dialog(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    show_dialog(
        t,
        nav,
        |_| {
            AlertDialog::new()
                .icon(Icon::new(Icons::delete()))
                .title(Text::new("Delete draft?"))
                .content(Text::new("The draft will be removed from this device."))
                .actions([
                    TextButton::new(Text::new("Cancel"))
                        .on_pressed(|_| {})
                        .into_widget(),
                    TextButton::new(Text::new("Delete"))
                        .on_pressed(|_| {})
                        .into_widget(),
                ])
                .into_widget()
        },
        None,
    )
    .unwrap();
    t.pump_and_settle().unwrap();
}

fn snack_page() -> Widget {
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new("Snack bars")))
        .body(body_text())
        .floating_action_button(
            FloatingActionButton::new(Icon::new(Icons::add()))
                .on_pressed(|_| {})
                .into_widget(),
        )
        .into_widget()
}

fn show_snack(t: &mut WidgetTester) {
    let m = ScaffoldMessenger::of_element(t.owner(), t.find_by_type::<ScaffoldMessenger>()[0]).unwrap();
    m.show_snack_bar(
        t,
        SnackBar::new(Text::new("Message archived")).action(SnackBarAction::new("Undo", |_| {})),
    )
    .unwrap();
    // Let it slide in, but stop well before its 4 s timeout.
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    t.pump_duration(Duration::from_millis(16)).unwrap();
}

fn menu_items() -> Vec<PopupMenuEntry<i32>> {
    vec![
        PopupMenuItem::new(1, Text::new("Refresh")).into(),
        PopupMenuItem::new(2, Text::new("Settings")).into(),
        PopupMenuDivider::new(),
        PopupMenuItem::new(3, Text::new("Help and feedback")).into(),
    ]
}

fn menu_page() -> Widget {
    Scaffold::new()
        .app_bar(
            AppBar::new()
                .title(Text::new("Menus"))
                .actions([PopupMenuButton::new(menu_items).into_widget()]),
        )
        .body(body_text())
        .into_widget()
}

fn open_menu(t: &mut WidgetTester) {
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
}

fn tooltip_page() -> Widget {
    Scaffold::new()
        .body(Center::new().child(Tooltip::new(
            "Add to favorites",
            IconButton::new(Icon::new(Icons::favorite())).on_pressed(|_| {}),
        )))
        .into_widget()
}

fn long_press_center(t: &mut WidgetTester) {
    // Held down: the tooltip stays while the finger does.
    let _held = t.start_gesture(Offset::new(150.0, 80.0));
    t.pump_duration(Duration::from_millis(600)).unwrap();
    t.pump_and_settle().unwrap();
}

fn drawer_page() -> Widget {
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new("Drawers")))
        .body(body_text())
        .drawer(
            NavigationDrawer::new([
                Padding::new(EdgeInsets::ltrb(28.0, 16.0, 16.0, 10.0))
                    .child(Text::new("Mail"))
                    .into_widget()
                    .into(),
                NavigationDrawerDestination::new(Icon::new(Icons::home()), Text::new("Inbox")).into(),
                NavigationDrawerDestination::new(Icon::new(Icons::star()), Text::new("Outbox")).into(),
                NavigationDrawerDestination::new(Icon::new(Icons::favorite()), Text::new("Favorites")).into(),
            ])
            .selected_index(0),
        )
        .into_widget()
}

fn open_drawer(t: &mut WidgetTester) {
    let s = Scaffold::of_element(t.owner(), t.find_by_type::<Scaffold>()[0]).unwrap();
    s.open_drawer(t);
    t.pump_and_settle().unwrap();
}

fn sheet_page() -> Widget {
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new("Bottom sheets")))
        .body(body_text())
        .into_widget()
}

fn open_sheet(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    nav.push(
        t,
        ModalBottomSheetRoute::new(|_| {
            Column::new([
                ListTile::new()
                    .leading(Icon::new(Icons::info()))
                    .title(Text::new("Share"))
                    .into_widget(),
                ListTile::new()
                    .leading(Icon::new(Icons::edit()))
                    .title(Text::new("Edit"))
                    .into_widget(),
                ListTile::new()
                    .leading(Icon::new(Icons::delete()))
                    .title(Text::new("Delete"))
                    .into_widget(),
            ])
            .main_axis_size(molt_core::MainAxisSize::Min)
            .into_widget()
        })
        .show_drag_handle(true),
        None,
    )
    .unwrap();
    t.pump_and_settle().unwrap();
}

fn tabs_page() -> Widget {
    DefaultTabController::new(
        3,
        Scaffold::new().body(Column::new([
            TabBar::new([
                Tab::text("Flights").with_icon(Icon::new(Icons::home())),
                Tab::text("Trips").with_icon(Icon::new(Icons::star())),
                Tab::text("Explore").with_icon(Icon::new(Icons::search())),
            ])
            .into_widget(),
            SizedBox::new(0.0, 16.0).into_widget(),
            TabBar::secondary([
                Tab::text("Overview"),
                Tab::text("Specifications"),
                Tab::text("Reviews"),
            ])
            .into_widget(),
            Expanded::new(TabBarView::new([
                body_text(),
                Text::new("Second").into_widget(),
                Text::new("Third").into_widget(),
            ]))
            .into_widget(),
        ])),
    )
    .into_widget()
}

fn sliver_page() -> Widget {
    Scaffold::new()
        .body(
            CustomScrollView::new(vec![
                SliverAppBar::new()
                    .pinned(true)
                    .expanded_height(160.0)
                    .leading(IconButton::new(Icon::new(Icons::menu())).on_pressed(|_| {}))
                    .actions([IconButton::new(Icon::new(Icons::search()))
                        .on_pressed(|_| {})
                        .into_widget()])
                    .flexible_space(FlexibleSpaceBar::new().title(Text::new("Large title")))
                    .into_widget(),
                SliverToBoxAdapter::new(Column::new(
                    (1..=20)
                        .map(|i| {
                            ListTile::new()
                                .title(Text::new(format!("Item {i}")))
                                .into_widget()
                        })
                        .collect::<Vec<_>>(),
                ))
                .into_widget(),
            ])
            .controller(ScrollController::with_initial_offset(0.0)),
        )
        .into_widget()
}

fn collapse_sliver(t: &mut WidgetTester) {
    let mut g = t.start_gesture(Offset::new(200.0, 250.0));
    for _ in 0..10 {
        g.move_by(t, Offset::new(0.0, -30.0));
        t.pump_duration(Duration::from_millis(16)).unwrap();
    }
    // Hold still before lifting so it does not fling.
    t.pump_duration(Duration::from_millis(200)).unwrap();
    g.move_by(t, Offset::new(0.0, 0.0));
    g.up(t);
    t.pump_and_settle().unwrap();
}

fn rail_page() -> Widget {
    Scaffold::new()
        .body(Row::new([
            NavigationRail::new([
                NavigationRailDestination::new(Icon::new(Icons::home()), Text::new("Home")),
                NavigationRailDestination::new(Icon::new(Icons::search()), Text::new("Search")),
                NavigationRailDestination::new(Icon::new(Icons::favorite()), Text::new("Saved")),
                NavigationRailDestination::new(Icon::new(Icons::settings()), Text::new("Settings")),
            ])
            .selected_index(1)
            .label_type(NavigationRailLabelType::All)
            .leading(
                FloatingActionButton::new(Icon::new(Icons::edit()))
                    .on_pressed(|_| {})
                    .into_widget(),
            )
            .into_widget(),
            Expanded::new(body_text()).into_widget(),
        ]))
        .into_widget()
}

macro_rules! golden_pair {
    ($light:ident, $dark:ident, $name:literal, $w:expr, $h:expr, $build:expr, $act:expr) => {
        #[test]
        fn $light() {
            let rgba = render(ThemeData::light(), $w, $h, $build, $act);
            assert_golden!(concat!("material/", $name, "_light"), rgba, $w, $h);
        }

        #[test]
        fn $dark() {
            let rgba = render(ThemeData::dark(), $w, $h, $build, $act);
            assert_golden!(concat!("material/", $name, "_dark"), rgba, $w, $h);
        }
    };
}

golden_pair!(
    alert_dialog_light,
    alert_dialog_dark,
    "alert_dialog",
    400,
    400,
    dialog_page(),
    open_dialog
);
golden_pair!(
    snack_bar_fab_light,
    snack_bar_fab_dark,
    "snack_bar_fab",
    400,
    320,
    snack_page(),
    show_snack
);
golden_pair!(
    popup_menu_light,
    popup_menu_dark,
    "popup_menu",
    360,
    320,
    menu_page(),
    open_menu
);
golden_pair!(
    tooltip_light,
    tooltip_dark,
    "tooltip",
    300,
    160,
    tooltip_page(),
    long_press_center
);
golden_pair!(
    drawer_light,
    drawer_dark,
    "drawer",
    420,
    360,
    drawer_page(),
    open_drawer
);
golden_pair!(
    bottom_sheet_light,
    bottom_sheet_dark,
    "bottom_sheet",
    400,
    420,
    sheet_page(),
    open_sheet
);
golden_pair!(tabs_light, tabs_dark, "tabs", 420, 220, tabs_page(), nothing);
golden_pair!(
    sliver_app_bar_expanded_light,
    sliver_app_bar_expanded_dark,
    "sliver_app_bar_expanded",
    400,
    300,
    sliver_page(),
    nothing
);
golden_pair!(
    sliver_app_bar_collapsed_light,
    sliver_app_bar_collapsed_dark,
    "sliver_app_bar_collapsed",
    400,
    300,
    sliver_page(),
    collapse_sliver
);
golden_pair!(
    navigation_rail_light,
    navigation_rail_dark,
    "navigation_rail",
    400,
    360,
    rail_page(),
    nothing
);
