//! Comprehensive widget and unit tests for `CalendarDatePicker`,
//! `DatePickerDialog` / `show_date_picker`, and `TimePicker` /
//! `TimePickerDialog` / `show_time_picker`.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::{Drawn, app, drawn, same_color};
use molt_core::{Offset, Size, TextDirection};
use molt_material::{
    AppBar, CALENDAR_SUB_HEADER_HEIGHT, CalendarDatePicker, CalendarDatePickerState, ColorScheme,
    DAY_PICKER_ROW_HEIGHT, Date, DatePickerDialog, DatePickerDialogState, DatePickerEntryMode,
    DatePickerMode, DayPeriod, Dialog, IconButton, MONTH_SCROLL_DURATION, MaterialApp, Scaffold,
    TIME_PICKER_DIAL_SIZE, TextButton, TextField, TimeOfDay, TimePicker, TimePickerDialog,
    TimePickerDialogState, TimePickerEntryMode, TimePickerMode, TimePickerState, Weekday,
    dial_angle_for_hour, dial_angle_for_minute, dial_position_for_angle, parse_time_input, show_date_picker,
    show_time_picker, time_from_dial_offset,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Directionality, IntoWidget, LogicalKey, Navigator, NavigatorHandle, SizedBox, Text, Widget,
};

fn d(year: i32, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn navigator(t: &WidgetTester) -> NavigatorHandle {
    Navigator::of_element(t, t.find_by_type::<Navigator>()[0]).unwrap()
}

fn host_page() -> Widget {
    Scaffold::new()
        .app_bar(AppBar::new().title(Text::new("Pickers")))
        .body(SizedBox::expand())
        .into_widget()
}

fn calendar_state<R>(t: &WidgetTester, f: impl FnOnce(&CalendarDatePickerState) -> R) -> R {
    let el = t.find_by_type::<CalendarDatePicker>()[0];
    t.state::<CalendarDatePickerState, _>(el, f).unwrap()
}

fn date_dialog_state<R>(t: &WidgetTester, f: impl FnOnce(&DatePickerDialogState) -> R) -> R {
    let el = t.find_by_type::<DatePickerDialog>()[0];
    t.state::<DatePickerDialogState, _>(el, f).unwrap()
}

fn time_picker_state<R>(t: &WidgetTester, f: impl FnOnce(&TimePickerState) -> R) -> R {
    let el = t.find_by_type::<TimePicker>()[0];
    t.state::<TimePickerState, _>(el, f).unwrap()
}

fn time_dialog_state<R>(t: &WidgetTester, f: impl FnOnce(&TimePickerDialogState) -> R) -> R {
    let el = t.find_by_type::<TimePickerDialog>()[0];
    t.state::<TimePickerDialogState, _>(el, f).unwrap()
}

fn find_button_by_text(t: &WidgetTester, label: &str) -> molt_widgets::ElementId {
    let text_el = t.find_text(label)[0];
    t.find_by_type::<TextButton>()
        .into_iter()
        .find(|btn| t.owner().descendants(*btn).contains(&text_el))
        .unwrap_or_else(|| panic!("no TextButton containing {label:?}"))
}

// ---------------------------------------------------------------------------
// CalendarDatePicker tests.

#[test]
fn calendar_date_picker_initial_layout_and_selection() {
    let scheme = ColorScheme::light();
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let chosen_cb = Rc::clone(&chosen);
    let mut t = WidgetTester::new();
    t.pump_widget(app(SizedBox::from_options(Some(360.0), None).child(
        CalendarDatePicker::new(d(2026, 1, 1), d(2026, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 10))
            .on_date_changed(move |_, date| chosen_cb.borrow_mut().push(date)),
    )))
    .unwrap();

    let cal_el = t.find_by_type::<CalendarDatePicker>()[0];
    let cal_rect = t.rect(cal_el).unwrap();
    assert_eq!(cal_rect.width(), 360.0);
    assert_eq!(
        cal_rect.height(),
        CALENDAR_SUB_HEADER_HEIGHT + 7.0 * DAY_PICKER_ROW_HEIGHT
    );
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::mode),
        DatePickerMode::Day
    );
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::selected),
        Some(d(2026, 8, 17))
    );
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 8, 1)
    );
    assert_eq!(t.find_text("August 2026").len(), 1);

    // Selected day (17) has a primary-colored circular fill; today (10) has a
    // primary-colored circle stroke.
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|op| matches!(op, Drawn::Oval(_, p) if p.style == molt_paint::PaintStyle::Fill && same_color(p.color, scheme.primary))),
        "selected day should be painted with a primary filled circle"
    );
    assert!(
        ops.iter()
            .any(|op| matches!(op, Drawn::Oval(_, p) if p.style == molt_paint::PaintStyle::Stroke && same_color(p.color, scheme.primary))),
        "today should be painted with a primary outline circle"
    );

    // Tap day 22.
    t.tap(t.find_text("22")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::selected),
        Some(d(2026, 8, 22))
    );
    assert_eq!(*chosen.borrow(), vec![d(2026, 8, 22)]);
}

#[test]
fn calendar_date_picker_month_navigation_and_bounds() {
    let months = Rc::new(RefCell::new(Vec::new()));
    let months_cb = Rc::clone(&months);
    let mut t = WidgetTester::new();
    t.pump_widget(app(SizedBox::from_options(Some(360.0), None).child(
        CalendarDatePicker::new(d(2026, 7, 10), d(2026, 9, 20))
            .initial_date(d(2026, 8, 15))
            .current_date(d(2026, 8, 15))
            .on_displayed_month_changed(move |_, m| months_cb.borrow_mut().push(m)),
    )))
    .unwrap();

    // Two IconButtons: [0] = Previous month, [1] = Next month.
    let buttons = t.find_by_type::<IconButton>();
    assert_eq!(buttons.len(), 2);

    // Go to September 2026.
    t.tap(buttons[1]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 9, 1)
    );
    assert_eq!(t.find_text("September 2026").len(), 1);
    assert_eq!(*months.borrow(), vec![d(2026, 9, 1)]);

    // Next month button is now disabled at last_date's month (September).
    let buttons = t.find_by_type::<IconButton>();
    t.tap(buttons[1]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 9, 1)
    );

    // Go back twice to July 2026 (first_date's month).
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 8, 1)
    );
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 7, 1)
    );

    // Previous month is now disabled at July.
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 7, 1)
    );

    // Out-of-range day (July 5 < first_date July 10) cannot be selected.
    t.tap(t.find_text("5")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::selected),
        Some(d(2026, 8, 15))
    );
}

#[test]
fn calendar_date_picker_year_mode_switching_and_clamping() {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let months = Rc::new(RefCell::new(Vec::new()));
    let chosen_cb = Rc::clone(&chosen);
    let months_cb = Rc::clone(&months);
    let mut t = WidgetTester::new();
    // Feb 29, 2024 (leap day) -> switching to 2025 clamps to Feb 28, 2025.
    t.pump_widget(app(SizedBox::from_options(Some(360.0), None).child(
        CalendarDatePicker::new(d(2020, 1, 1), d(2030, 12, 31))
            .initial_date(d(2024, 2, 29))
            .current_date(d(2024, 2, 29))
            .on_date_changed(move |_, date| chosen_cb.borrow_mut().push(date))
            .on_displayed_month_changed(move |_, m| months_cb.borrow_mut().push(m)),
    )))
    .unwrap();

    // Tap "February 2024" mode toggle button.
    t.tap(t.find_text("February 2024")[0]);
    t.pump_duration(MONTH_SCROLL_DURATION).unwrap();
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::mode),
        DatePickerMode::Year
    );
    assert_eq!(t.find_text("2025").len(), 1);

    // Select 2025 -> returns to Day mode with Feb 28, 2025.
    t.tap(t.find_text("2025")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::mode),
        DatePickerMode::Day
    );
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::selected),
        Some(d(2025, 2, 28))
    );
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2025, 2, 1)
    );
    assert_eq!(*chosen.borrow(), vec![d(2025, 2, 28)]);
    assert_eq!(*months.borrow(), vec![d(2025, 2, 1)]);
}

#[test]
fn calendar_date_picker_initial_year_mode_and_first_day_of_week() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(SizedBox::from_options(Some(360.0), None).child(
        CalendarDatePicker::new(d(2024, 1, 1), d(2028, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 17))
            .initial_calendar_mode(DatePickerMode::Year)
            .first_day_of_week(Weekday::Monday),
    )))
    .unwrap();

    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::mode),
        DatePickerMode::Year
    );
    // Toggle back to Day mode by tapping the header title.
    t.tap(t.find_text("August 2026")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::mode),
        DatePickerMode::Day
    );

    // With Monday first, August 17, 2026 (a Monday) is in the leftmost column.
    let day17 = t.rect(t.find_text("17")[0]).unwrap();
    let day18 = t.rect(t.find_text("18")[0]).unwrap();
    let day23 = t.rect(t.find_text("23")[0]).unwrap();
    assert!(day17.left < day18.left);
    assert!(day18.left < day23.left);
    assert_eq!(day17.top, day23.top);
}

#[test]
fn calendar_date_picker_selectable_day_predicate_blocks_taps_and_keys() {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let chosen_cb = Rc::clone(&chosen);
    let mut t = WidgetTester::new();
    // Allow weekdays only (block Saturday and Sunday).
    t.pump_widget(app(SizedBox::from_options(Some(360.0), None).child(
        CalendarDatePicker::new(d(2026, 8, 1), d(2026, 8, 31))
            .initial_date(d(2026, 8, 14)) // Friday
            .current_date(d(2026, 8, 14))
            .selectable_day_predicate(|date| !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday))
            .on_date_changed(move |_, date| chosen_cb.borrow_mut().push(date)),
    )))
    .unwrap();

    // Aug 15 is Saturday -> tap ignored.
    t.tap(t.find_text("15")[0]);
    t.pump_and_settle().unwrap();
    assert!(chosen.borrow().is_empty());
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::selected),
        Some(d(2026, 8, 14))
    );

    // Aug 17 is Monday -> tap accepted.
    t.tap(t.find_text("17")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(*chosen.borrow(), vec![d(2026, 8, 17)]);

    // Tab to focus the day grid (mode button, prev/next arrows, then day grid).
    for _ in 0..5 {
        t.send_key_down_up(LogicalKey::Tab);
        t.pump().unwrap();
        if calendar_state(&t, CalendarDatePickerState::focused_day).is_some() {
            break;
        }
    }
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::focused_day),
        Some(d(2026, 8, 17))
    );

    // ArrowLeft from Monday Aug 17 skips Sunday Aug 16 and Saturday Aug 15 -> Friday Aug 14!
    assert!(t.send_key_down_up(LogicalKey::ArrowLeft));
    t.pump().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::focused_day),
        Some(d(2026, 8, 14))
    );

    // Enter selects the focused day (Aug 14).
    assert!(t.send_key_down_up(LogicalKey::Enter));
    t.pump_and_settle().unwrap();
    assert_eq!(*chosen.borrow(), vec![d(2026, 8, 17), d(2026, 8, 14)]);
}

#[test]
fn calendar_date_picker_keyboard_crosses_months_and_respects_rtl() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(Directionality::new(
        TextDirection::Rtl,
        SizedBox::from_options(Some(360.0), None).child(
            CalendarDatePicker::new(d(2026, 7, 1), d(2026, 9, 30))
                .initial_date(d(2026, 8, 31))
                .current_date(d(2026, 8, 31)),
        ),
    )))
    .unwrap();

    for _ in 0..6 {
        t.send_key_down_up(LogicalKey::Tab);
        t.pump().unwrap();
        if calendar_state(&t, CalendarDatePickerState::focused_day).is_some() {
            break;
        }
    }
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::focused_day),
        Some(d(2026, 8, 31))
    );

    // In RTL, ArrowLeft moves forward (+1 day) -> September 1, paging to September!
    assert!(t.send_key_down_up(LogicalKey::ArrowLeft));
    t.pump_and_settle().unwrap();
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::focused_day),
        Some(d(2026, 9, 1))
    );
    assert_eq!(
        calendar_state(&t, CalendarDatePickerState::displayed_month),
        d(2026, 9, 1)
    );
}

// ---------------------------------------------------------------------------
// DatePickerDialog & show_date_picker tests.

#[test]
fn show_date_picker_selects_and_confirms_date() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(host_page())).unwrap();
    let result = Rc::new(Cell::new(None));
    let confirmed = Rc::new(Cell::new(None));
    let nav = navigator(&t);

    let result_cb = Rc::clone(&result);
    let confirmed_cb = Rc::clone(&confirmed);
    show_date_picker(
        &mut t,
        nav,
        DatePickerDialog::new(d(2026, 1, 1), d(2026, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 17))
            .on_confirm(move |_, date| confirmed_cb.set(Some(date))),
        move |_, value| result_cb.set(value),
    )
    .unwrap();
    t.pump_and_settle().unwrap();

    assert_eq!(t.find_text("Select date").len(), 1);
    assert_eq!(t.find_text("Mon, Aug 17").len(), 1);

    // Pick Aug 25 -> header updates to "Tue, Aug 25".
    t.tap(t.find_text("25")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_text("Tue, Aug 25").len(), 1);
    assert_eq!(
        date_dialog_state(&t, DatePickerDialogState::selected_date),
        Some(d(2026, 8, 25))
    );

    // Confirm with OK -> dialog closes and returns Some(2026-08-25).
    t.tap(find_button_by_text(&t, "OK"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<DatePickerDialog>(), []);
    assert_eq!(result.get(), Some(d(2026, 8, 25)));
    assert_eq!(confirmed.get(), Some(d(2026, 8, 25)));
}

#[test]
fn show_date_picker_cancel_barrier_and_escape_return_none() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(host_page())).unwrap();
    let result = Rc::new(Cell::new(Some(d(2026, 1, 1))));
    let cancelled = Rc::new(Cell::new(false));
    let nav = navigator(&t);

    let open = |t: &mut WidgetTester, res: Rc<Cell<Option<Date>>>, cancel_flag: Rc<Cell<bool>>| {
        show_date_picker(
            t,
            nav,
            DatePickerDialog::new(d(2026, 1, 1), d(2026, 12, 31))
                .initial_date(d(2026, 8, 17))
                .current_date(d(2026, 8, 17))
                .on_cancel(move |_| cancel_flag.set(true)),
            move |_, value| res.set(value),
        )
        .unwrap();
        t.pump_and_settle().unwrap();
    };

    // Cancel button.
    open(&mut t, Rc::clone(&result), Rc::clone(&cancelled));
    t.tap(find_button_by_text(&t, "Cancel"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<Dialog>(), []);
    assert_eq!(result.get(), None);
    assert!(cancelled.get());

    // Barrier tap.
    result.set(Some(d(2026, 1, 1)));
    open(&mut t, Rc::clone(&result), Rc::clone(&cancelled));
    t.tap_at(Offset::new(10.0, 10.0));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<Dialog>(), []);
    assert_eq!(result.get(), None);

    // Escape key.
    result.set(Some(d(2026, 1, 1)));
    open(&mut t, Rc::clone(&result), Rc::clone(&cancelled));
    assert!(t.send_key_down_up(LogicalKey::Escape));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<Dialog>(), []);
    assert_eq!(result.get(), None);
}

#[test]
fn date_picker_dialog_entry_mode_toggle_and_validation() {
    let mut t = WidgetTester::new();
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(MaterialApp::new(host_page())).unwrap();
    let result = Rc::new(Cell::new(None));
    let mode_changes = Rc::new(RefCell::new(Vec::new()));
    let nav = navigator(&t);

    let result_cb = Rc::clone(&result);
    let mode_cb = Rc::clone(&mode_changes);
    show_date_picker(
        &mut t,
        nav,
        DatePickerDialog::new(d(2026, 1, 1), d(2026, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 17))
            .selectable_day_predicate(|date| date.day() != 13)
            .on_date_picker_mode_change(move |_, m| mode_cb.borrow_mut().push(m)),
        move |_, value| result_cb.set(value),
    )
    .unwrap();
    t.pump_and_settle().unwrap();

    // First IconButton in the dialog header is the Calendar <-> Input switch button.
    let header_toggle = t.find_by_type::<IconButton>()[0];
    t.tap(header_toggle);
    t.pump_and_settle().unwrap();
    assert_eq!(
        date_dialog_state(&t, DatePickerDialogState::entry_mode),
        DatePickerEntryMode::Input
    );
    assert_eq!(*mode_changes.borrow(), vec![DatePickerEntryMode::Input]);
    assert_eq!(t.find_by_type::<TextField>().len(), 1);

    // Replace text with invalid format via the TextField's controller.
    let field_el = t.find_by_type::<TextField>()[0];
    let controller = t
        .owner()
        .widget(field_el)
        .unwrap()
        .downcast_ref::<TextField>()
        .unwrap()
        .controller
        .unwrap();
    assert_eq!(controller.text(&t), "08/17/2026");

    controller.set_text(&mut t, "99/99/2026");
    t.pump().unwrap();
    t.tap(find_button_by_text(&t, "OK"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<DatePickerDialog>().len(), 1);
    assert_eq!(
        date_dialog_state(&t, |s| s.error_text().map(str::to_owned)),
        Some("Invalid format.".to_owned())
    );
    assert_eq!(t.find_text("Invalid format.").len(), 1);

    // Out-of-range / predicate-rejected date (day 13).
    controller.set_text(&mut t, "08/13/2026");
    t.pump().unwrap();
    t.tap(find_button_by_text(&t, "OK"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<DatePickerDialog>().len(), 1);
    assert_eq!(
        date_dialog_state(&t, |s| s.error_text().map(str::to_owned)),
        Some("Out of range.".to_owned())
    );

    // Valid date -> switch to calendar carries it over, then confirm.
    controller.set_text(&mut t, "09/05/2026");
    t.pump().unwrap();
    t.tap(t.find_by_type::<IconButton>()[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        date_dialog_state(&t, DatePickerDialogState::entry_mode),
        DatePickerEntryMode::Calendar
    );
    assert_eq!(
        date_dialog_state(&t, DatePickerDialogState::selected_date),
        Some(d(2026, 9, 5))
    );
    assert_eq!(t.find_text("Sat, Sep 5").len(), 1);

    t.tap(find_button_by_text(&t, "OK"));
    t.pump_and_settle().unwrap();
    assert_eq!(result.get(), Some(d(2026, 9, 5)));
}

#[test]
fn date_picker_dialog_locked_entry_modes_hide_toggle_button() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        DatePickerDialog::new(d(2026, 1, 1), d(2026, 12, 31))
            .initial_date(d(2026, 8, 17))
            .current_date(d(2026, 8, 17))
            .initial_entry_mode(DatePickerEntryMode::InputOnly),
    ))
    .unwrap();
    assert_eq!(t.find_by_type::<IconButton>(), []);
    assert_eq!(t.find_by_type::<TextField>().len(), 1);
}

// ---------------------------------------------------------------------------
// TimePicker, ClockDialPainter, TimePickerDialog & show_time_picker tests.

#[test]
fn time_picker_dial_math_and_input_parsing() {
    let size = Size::new(TIME_PICKER_DIAL_SIZE, TIME_PICKER_DIAL_SIZE);
    let center = size.center();

    // 12 o'clock is straight up (-PI/2), 3 o'clock is right (0).
    assert!((dial_angle_for_hour(12) + std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    assert!(dial_angle_for_hour(3).abs() < 1e-12);
    assert!(dial_angle_for_minute(15).abs() < 1e-12);

    // 12-hour mode: tapping 3 o'clock in AM gives 03:xx, in PM gives 15:xx.
    let three_outer = dial_position_for_angle(center, 102.0, dial_angle_for_hour(3));
    assert_eq!(
        time_from_dial_offset(
            three_outer,
            size,
            TimeOfDay::new(9, 15),
            TimePickerMode::Hour,
            false
        ),
        TimeOfDay::new(3, 15)
    );
    assert_eq!(
        time_from_dial_offset(
            three_outer,
            size,
            TimeOfDay::new(21, 15),
            TimePickerMode::Hour,
            false
        ),
        TimeOfDay::new(15, 15)
    );

    // 24-hour mode: outer ring -> 0..11, inner ring -> 12..23.
    let three_inner = dial_position_for_angle(center, 62.0, dial_angle_for_hour(3));
    assert_eq!(
        time_from_dial_offset(
            three_outer,
            size,
            TimeOfDay::new(0, 0),
            TimePickerMode::Hour,
            true
        ),
        TimeOfDay::new(3, 0)
    );
    assert_eq!(
        time_from_dial_offset(
            three_inner,
            size,
            TimeOfDay::new(0, 0),
            TimePickerMode::Hour,
            true
        ),
        TimeOfDay::new(15, 0)
    );
    let twelve_outer = dial_position_for_angle(center, 102.0, dial_angle_for_hour(0));
    let twelve_inner = dial_position_for_angle(center, 62.0, dial_angle_for_hour(0));
    assert_eq!(
        time_from_dial_offset(
            twelve_outer,
            size,
            TimeOfDay::new(10, 0),
            TimePickerMode::Hour,
            true
        ),
        TimeOfDay::new(0, 0)
    );
    assert_eq!(
        time_from_dial_offset(
            twelve_inner,
            size,
            TimeOfDay::new(10, 0),
            TimePickerMode::Hour,
            true
        ),
        TimeOfDay::new(12, 0)
    );

    // Minute mode: 6 o'clock -> 30, 9 o'clock -> 45.
    let six = dial_position_for_angle(center, 102.0, dial_angle_for_minute(30));
    assert_eq!(
        time_from_dial_offset(six, size, TimeOfDay::new(7, 0), TimePickerMode::Minute, false),
        TimeOfDay::new(7, 30)
    );

    // Text input parsing.
    assert_eq!(
        parse_time_input("12", "05", DayPeriod::Am, false),
        Some(TimeOfDay::new(0, 5))
    );
    assert_eq!(
        parse_time_input("12", "05", DayPeriod::Pm, false),
        Some(TimeOfDay::new(12, 5))
    );
    assert_eq!(
        parse_time_input("7", "30", DayPeriod::Pm, false),
        Some(TimeOfDay::new(19, 30))
    );
    assert_eq!(parse_time_input("0", "30", DayPeriod::Am, false), None);
    assert_eq!(parse_time_input("13", "30", DayPeriod::Am, false), None);
    assert_eq!(
        parse_time_input("00", "45", DayPeriod::Am, true),
        Some(TimeOfDay::new(0, 45))
    );
    assert_eq!(
        parse_time_input("23", "59", DayPeriod::Am, true),
        Some(TimeOfDay::new(23, 59))
    );
    assert_eq!(parse_time_input("24", "00", DayPeriod::Am, true), None);
    assert_eq!(parse_time_input("12", "60", DayPeriod::Am, true), None);
    assert_eq!(parse_time_input("ab", "10", DayPeriod::Am, true), None);
}

#[test]
fn time_picker_standalone_dial_am_pm_and_keyboard() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let changes_cb = Rc::clone(&changes);
    let mut t = WidgetTester::new();
    t.pump_widget(app(TimePicker::new(TimeOfDay::new(9, 15))
        .on_time_changed(move |_, time| changes_cb.borrow_mut().push(time))))
        .unwrap();

    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(9, 15)
    );
    assert_eq!(time_picker_state(&t, TimePickerState::mode), TimePickerMode::Hour);

    // Toggle AM -> PM.
    t.tap(t.find_text("PM")[0]);
    t.pump_and_settle().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(21, 15)
    );

    // Tap dial at 3 o'clock -> hour becomes 15 (3 PM) and auto-advances to Minute mode.
    let dial_el = t.find_by_type::<molt_widgets::Listener>()[0];
    let dial_rect = t.rect(dial_el).unwrap();
    let three_pos = dial_position_for_angle(dial_rect.center(), 102.0, dial_angle_for_hour(3));
    t.tap_at(three_pos);
    t.pump_and_settle().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(15, 15)
    );
    assert_eq!(
        time_picker_state(&t, TimePickerState::mode),
        TimePickerMode::Minute
    );

    // Drag dial from 6 o'clock (30) to 9 o'clock (45).
    let six_pos = dial_position_for_angle(dial_rect.center(), 102.0, dial_angle_for_minute(30));
    let nine_pos = dial_position_for_angle(dial_rect.center(), 102.0, dial_angle_for_minute(45));
    let mut g = t.start_gesture(six_pos);
    t.pump().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(15, 30)
    );
    g.move_to(&mut t, nine_pos);
    t.pump().unwrap();
    g.up(&mut t);
    t.pump_and_settle().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(15, 45)
    );

    // Keyboard: Tab past Hour, Minute, AM, PM to focus the dial, then ArrowUp
    // increments minute (45 -> 46) and ArrowDown decrements (46 -> 45).
    for _ in 0..5 {
        t.send_key_down_up(LogicalKey::Tab);
        t.pump().unwrap();
    }
    assert!(t.send_key_down_up(LogicalKey::ArrowUp));
    t.pump().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(15, 46)
    );
    assert!(t.send_key_down_up(LogicalKey::ArrowDown));
    t.pump().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(15, 45)
    );
    assert!(!changes.borrow().is_empty());
}

#[test]
fn time_picker_24_hour_inner_and_outer_ring() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        TimePicker::new(TimeOfDay::new(14, 30)).always_use_24_hour_format(true)
    ))
    .unwrap();

    // No AM/PM selector in 24-hour mode.
    assert_eq!(t.find_text("AM"), []);
    assert_eq!(t.find_text("PM"), []);

    let dial_el = t.find_by_type::<molt_widgets::Listener>()[0];
    let dial_rect = t.rect(dial_el).unwrap();

    // Tap inner ring at 6 o'clock -> 18:30.
    let inner_six = dial_position_for_angle(dial_rect.center(), 62.0, dial_angle_for_hour(6));
    t.tap_at(inner_six);
    t.pump_and_settle().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(18, 30)
    );

    // Switch back to Hour mode by tapping the hour header ("18").
    t.tap(t.find_text("18")[0]);
    t.pump().unwrap();
    assert_eq!(time_picker_state(&t, TimePickerState::mode), TimePickerMode::Hour);

    // Tap outer ring at 6 o'clock -> 06:30.
    let outer_six = dial_position_for_angle(dial_rect.center(), 102.0, dial_angle_for_hour(6));
    t.tap_at(outer_six);
    t.pump_and_settle().unwrap();
    assert_eq!(
        time_picker_state(&t, TimePickerState::time),
        TimeOfDay::new(6, 30)
    );
}

#[test]
fn show_time_picker_confirms_cancels_and_validates_input_mode() {
    let mut t = WidgetTester::new();
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(MaterialApp::new(host_page())).unwrap();
    let result = Rc::new(Cell::new(None));
    let nav = navigator(&t);

    // Open in dial mode, pick hour + minute, confirm.
    let res_cb = Rc::clone(&result);
    show_time_picker(
        &mut t,
        nav,
        TimePickerDialog::new(TimeOfDay::new(8, 0)),
        move |_, time| res_cb.set(time),
    )
    .unwrap();
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_text("Select time").len(), 1);

    // Toggle to PM and confirm.
    t.tap(t.find_text("PM")[0]);
    t.pump().unwrap();
    assert_eq!(
        time_dialog_state(&t, TimePickerDialogState::time),
        TimeOfDay::new(20, 0)
    );

    // Switch to input mode via keyboard IconButton.
    let toggle_btn = t.find_by_type::<IconButton>()[0];
    t.tap(toggle_btn);
    t.pump_and_settle().unwrap();
    assert_eq!(
        time_dialog_state(&t, TimePickerDialogState::entry_mode),
        TimePickerEntryMode::Input
    );
    assert_eq!(t.find_text("Enter time").len(), 1);
    let fields = t.find_by_type::<TextField>();
    assert_eq!(fields.len(), 2);

    let hour_ctrl = t
        .owner()
        .widget(fields[0])
        .unwrap()
        .downcast_ref::<TextField>()
        .unwrap()
        .controller
        .unwrap();
    let min_ctrl = t
        .owner()
        .widget(fields[1])
        .unwrap()
        .downcast_ref::<TextField>()
        .unwrap()
        .controller
        .unwrap();
    assert_eq!(hour_ctrl.text(&t), "08");
    assert_eq!(min_ctrl.text(&t), "00");

    // Enter invalid hour (15 in 12h mode) -> OK shows error and stays open.
    hour_ctrl.set_text(&mut t, "15");
    t.pump().unwrap();
    t.tap(find_button_by_text(&t, "OK"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<TimePickerDialog>().len(), 1);
    assert_eq!(
        time_dialog_state(&t, |s| s.error_text().map(str::to_owned)),
        Some("Enter a valid time".to_owned())
    );

    // Fix to 09:45 PM -> 21:45, confirm.
    hour_ctrl.set_text(&mut t, "09");
    min_ctrl.set_text(&mut t, "45");
    t.pump().unwrap();
    t.tap(find_button_by_text(&t, "OK"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<TimePickerDialog>(), []);
    assert_eq!(result.get(), Some(TimeOfDay::new(21, 45)));

    // Re-open and cancel -> returns None.
    result.set(Some(TimeOfDay::new(1, 0)));
    let res_cb = Rc::clone(&result);
    show_time_picker(
        &mut t,
        nav,
        TimePickerDialog::new(TimeOfDay::new(10, 30)),
        move |_, time| res_cb.set(time),
    )
    .unwrap();
    t.pump_and_settle().unwrap();
    t.tap(find_button_by_text(&t, "Cancel"));
    t.pump_and_settle().unwrap();
    assert_eq!(t.find_by_type::<TimePickerDialog>(), []);
    assert_eq!(result.get(), None);
}

#[test]
fn time_picker_non_five_minute_draws_selector_center_dot() {
    let scheme = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        TimePicker::new(TimeOfDay::new(10, 17)).initial_mode(TimePickerMode::Minute)
    ))
    .unwrap();
    let ops = drawn(&t);
    // Selector dot is an 8x8 oval filled with on_primary.
    assert!(
        ops.iter().any(|op| matches!(
            op,
            Drawn::Oval(r, p) if (r.width() - 8.0).abs() < 1e-6 && same_color(p.color, scheme.on_primary)
        )),
        "minute 17 (between 15 and 20) should paint an on_primary selector dot"
    );
}
