//! The calendar grid of the date picker, with month paging and a year
//! list. Flutter's `calendar_date_picker.dart`.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, curves};
use molt_core::{Color, CrossAxisAlignment, EdgeInsets, FlexFit, MainAxisAlignment, TextDirection};
use molt_paint::{Border, BorderSide, BoxDecoration, BoxShape};
use molt_text::TextStyle;
use molt_widgets::{
    ActivateIntent, BuildCx, Center, Column, DecoratedBox, DirectionalFocusIntent, Directionality, EventCx,
    Expanded, Flexible, FocusableActionDetector, GridView, IntoWidget, PageController, PageView, Positioned,
    RotationTransition, Row, ScrollController, Semantics, SemanticsProperties, SizedBox, SliverGridDelegate,
    Spacer, Stack, State, StateHandle, StatefulWidget, StatelessWidget, Text, TraversalDirection,
    ValueCallback, Widget,
};

use crate::buttons::state_layer;
use crate::date::{Date, Weekday};
use crate::divider::Divider;
use crate::dropdown::arrow_drop_down;
use crate::icon_button::IconButton;
use crate::icons::{Icon, Icons};
use crate::ink::InkWell;
use crate::material::alpha_blend;
use crate::shape::MaterialShape;
use crate::theme::Theme;
use crate::tooltip::Tooltip;

/// How long paging to another month by a button or key takes, and the turn
/// of the arrow of the year button.
pub const MONTH_SCROLL_DURATION: Duration = Duration::from_millis(200);
/// Height of a week in the calendar, when there is room for it.
pub const DAY_PICKER_ROW_HEIGHT: f64 = 42.0;
/// Height of the row with the month's name and the arrows.
pub const CALENDAR_SUB_HEADER_HEIGHT: f64 = 52.0;
/// Weekday names and six weeks.
const DAY_PICKER_ROWS: usize = 7;
const MONTH_PICKER_PADDING: f64 = 8.0;
const MONTH_NAV_BUTTONS_WIDTH: f64 = 108.0;
const YEAR_PICKER_COLUMNS: usize = 3;
const YEAR_PICKER_PADDING: f64 = 16.0;
const YEAR_PICKER_ROW_HEIGHT: f64 = 52.0;
const YEAR_PICKER_ROW_SPACING: f64 = 8.0;
/// A shorter list of years is centered among this many cells.
const MIN_YEARS: usize = 18;

/// Whether a calendar shows days or years. Flutter's `DatePickerMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DatePickerMode {
    /// A month of days.
    #[default]
    Day,
    /// A list of years.
    Year,
}

/// Decides whether a day can be chosen. Flutter's
/// `SelectableDayPredicate`.
pub type SelectableDayPredicate = Rc<dyn Fn(Date) -> bool>;

/// A month at a time of days to choose from, with buttons to page through
/// the months and a list of years behind the month's name. Flutter's
/// `CalendarDatePicker`, 346 high.
///
/// Keyboard: the days are one focus stop; arrow keys move among them,
/// turning the page past the ends of the month, and Enter or Space chooses
/// the focused day.
#[derive(Clone)]
pub struct CalendarDatePicker {
    /// The day selected at first; nothing when unset.
    pub initial_date: Option<Date>,
    /// The earliest day that can be chosen.
    pub first_date: Date,
    /// The latest day that can be chosen.
    pub last_date: Date,
    /// Today, which gets an outline; [`Date::today_utc`] when unset.
    pub current_date: Option<Date>,
    /// Called with the day chosen.
    pub on_date_changed: Option<ValueCallback<Date>>,
    /// Called with the first day of a month when it comes into view.
    pub on_displayed_month_changed: Option<ValueCallback<Date>>,
    /// Whether days or years show at first.
    pub initial_calendar_mode: DatePickerMode,
    /// Which days between the first and the last can be chosen; all when
    /// unset.
    pub selectable_day_predicate: Option<SelectableDayPredicate>,
    /// The first column of the calendar.
    pub first_day_of_week: Weekday,
}

impl fmt::Debug for CalendarDatePicker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CalendarDatePicker")
            .field("initial_date", &self.initial_date)
            .field("first_date", &self.first_date)
            .field("last_date", &self.last_date)
            .finish_non_exhaustive()
    }
}

impl CalendarDatePicker {
    /// A calendar of the days from `first_date` to `last_date` (swapped
    /// when out of order).
    pub fn new(first_date: Date, last_date: Date) -> Self {
        Self {
            initial_date: None,
            first_date: first_date.min(last_date),
            last_date: last_date.max(first_date),
            current_date: None,
            on_date_changed: None,
            on_displayed_month_changed: None,
            initial_calendar_mode: DatePickerMode::Day,
            selectable_day_predicate: None,
            first_day_of_week: Weekday::Sunday,
        }
    }

    /// Sets the day selected at first.
    #[must_use]
    pub fn initial_date(mut self, date: Date) -> Self {
        self.initial_date = Some(date);
        self
    }

    /// Sets which day is today.
    #[must_use]
    pub fn current_date(mut self, date: Date) -> Self {
        self.current_date = Some(date);
        self
    }

    /// Sets the callback for the day chosen.
    #[must_use]
    pub fn on_date_changed(mut self, f: impl Fn(&mut EventCx<'_>, Date) + 'static) -> Self {
        self.on_date_changed = Some(Rc::new(f));
        self
    }

    /// Sets the callback for the month in view.
    #[must_use]
    pub fn on_displayed_month_changed(mut self, f: impl Fn(&mut EventCx<'_>, Date) + 'static) -> Self {
        self.on_displayed_month_changed = Some(Rc::new(f));
        self
    }

    /// Sets whether days or years show at first.
    #[must_use]
    pub fn initial_calendar_mode(mut self, mode: DatePickerMode) -> Self {
        self.initial_calendar_mode = mode;
        self
    }

    /// Sets which days can be chosen.
    #[must_use]
    pub fn selectable_day_predicate(mut self, f: impl Fn(Date) -> bool + 'static) -> Self {
        self.selectable_day_predicate = Some(Rc::new(f));
        self
    }

    /// Sets the first column of the calendar.
    #[must_use]
    pub fn first_day_of_week(mut self, day: Weekday) -> Self {
        self.first_day_of_week = day;
        self
    }

    /// Whether `date` can be chosen.
    pub fn is_selectable(&self, date: Date) -> bool {
        date >= self.first_date
            && date <= self.last_date
            && self.selectable_day_predicate.as_ref().is_none_or(|f| f(date))
    }

    fn today(&self) -> Date {
        self.current_date.unwrap_or_else(Date::today_utc)
    }

    fn page_of(&self, date: Date) -> usize {
        usize::try_from(self.first_date.months_until(date)).unwrap_or(0)
    }

    fn month_of_page(&self, page: usize) -> Date {
        let first = Date::first_of_month(self.first_date.year(), self.first_date.month());
        first.add_months(i32::try_from(page).unwrap_or(i32::MAX))
    }

    /// The day to focus in `month`: `day` of the month if it can be
    /// chosen, or else the first that can. Flutter's
    /// `_focusableDayForMonth`.
    fn focusable_day(&self, month: Date, day: u8) -> Option<Date> {
        let same = Date::clamped(month.year(), month.month(), day);
        if same.day() == day && self.is_selectable(same) {
            return Some(same);
        }
        (1..=31)
            .filter_map(|d| Date::new(month.year(), month.month(), d))
            .find(|d| self.is_selectable(*d))
    }

    /// The first day that can be chosen from `date` on, in steps of `days`.
    fn next_selectable(&self, date: Date, days: i64) -> Option<Date> {
        let mut next = date.add_days(days);
        while next >= self.first_date && next <= self.last_date {
            if self.is_selectable(next) {
                return Some(next);
            }
            next = next.add_days(days);
        }
        None
    }
}

/// The state of a [`CalendarDatePicker`].
#[derive(Debug)]
pub struct CalendarDatePickerState {
    mode: DatePickerMode,
    selected: Option<Date>,
    month: Date,
    pages: PageController,
    years: ScrollController,
    focused_day: Option<Date>,
    has_focus: bool,
    arrow: AnimationController,
}

impl CalendarDatePickerState {
    /// Whether days or years show.
    pub fn mode(&self) -> DatePickerMode {
        self.mode
    }

    /// The day selected.
    pub fn selected(&self) -> Option<Date> {
        self.selected
    }

    /// The first day of the month in view.
    pub fn displayed_month(&self) -> Date {
        self.month
    }

    /// The day the arrow keys are on.
    pub fn focused_day(&self) -> Option<Date> {
        self.has_focus.then_some(self.focused_day).flatten()
    }

    fn show_month(&mut self, widget: &CalendarDatePicker, date: Date) {
        self.month = Date::first_of_month(date.year(), date.month());
        self.pages = PageController::with_initial_page(widget.page_of(date));
    }

    fn set_mode(&mut self, widget: &CalendarDatePicker, mode: DatePickerMode) {
        self.mode = mode;
        match mode {
            DatePickerMode::Day => {
                self.show_month(widget, self.month);
                self.arrow.reverse(None);
            }
            DatePickerMode::Year => {
                self.years = year_scroll_controller(widget, self.month.year());
                self.arrow.forward(None);
            }
        }
    }
}

/// How many years the list has and how many empty cells come before them.
fn year_cells(widget: &CalendarDatePicker) -> (usize, usize) {
    let years = usize::try_from(widget.last_date.year() - widget.first_date.year() + 1).unwrap_or(1);
    (years, MIN_YEARS.saturating_sub(years) / 2)
}

/// Scrolls so the selected year is in the third row of a long list.
fn year_scroll_controller(widget: &CalendarDatePicker, year: i32) -> ScrollController {
    let (years, _) = year_cells(widget);
    let row = usize::try_from(year - widget.first_date.year()).unwrap_or(0) / YEAR_PICKER_COLUMNS;
    #[allow(clippy::cast_precision_loss)]
    let offset = if years < MIN_YEARS {
        0.0
    } else {
        row.saturating_sub(2) as f64 * YEAR_PICKER_ROW_HEIGHT
    };
    ScrollController::with_initial_offset(offset)
}

impl StatefulWidget for CalendarDatePicker {
    type State = CalendarDatePickerState;

    fn create_state(&self) -> CalendarDatePickerState {
        let shown = self
            .initial_date
            .unwrap_or_else(|| self.today())
            .clamp_to(self.first_date, self.last_date);
        let year_mode = self.initial_calendar_mode == DatePickerMode::Year;
        CalendarDatePickerState {
            mode: self.initial_calendar_mode,
            selected: self.initial_date,
            month: Date::first_of_month(shown.year(), shown.month()),
            pages: PageController::with_initial_page(self.page_of(shown)),
            years: year_scroll_controller(self, shown.year()),
            focused_day: None,
            has_focus: false,
            arrow: AnimationController::new(MONTH_SCROLL_DURATION).with_value(f64::from(u8::from(year_mode))),
        }
    }
}

type Handle = StateHandle<CalendarDatePickerState>;

/// Turns the page to the month of `date`.
fn go_to_month(cx: &mut EventCx<'_>, handle: Handle, widget: &CalendarDatePicker, date: Date) {
    if let Some(pages) = handle.read(cx, |s| s.pages) {
        pages.animate_to_page(cx, widget.page_of(date), MONTH_SCROLL_DURATION, curves::EASE);
    }
}

fn choose_day(cx: &mut EventCx<'_>, handle: Handle, widget: &CalendarDatePicker, date: Date) {
    handle.set_state(cx, |s| {
        s.selected = Some(date);
        s.focused_day = Some(date);
    });
    if let Some(f) = &widget.on_date_changed {
        f(cx, date);
    }
}

fn choose_year(cx: &mut EventCx<'_>, handle: Handle, widget: &CalendarDatePicker, year: i32) {
    let mut chosen = None;
    let mut month_changed = None;
    handle.set_state(cx, |s| {
        // The selected day stays when it exists in that year and month.
        let day = s.selected.map_or(1, Date::day);
        let old = s.month;
        let date = Date::clamped(year, s.month.month(), day).clamp_to(widget.first_date, widget.last_date);
        s.month = Date::first_of_month(date.year(), date.month());
        if s.month != old {
            month_changed = Some(s.month);
        }
        s.set_mode(widget, DatePickerMode::Day);
        if widget.is_selectable(date) {
            s.selected = Some(date);
            s.focused_day = Some(date);
            chosen = Some(date);
        }
    });
    handle.start_ticker(cx);
    if let (Some(month), Some(f)) = (month_changed, &widget.on_displayed_month_changed) {
        f(cx, month);
    }
    if let (Some(date), Some(f)) = (chosen, &widget.on_date_changed) {
        f(cx, date);
    }
}

impl State<CalendarDatePicker> for CalendarDatePickerState {
    fn did_update_widget(&mut self, old: &CalendarDatePicker, new: &CalendarDatePicker) {
        if old.initial_date != new.initial_date {
            self.selected = new.initial_date;
        }
        if old.first_date != new.first_date || old.last_date != new.last_date {
            self.show_month(new, self.month.clamp_to(new.first_date, new.last_date));
        }
    }

    fn on_tick(&mut self, _widget: &CalendarDatePicker, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let r = self.arrow.tick(elapsed);
        if r.changed {
            cx.mark_needs_build();
        }
        if !r.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &CalendarDatePicker, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        let body = match self.mode {
            DatePickerMode::Day => self.month_picker(widget, handle, cx),
            DatePickerMode::Year => self.year_picker(widget, handle, cx),
        };
        let height = CALENDAR_SUB_HEADER_HEIGHT + 7.0 * DAY_PICKER_ROW_HEIGHT;
        SizedBox::from_options(None, Some(height))
            .child(Stack::new([
                Positioned::fill(body)
                    .top(if self.mode == DatePickerMode::Year {
                        CALENDAR_SUB_HEADER_HEIGHT
                    } else {
                        0.0
                    })
                    .into_widget(),
                Positioned::new(self.mode_button(widget, handle, cx))
                    .left(0.0)
                    .right(0.0)
                    .top(0.0)
                    .into_widget(),
            ]))
            .into_widget()
    }
}

impl CalendarDatePickerState {
    /// The month's name, which switches between days and years.
    fn mode_button(&self, widget: &CalendarDatePicker, handle: Handle, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let color = theme.color_scheme.on_surface.scale_alpha(0.6);
        let style = theme.text_theme.title_small.clone().with_color(color);
        let title = self.month.format_month_year();
        let turns = 0.5 * self.arrow.value();
        let content = SizedBox::from_options(None, Some(CALENDAR_SUB_HEADER_HEIGHT)).child(
            molt_widgets::Padding::new(EdgeInsets::symmetric(8.0, 0.0)).child(
                Row::new([
                    Flexible::new(
                        Text::new(title.clone())
                            .style(style)
                            .overflow(molt_text::TextOverflow::Ellipsis),
                    )
                    .into_widget(),
                    RotationTransition::new(turns)
                        .child(Icon::new(arrow_drop_down()).color(color))
                        .into_widget(),
                ])
                .main_axis_size(molt_core::MainAxisSize::Min),
            ),
        );
        let config = widget.clone();
        let button = InkWell::new().child(content).on_tap(move |cx| {
            handle.set_state(cx, |s| {
                let mode = match s.mode {
                    DatePickerMode::Day => DatePickerMode::Year,
                    DatePickerMode::Year => DatePickerMode::Day,
                };
                s.set_mode(&config, mode);
            });
            handle.start_ticker(cx);
        });
        let label = SemanticsProperties {
            label: Some("Select year".to_owned()),
            value: Some(title),
            button: Some(true),
            ..SemanticsProperties::default()
        };
        let mut row = vec![
            Flexible::new(Semantics::new(label, button).excluding(true))
                .fit(FlexFit::Loose)
                .into_widget(),
        ];
        if self.mode == DatePickerMode::Day {
            // Leaves the arrows below to the month picker.
            row.push(SizedBox::new(MONTH_NAV_BUTTONS_WIDTH, 0.0).into_widget());
        }
        molt_widgets::PaddingDirectional::new(molt_core::EdgeInsetsDirectional {
            start: 16.0,
            top: 0.0,
            end: 4.0,
            bottom: 0.0,
        })
        .child(Row::new(row).main_axis_alignment(MainAxisAlignment::SpaceBetween))
        .into_widget()
    }

    fn month_arrow(&self, widget: &CalendarDatePicker, handle: Handle, step: i32, rtl: bool) -> Widget {
        let target = self.month.add_months(step);
        let enabled = if step < 0 {
            self.month > Date::first_of_month(widget.first_date.year(), widget.first_date.month())
        } else {
            self.month < Date::first_of_month(widget.last_date.year(), widget.last_date.month())
        };
        let (icon, message) = if step < 0 {
            (Icons::chevron_left(), "Previous month")
        } else {
            (Icons::chevron_right(), "Next month")
        };
        let icon = match (rtl, step < 0) {
            (true, true) => Icons::chevron_right(),
            (true, false) => Icons::chevron_left(),
            _ => icon,
        };
        let mut button = IconButton::new(Icon::new(icon));
        if enabled {
            let config = widget.clone();
            button = button.on_pressed(move |cx| go_to_month(cx, handle, &config, target));
            Tooltip::new(message, button).into_widget()
        } else {
            button.into_widget()
        }
    }

    /// The arrows and the pages of days.
    fn month_picker(&self, widget: &CalendarDatePicker, handle: Handle, cx: &mut BuildCx<'_>) -> Widget {
        let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        let theme = Theme::of(cx);
        let color = theme.color_scheme.on_surface.scale_alpha(0.6);
        let arrows = molt_widgets::PaddingDirectional::new(molt_core::EdgeInsetsDirectional {
            start: 16.0,
            top: 0.0,
            end: 4.0,
            bottom: 0.0,
        })
        .child(Row::new([
            Spacer::new().into_widget(),
            self.month_arrow(widget, handle, -1, rtl),
            self.month_arrow(widget, handle, 1, rtl),
        ]));
        let arrows = crate::icon_theme::IconTheme::merge(
            crate::icon_theme::IconThemeData::new().with_color(color),
            SizedBox::from_options(None, Some(CALENDAR_SUB_HEADER_HEIGHT)).child(arrows),
        );
        let config = widget.clone();
        let selected = self.selected;
        let focused = self.focused_day();
        let pages = PageView::builder(Some(widget.page_of(widget.last_date) + 1), move |_, page| {
            Some(
                MonthGrid {
                    month: config.month_of_page(page),
                    selected,
                    focused,
                    config: config.clone(),
                    handle,
                }
                .into_widget(),
            )
        })
        .controller(self.pages)
        .reverse(rtl);
        let config = widget.clone();
        let pages = pages.on_page_changed(move |cx, page| {
            let month = config.month_of_page(page);
            let mut changed = false;
            handle.set_state(cx, |s| {
                changed = s.month != month;
                s.month = month;
                if let Some(day) = s.focused_day
                    && !day.is_same_month(month)
                {
                    s.focused_day = config.focusable_day(month, day.day());
                }
            });
            if let (true, Some(f)) = (changed, &config.on_displayed_month_changed) {
                f(cx, month);
            }
        });
        Column::new([
            arrows.into_widget(),
            Expanded::new(Self::keyboard(widget, handle, rtl, pages.into_widget())).into_widget(),
        ])
        .into_widget()
    }

    /// One focus stop for all days, with the arrow keys.
    fn keyboard(widget: &CalendarDatePicker, handle: Handle, rtl: bool, child: Widget) -> Widget {
        let on_focus = widget.clone();
        let on_arrow = widget.clone();
        let on_enter = widget.clone();
        FocusableActionDetector::new(child)
            .on_focus_change(move |cx, has_focus| {
                handle.set_state(cx, |s| {
                    s.has_focus = has_focus;
                    if has_focus && s.focused_day.is_none_or(|d| !d.is_same_month(s.month)) {
                        let selected = s.selected.filter(|d| d.is_same_month(s.month));
                        let today = Some(on_focus.today()).filter(|d| d.is_same_month(s.month));
                        let day = selected.or(today).map_or(1, Date::day);
                        s.focused_day = on_focus.focusable_day(s.month, day);
                    }
                });
            })
            .on::<DirectionalFocusIntent>(move |cx, intent| {
                let days = match intent.direction {
                    TraversalDirection::Up => -7,
                    TraversalDirection::Down => 7,
                    TraversalDirection::Left if rtl => 1,
                    TraversalDirection::Right if rtl => -1,
                    TraversalDirection::Left => -1,
                    TraversalDirection::Right => 1,
                };
                let Some((Some(day), month)) = handle.read(cx, |s| (s.focused_day, s.month)) else {
                    return;
                };
                let Some(next) = on_arrow.next_selectable(day, days) else {
                    return;
                };
                handle.set_state(cx, |s| s.focused_day = Some(next));
                if !next.is_same_month(month) {
                    go_to_month(cx, handle, &on_arrow, next);
                }
            })
            .on::<ActivateIntent>(move |cx, _| {
                if let Some(Some(day)) = handle.read(cx, |s| s.focused_day) {
                    choose_day(cx, handle, &on_enter, day);
                }
            })
            .into_widget()
    }

    fn year_picker(&self, widget: &CalendarDatePicker, handle: Handle, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = theme.color_scheme;
        let style = theme.text_theme.body_large.clone();
        let (years, before) = year_cells(widget);
        let config = widget.clone();
        let today = widget.today().year();
        let current = self.selected.map_or(self.month.year(), Date::year);
        let grid = GridView::builder(
            SliverGridDelegate::FixedCrossAxisCount {
                cross_axis_count: YEAR_PICKER_COLUMNS,
                main_axis_spacing: 0.0,
                cross_axis_spacing: YEAR_PICKER_ROW_SPACING,
                child_aspect_ratio: 1.0,
                main_axis_extent: Some(YEAR_PICKER_ROW_HEIGHT),
            },
            Some(years.max(MIN_YEARS)),
            move |_, i| {
                let Some(offset) = i.checked_sub(before).filter(|o| *o < years) else {
                    return Some(SizedBox::shrink().into_widget());
                };
                let year = config.first_date.year() + i32::try_from(offset).unwrap_or(0);
                let selected = year == current;
                let (fill, text) = if selected {
                    (Some(scheme.primary), scheme.on_primary)
                } else if year == today {
                    (None, scheme.primary)
                } else {
                    (None, scheme.on_surface_variant)
                };
                let side = (year == today).then(|| BorderSide::new(scheme.primary, 1.0));
                let config = config.clone();
                Some(
                    Cell {
                        text: year.to_string(),
                        style: style.clone(),
                        color: text,
                        fill,
                        side,
                        shape: MaterialShape::Stadium,
                        size: Some((72.0, 36.0)),
                        label: year.to_string(),
                        selected,
                        focused: false,
                        focusable: true,
                        on_tap: Some(Rc::new(move |cx| choose_year(cx, handle, &config, year))),
                    }
                    .into_widget(),
                )
            },
        )
        .padding(EdgeInsets::symmetric(YEAR_PICKER_PADDING, 0.0))
        .controller(self.years);
        Column::new([
            Divider::new().height(1.0).into_widget(),
            Expanded::new(grid).into_widget(),
            Divider::new().height(1.0).into_widget(),
        ])
        .into_widget()
    }
}

/// A day or a year that can be tapped.
struct Cell {
    text: String,
    style: TextStyle,
    color: Color,
    fill: Option<Color>,
    side: Option<BorderSide>,
    shape: MaterialShape,
    /// Fixed size, or the whole space.
    size: Option<(f64, f64)>,
    label: String,
    selected: bool,
    /// Whether the keyboard is on it, for cells that are no focus stop.
    focused: bool,
    focusable: bool,
    on_tap: Option<molt_widgets::Callback>,
}

impl fmt::Debug for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cell")
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

impl StatelessWidget for Cell {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let scheme = Theme::of(cx).color_scheme;
        let ink = if self.selected {
            scheme.on_primary
        } else {
            scheme.on_surface_variant
        };
        let fill = match (self.fill, self.focused) {
            (Some(fill), true) => Some(alpha_blend(ink.scale_alpha(0.1), fill)),
            (None, true) => Some(ink.scale_alpha(0.1)),
            (fill, false) => fill,
        };
        let circle = self.shape == MaterialShape::Circle;
        let decoration = BoxDecoration {
            color: fill,
            border: self.side.map(Border::all),
            shape: if circle {
                BoxShape::Circle
            } else {
                BoxShape::Rectangle
            },
            border_radius: match (self.shape, self.size) {
                (MaterialShape::Stadium, Some((_, h))) => Some(molt_core::BorderRadius::circular(h / 2.0)),
                _ => None,
            },
            ..BoxDecoration::default()
        };
        let text = Center::new()
            .child(Text::new(self.text.clone()).style(self.style.clone().with_color(self.color)));
        let mut content = text.into_widget();
        if let Some(on_tap) = self.on_tap.clone() {
            let mut well = InkWell::new()
                .child(content)
                .shape(self.shape)
                .overlay_color(state_layer(ink))
                .on_tap(move |cx| on_tap(cx));
            well.can_request_focus = self.focusable;
            content = well.into_widget();
        }
        let mut cell = DecoratedBox::new(decoration).child(content).into_widget();
        if let Some((w, h)) = self.size {
            cell = Center::new().child(SizedBox::new(w, h).child(cell)).into_widget();
        }
        let properties = SemanticsProperties {
            label: Some(self.label.clone()),
            selected: Some(self.selected),
            button: Some(true),
            enabled: Some(self.on_tap.is_some()),
            focused: self.focused.then_some(true),
            ..SemanticsProperties::default()
        };
        Semantics::new(
            properties,
            molt_widgets::ExcludeSemantics::new(cell).excluding(self.on_tap.is_none()),
        )
        .container(true)
        .into_widget()
    }
}

/// The weekday names and the days of a month. Flutter's `_DayPicker`.
struct MonthGrid {
    month: Date,
    selected: Option<Date>,
    focused: Option<Date>,
    config: CalendarDatePicker,
    handle: Handle,
}

impl fmt::Debug for MonthGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MonthGrid")
            .field("month", &self.month)
            .finish_non_exhaustive()
    }
}

impl MonthGrid {
    fn day(&self, date: Date, today: Date, theme: &crate::theme::ThemeData) -> Widget {
        let scheme = &theme.color_scheme;
        let selected = self.selected == Some(date);
        let enabled = self.config.is_selectable(date);
        let base = if date == today {
            scheme.primary
        } else {
            scheme.on_surface
        };
        let color = match (selected, enabled) {
            (true, _) => scheme.on_primary,
            (false, true) => base,
            (false, false) => base.scale_alpha(0.38),
        };
        let mut label = format!("{}, {}", date.day(), date.format_full());
        if date == today {
            label.push_str(", Today");
        }
        let config = self.config.clone();
        let handle = self.handle;
        Cell {
            text: date.day().to_string(),
            style: theme.text_theme.body_large.clone(),
            color,
            fill: selected.then_some(scheme.primary),
            side: (date == today).then(|| BorderSide::new(scheme.primary, 1.0)),
            shape: MaterialShape::Circle,
            size: None,
            label,
            selected,
            focused: self.focused == Some(date),
            focusable: false,
            on_tap: enabled.then(|| -> molt_widgets::Callback {
                Rc::new(move |cx| choose_day(cx, handle, &config, date))
            }),
        }
        .into_widget()
    }
}

impl StatelessWidget for MonthGrid {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let today = self.config.today();
        let start = self.config.first_day_of_week.index();
        let offset = self.month.first_day_offset(self.config.first_day_of_week);
        let weekday_style = theme
            .text_theme
            .body_large
            .clone()
            .with_color(theme.color_scheme.on_surface);
        let mut rows = Vec::with_capacity(DAY_PICKER_ROWS);
        for row in 0..DAY_PICKER_ROWS {
            let cells: Vec<Widget> = (0..7)
                .map(|column| {
                    let content = if row == 0 {
                        let name = Weekday::ALL[(start + column) % 7].narrow_name();
                        molt_widgets::ExcludeSemantics::new(
                            Center::new().child(Text::new(name).style(weekday_style.clone())),
                        )
                        .into_widget()
                    } else {
                        (((row - 1) * 7 + column + 1).checked_sub(offset))
                            .and_then(|d| u8::try_from(d).ok())
                            .and_then(|d| Date::new(self.month.year(), self.month.month(), d))
                            .map_or_else(
                                || SizedBox::shrink().into_widget(),
                                |date| self.day(date, today, &theme),
                            )
                    };
                    Expanded::new(content).into_widget()
                })
                .collect();
            rows.push(
                Flexible::new(
                    SizedBox::from_options(None, Some(DAY_PICKER_ROW_HEIGHT))
                        .child(Row::new(cells).cross_axis_alignment(CrossAxisAlignment::Stretch)),
                )
                .into_widget(),
            );
        }
        molt_widgets::Padding::new(EdgeInsets::symmetric(MONTH_PICKER_PADDING, 0.0))
            .child(Column::new(rows))
            .into_widget()
    }
}
