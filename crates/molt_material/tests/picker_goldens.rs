//! Golden images of `CalendarDatePicker`, `DatePickerDialog`, and
//! `TimePickerDialog` in the light and dark baseline themes. Run with
//! `UPDATE_GOLDENS=1` to regenerate them.

#![allow(clippy::unwrap_used, reason = "tests")]

use molt_core::{Affine, EdgeInsets, Size};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_material::{
    AppBar, CalendarDatePicker, Date, DatePickerDialog, DatePickerEntryMode, DatePickerMode, MaterialApp,
    Scaffold, ThemeData, TimeOfDay, TimePickerDialog, TimePickerEntryMode, Weekday, show_date_picker,
    show_time_picker,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{Center, IntoWidget, Navigator, Padding, SizedBox, Text, Widget};

fn d(year: i32, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn render(theme: ThemeData, width: u32, height: u32, home: Widget, act: fn(&mut WidgetTester)) -> Vec<u8> {
    let mut t = WidgetTester::with_size(Size::new(f64::from(width), f64::from(height)));
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(MaterialApp::new(home).theme(theme)).unwrap();
    t.pump_and_settle().unwrap();
    act(&mut t);
    let list = t.display_list().unwrap();
    let mut scene = vello::Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

fn nothing(_: &mut WidgetTester) {}

fn calendar_day_page() -> Widget {
    Scaffold::new()
        .body(
            Center::new().child(
                SizedBox::from_options(Some(360.0), None).child(
                    CalendarDatePicker::new(d(2026, 1, 1), d(2026, 12, 31))
                        .initial_date(d(2026, 8, 17))
                        .current_date(d(2026, 8, 12))
                        .selectable_day_predicate(|date| date.weekday() != Weekday::Sunday),
                ),
            ),
        )
        .into_widget()
}

fn calendar_year_page() -> Widget {
    Scaffold::new()
        .body(
            Center::new().child(
                SizedBox::from_options(Some(360.0), None).child(
                    CalendarDatePicker::new(d(2020, 1, 1), d(2035, 12, 31))
                        .initial_date(d(2026, 8, 17))
                        .current_date(d(2024, 8, 17))
                        .initial_calendar_mode(DatePickerMode::Year),
                ),
            ),
        )
        .into_widget()
}

fn dialog_backdrop() -> Widget {
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new("Pickers")))
        .body(Padding::new(EdgeInsets::all(16.0)).child(Text::new("Content behind the picker.")))
        .into_widget()
}

fn open_date_picker_calendar(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    show_date_picker(
        t,
        nav,
        DatePickerDialog::new(d(2026, 1, 1), d(2026, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 12)),
        |_, _| {},
    )
    .unwrap();
    t.pump_and_settle().unwrap();
}

fn open_date_picker_input(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    show_date_picker(
        t,
        nav,
        DatePickerDialog::new(d(2026, 1, 1), d(2026, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 12))
            .initial_entry_mode(DatePickerEntryMode::Input),
        |_, _| {},
    )
    .unwrap();
    t.pump_and_settle().unwrap();
}

fn open_time_picker_12h(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    show_time_picker(t, nav, TimePickerDialog::new(TimeOfDay::new(7, 30)), |_, _| {}).unwrap();
    t.pump_and_settle().unwrap();
}

fn open_time_picker_24h(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    show_time_picker(
        t,
        nav,
        TimePickerDialog::new(TimeOfDay::new(15, 45)).always_use_24_hour_format(true),
        |_, _| {},
    )
    .unwrap();
    t.pump_and_settle().unwrap();
}

fn open_time_picker_input(t: &mut WidgetTester) {
    let nav = Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap();
    show_time_picker(
        t,
        nav,
        TimePickerDialog::new(TimeOfDay::new(19, 30)).initial_entry_mode(TimePickerEntryMode::Input),
        |_, _| {},
    )
    .unwrap();
    t.pump_and_settle().unwrap();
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
    calendar_date_picker_day_light,
    calendar_date_picker_day_dark,
    "calendar_date_picker_day",
    400,
    380,
    calendar_day_page(),
    nothing
);

golden_pair!(
    calendar_date_picker_year_light,
    calendar_date_picker_year_dark,
    "calendar_date_picker_year",
    400,
    380,
    calendar_year_page(),
    nothing
);

golden_pair!(
    date_picker_dialog_light,
    date_picker_dialog_dark,
    "date_picker_dialog",
    420,
    600,
    dialog_backdrop(),
    open_date_picker_calendar
);

golden_pair!(
    date_picker_dialog_input_light,
    date_picker_dialog_input_dark,
    "date_picker_dialog_input",
    420,
    400,
    dialog_backdrop(),
    open_date_picker_input
);

golden_pair!(
    time_picker_dialog_12h_light,
    time_picker_dialog_12h_dark,
    "time_picker_dialog_12h",
    420,
    560,
    dialog_backdrop(),
    open_time_picker_12h
);

golden_pair!(
    time_picker_dialog_24h_light,
    time_picker_dialog_24h_dark,
    "time_picker_dialog_24h",
    420,
    560,
    dialog_backdrop(),
    open_time_picker_24h
);

golden_pair!(
    time_picker_dialog_input_light,
    time_picker_dialog_input_dark,
    "time_picker_dialog_input",
    420,
    360,
    dialog_backdrop(),
    open_time_picker_input
);
