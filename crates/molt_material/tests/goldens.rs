//! Golden images of Material galleries in the light and dark baseline
//! themes: widget tree, display list, `molt_vello`, GPU render. Run with
//! `UPDATE_GOLDENS=1` to regenerate them.

#![allow(clippy::unwrap_used, reason = "tests")]

use molt_core::{Affine, CrossAxisAlignment, EdgeInsets, MainAxisSize, Size};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_material::{
    AppBar, Badge, Card, Checkbox, Chip, CircularProgressIndicator, Divider, ElevatedButton, FilledButton,
    FloatingActionButton, Icon, IconButton, Icons, LinearProgressIndicator, ListTile, MaterialApp,
    NavigationBar, NavigationDestination, OutlinedButton, Radio, Scaffold, Slider, Switch, TextButton,
    ThemeData,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{Column, IntoWidget, Padding, Row, SizedBox, Text, Widget};

/// Pumps `home` in a `MaterialApp` with `theme` at `width` x `height`,
/// settles, and renders the frame.
fn render(theme: ThemeData, width: u32, height: u32, home: Widget) -> Vec<u8> {
    let mut t = WidgetTester::with_size(Size::new(f64::from(width), f64::from(height)));
    t.pump_widget(MaterialApp::new(home).theme(theme)).unwrap();
    t.pump_and_settle().unwrap();
    let list = t.display_list().unwrap();
    let mut scene = vello::Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

/// `content` padded on the scaffold background.
fn page<M>(content: impl IntoWidget<M>) -> Widget {
    Scaffold::new()
        .body(Padding::new(EdgeInsets::all(16.0)).child(content))
        .into_widget()
}

fn row(children: Vec<Widget>) -> Widget {
    Row::new(children)
        .spacing(8.0)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .into_widget()
}

fn column(children: Vec<Widget>) -> Widget {
    Column::new(children)
        .spacing(8.0)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into_widget()
}

fn buttons() -> Widget {
    let enabled = row(vec![
        ElevatedButton::new(Text::new("Elevated"))
            .on_pressed(|_| {})
            .into_widget(),
        FilledButton::new(Text::new("Filled"))
            .on_pressed(|_| {})
            .into_widget(),
        FilledButton::tonal(Text::new("Tonal"))
            .on_pressed(|_| {})
            .into_widget(),
        OutlinedButton::new(Text::new("Outlined"))
            .on_pressed(|_| {})
            .into_widget(),
        TextButton::new(Text::new("Text"))
            .on_pressed(|_| {})
            .into_widget(),
    ]);
    let disabled = row(vec![
        ElevatedButton::new(Text::new("Elevated")).into_widget(),
        FilledButton::new(Text::new("Filled")).into_widget(),
        FilledButton::tonal(Text::new("Tonal")).into_widget(),
        OutlinedButton::new(Text::new("Outlined")).into_widget(),
        TextButton::new(Text::new("Text")).into_widget(),
    ]);
    let with_icons = row(vec![
        FilledButton::icon(Icon::new(Icons::add()), Text::new("Add"))
            .on_pressed(|_| {})
            .into_widget(),
        OutlinedButton::icon(Icon::new(Icons::edit()), Text::new("Edit"))
            .on_pressed(|_| {})
            .into_widget(),
        TextButton::icon(Icon::new(Icons::delete()), Text::new("Delete"))
            .on_pressed(|_| {})
            .into_widget(),
    ]);
    let icon_buttons = row(vec![
        IconButton::new(Icon::new(Icons::favorite()))
            .on_pressed(|_| {})
            .into_widget(),
        IconButton::filled(Icon::new(Icons::settings()))
            .on_pressed(|_| {})
            .into_widget(),
        IconButton::filled_tonal(Icon::new(Icons::search()))
            .on_pressed(|_| {})
            .into_widget(),
        IconButton::outlined(Icon::new(Icons::star()))
            .on_pressed(|_| {})
            .into_widget(),
        IconButton::new(Icon::new(Icons::favorite())).into_widget(),
        IconButton::filled(Icon::new(Icons::settings())).into_widget(),
        IconButton::outlined(Icon::new(Icons::star())).into_widget(),
    ]);
    page(column(vec![enabled, disabled, with_icons, icon_buttons]))
}

fn selection() -> Widget {
    let checks = row(vec![
        Checkbox::new(false).on_changed(|_, _| {}).into_widget(),
        Checkbox::new(true).on_changed(|_, _| {}).into_widget(),
        Checkbox::tristate(None).on_changed(|_, _| {}).into_widget(),
        Checkbox::new(false).into_widget(),
        Checkbox::new(true).into_widget(),
    ]);
    let radios = row(vec![
        Radio::new(0, Some(1)).on_changed(|_, _| {}).into_widget(),
        Radio::new(1, Some(1)).on_changed(|_, _| {}).into_widget(),
        Radio::new(0, Some(1)).into_widget(),
        Radio::new(1, Some(1)).into_widget(),
    ]);
    let switches = row(vec![
        Switch::new(false).on_changed(|_, _| {}).into_widget(),
        Switch::new(true).on_changed(|_, _| {}).into_widget(),
        Switch::new(false).into_widget(),
        Switch::new(true).into_widget(),
    ]);
    let sliders = row(vec![
        SizedBox::new(200.0, 48.0)
            .child(Slider::new(0.3).on_changed(|_, _| {}))
            .into_widget(),
        SizedBox::new(200.0, 48.0)
            .child(Slider::new(0.5).divisions(4).on_changed(|_, _| {}))
            .into_widget(),
    ]);
    let progress = row(vec![
        SizedBox::new(200.0, 4.0)
            .child(LinearProgressIndicator::value(0.6))
            .into_widget(),
        CircularProgressIndicator::value(0.7).into_widget(),
    ]);
    page(column(vec![checks, radios, switches, sliders, progress]))
}

fn scaffold() -> Widget {
    Scaffold::new()
        .app_bar(
            AppBar::new()
                .leading(IconButton::new(Icon::new(Icons::menu())).on_pressed(|_| {}))
                .title(Text::new("Inbox"))
                .actions([
                    IconButton::new(Icon::new(Icons::search()))
                        .on_pressed(|_| {})
                        .into_widget(),
                    IconButton::new(Icon::new(Icons::more_vert()))
                        .on_pressed(|_| {})
                        .into_widget(),
                ]),
        )
        .body(Padding::new(EdgeInsets::all(16.0)).child(Text::new("Nothing new today.")))
        .floating_action_button(FloatingActionButton::new(Icon::new(Icons::edit())).on_pressed(|_| {}))
        .into_widget()
}

fn card_list() -> Widget {
    let card = Card::new(
        Column::new([
            ListTile::new()
                .leading(Icon::new(Icons::person()))
                .title(Text::new("Ada Lovelace"))
                .subtitle(Text::new("Analyst"))
                .trailing(Icon::new(Icons::chevron_right()))
                .on_tap(|_| {})
                .into_widget(),
            Divider::new().height(1.0).into_widget(),
            ListTile::new()
                .leading(Badge::count(3, Icon::new(Icons::home())))
                .title(Text::new("Selected"))
                .selected(true)
                .on_tap(|_| {})
                .into_widget(),
            ListTile::new()
                .leading(Icon::new(Icons::settings()))
                .title(Text::new("Disabled"))
                .enabled(false)
                .into_widget(),
        ])
        .main_axis_size(MainAxisSize::Min),
    );
    let chips = row(vec![
        Chip::new(Text::new("Chip")).into_widget(),
        Chip::new(Text::new("Starred"))
            .avatar(Icon::new(Icons::star()))
            .into_widget(),
        Chip::new(Text::new("Remove")).on_deleted(|_| {}).into_widget(),
    ]);
    let cards = row(vec![
        Card::filled(SizedBox::new(100.0, 48.0)).into_widget(),
        Card::outlined(SizedBox::new(100.0, 48.0)).into_widget(),
    ]);
    page(column(vec![card.into_widget(), chips, cards]))
}

fn fab_navigation() -> Widget {
    let fabs = row(vec![
        FloatingActionButton::small(Icon::new(Icons::add()))
            .on_pressed(|_| {})
            .into_widget(),
        FloatingActionButton::new(Icon::new(Icons::add()))
            .on_pressed(|_| {})
            .into_widget(),
        FloatingActionButton::large(Icon::new(Icons::add()))
            .on_pressed(|_| {})
            .into_widget(),
        FloatingActionButton::extended(Some(Icon::new(Icons::edit()).into_widget()), Text::new("Compose"))
            .on_pressed(|_| {})
            .into_widget(),
    ]);
    Scaffold::new()
        .body(Padding::new(EdgeInsets::all(16.0)).child(fabs))
        .bottom_navigation_bar(
            NavigationBar::new([
                NavigationDestination::new(Icon::new(Icons::home()), "Home"),
                NavigationDestination::new(Icon::new(Icons::search()), "Search"),
                NavigationDestination::new(Badge::new(Icon::new(Icons::person())), "Profile"),
                NavigationDestination::new(Icon::new(Icons::settings()), "Settings"),
            ])
            .selected_index(1),
        )
        .into_widget()
}

macro_rules! golden_pair {
    ($light:ident, $dark:ident, $name:literal, $w:expr, $h:expr, $build:expr) => {
        #[test]
        fn $light() {
            let rgba = render(ThemeData::light(), $w, $h, $build);
            assert_golden!(concat!("material/", $name, "_light"), rgba, $w, $h);
        }

        #[test]
        fn $dark() {
            let rgba = render(ThemeData::dark(), $w, $h, $build);
            assert_golden!(concat!("material/", $name, "_dark"), rgba, $w, $h);
        }
    };
}

golden_pair!(
    button_gallery_light,
    button_gallery_dark,
    "buttons",
    640,
    260,
    buttons()
);
golden_pair!(
    selection_controls_light,
    selection_controls_dark,
    "selection",
    480,
    300,
    selection()
);
golden_pair!(
    scaffold_app_bar_light,
    scaffold_app_bar_dark,
    "scaffold",
    360,
    400,
    scaffold()
);
golden_pair!(
    card_list_tiles_light,
    card_list_tiles_dark,
    "card_list",
    400,
    380,
    card_list()
);
golden_pair!(
    fab_navigation_bar_light,
    fab_navigation_bar_dark,
    "fab_navigation",
    420,
    260,
    fab_navigation()
);
