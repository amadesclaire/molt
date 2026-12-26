//! Material 3 date picker dialog and [`show_date_picker`]. Flutter's
//! `date_picker_dialog.dart`.

use std::any::Any;
use std::fmt;
use std::rc::Rc;

use molt_core::{Alignment, CrossAxisAlignment, EdgeInsets, MainAxisAlignment, MainAxisSize};
use molt_text::TextOverflow;
use molt_widgets::{
    Align, BuildCx, Callback, Column, ElementId, EventCx, Expanded, IntoWidget, Navigator, NavigatorHandle,
    OwnerContext, Padding, RouteId, RouteResultCallback, Row, Semantics, SemanticsProperties, SizedBox,
    State, StateHandle, StatefulWidget, Text, TextEditingController, TextInputAction, TextInputType,
    ValueCallback, Widget,
};

use crate::buttons::TextButton;
use crate::calendar_date_picker::{CalendarDatePicker, DatePickerMode, SelectableDayPredicate};
use crate::date::{Date, Weekday};
use crate::dialog::{Dialog, show_dialog};
use crate::divider::Divider;
use crate::icon_button::IconButton;
use crate::icons::{Icon, Icons};
use crate::input_decorator::InputDecoration;
use crate::text_field::TextField;
use crate::theme::Theme;
use crate::tooltip::Tooltip;

/// Width of a Material 3 portrait calendar date picker dialog.
pub const DATE_PICKER_CALENDAR_WIDTH: f64 = 360.0;
/// Width of a Material 3 portrait text-input date picker dialog.
pub const DATE_PICKER_INPUT_WIDTH: f64 = 328.0;
/// Height of the Material 3 portrait date picker header.
pub const DATE_PICKER_HEADER_HEIGHT: f64 = 120.0;

/// How the user enters a date in [`DatePickerDialog`]. Flutter's
/// `DatePickerEntryMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DatePickerEntryMode {
    /// Calendar grid first, with a button to switch to text input.
    #[default]
    Calendar,
    /// Text input first, with a button to switch to the calendar grid.
    Input,
    /// Calendar grid only; no switch button.
    CalendarOnly,
    /// Text input only; no switch button.
    InputOnly,
}

impl DatePickerEntryMode {
    /// Whether this mode shows the calendar grid.
    pub fn is_calendar(self) -> bool {
        matches!(self, Self::Calendar | Self::CalendarOnly)
    }

    /// Whether this mode shows the text input field.
    pub fn is_input(self) -> bool {
        matches!(self, Self::Input | Self::InputOnly)
    }

    /// Whether the user can switch between calendar and text input.
    pub fn can_switch(self) -> bool {
        matches!(self, Self::Calendar | Self::Input)
    }
}

/// A Material 3 date picker dialog with a selected-date header, a
/// [`CalendarDatePicker`] (or text input field), and Cancel / OK actions.
/// Flutter's `DatePickerDialog`.
///
/// When pushed with [`show_date_picker`], OK pops the route with the
/// selected [`Date`] and Cancel (or dismissing the dialog) pops with
/// `None`.
#[derive(Clone)]
pub struct DatePickerDialog {
    /// The day selected initially; nothing when unset.
    pub initial_date: Option<Date>,
    /// The earliest selectable day.
    pub first_date: Date,
    /// The latest selectable day.
    pub last_date: Date,
    /// Today, outlined in the calendar; [`Date::today_utc`] when unset.
    pub current_date: Option<Date>,
    /// Whether the dialog opens in calendar or text input mode.
    pub initial_entry_mode: DatePickerEntryMode,
    /// Whether the calendar opens on days or years.
    pub initial_calendar_mode: DatePickerMode,
    /// Which days in `first_date..=last_date` can be chosen; all when unset.
    pub selectable_day_predicate: Option<SelectableDayPredicate>,
    /// The first column of the calendar.
    pub first_day_of_week: Weekday,
    /// Prompt at the top of the header; `"Select date"` when unset.
    pub help_text: Option<String>,
    /// Label of the cancel button; `"Cancel"` when unset.
    pub cancel_text: Option<String>,
    /// Label of the confirm button; `"OK"` when unset.
    pub confirm_text: Option<String>,
    /// Validation error for unparseable text; `"Invalid format."` when unset.
    pub error_format_text: Option<String>,
    /// Validation error for out-of-range or unselectable dates;
    /// `"Out of range."` when unset.
    pub error_invalid_text: Option<String>,
    /// Hint inside the input field; `"mm/dd/yyyy"` when unset.
    pub field_hint_text: Option<String>,
    /// Label of the input field; `"Enter Date"` when unset.
    pub field_label_text: Option<String>,
    /// Called with the chosen date when OK is confirmed.
    pub on_confirm: Option<ValueCallback<Date>>,
    /// Called when Cancel is pressed.
    pub on_cancel: Option<Callback>,
    /// Called whenever the entry mode switches between calendar and input.
    pub on_date_picker_mode_change: Option<ValueCallback<DatePickerEntryMode>>,
}

impl fmt::Debug for DatePickerDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatePickerDialog")
            .field("initial_date", &self.initial_date)
            .field("first_date", &self.first_date)
            .field("last_date", &self.last_date)
            .field("initial_entry_mode", &self.initial_entry_mode)
            .field("initial_calendar_mode", &self.initial_calendar_mode)
            .finish_non_exhaustive()
    }
}

impl DatePickerDialog {
    /// A date picker dialog allowing dates in `first_date..=last_date`
    /// (swapped if out of order).
    pub fn new(first_date: Date, last_date: Date) -> Self {
        Self {
            initial_date: None,
            first_date: first_date.min(last_date),
            last_date: last_date.max(first_date),
            current_date: None,
            initial_entry_mode: DatePickerEntryMode::Calendar,
            initial_calendar_mode: DatePickerMode::Day,
            selectable_day_predicate: None,
            first_day_of_week: Weekday::Sunday,
            help_text: None,
            cancel_text: None,
            confirm_text: None,
            error_format_text: None,
            error_invalid_text: None,
            field_hint_text: None,
            field_label_text: None,
            on_confirm: None,
            on_cancel: None,
            on_date_picker_mode_change: None,
        }
    }

    /// Sets the initially selected date.
    #[must_use]
    pub fn initial_date(mut self, date: Date) -> Self {
        self.initial_date = Some(date);
        self
    }

    /// Sets today's date for the calendar outline.
    #[must_use]
    pub fn current_date(mut self, date: Date) -> Self {
        self.current_date = Some(date);
        self
    }

    /// Sets the initial entry mode (calendar vs text input).
    #[must_use]
    pub fn initial_entry_mode(mut self, mode: DatePickerEntryMode) -> Self {
        self.initial_entry_mode = mode;
        self
    }

    /// Sets whether the calendar starts in day or year mode.
    #[must_use]
    pub fn initial_calendar_mode(mut self, mode: DatePickerMode) -> Self {
        self.initial_calendar_mode = mode;
        self
    }

    /// Restricts which days in `first_date..=last_date` can be selected.
    #[must_use]
    pub fn selectable_day_predicate(mut self, f: impl Fn(Date) -> bool + 'static) -> Self {
        self.selectable_day_predicate = Some(Rc::new(f));
        self
    }

    /// Sets the first day of the week in the calendar grid.
    #[must_use]
    pub fn first_day_of_week(mut self, day: Weekday) -> Self {
        self.first_day_of_week = day;
        self
    }

    /// Sets the header help text.
    #[must_use]
    pub fn help_text(mut self, text: impl Into<String>) -> Self {
        self.help_text = Some(text.into());
        self
    }

    /// Sets the cancel action text.
    #[must_use]
    pub fn cancel_text(mut self, text: impl Into<String>) -> Self {
        self.cancel_text = Some(text.into());
        self
    }

    /// Sets the confirm action text.
    #[must_use]
    pub fn confirm_text(mut self, text: impl Into<String>) -> Self {
        self.confirm_text = Some(text.into());
        self
    }

    /// Sets the error message shown when text input cannot be parsed.
    #[must_use]
    pub fn error_format_text(mut self, text: impl Into<String>) -> Self {
        self.error_format_text = Some(text.into());
        self
    }

    /// Sets the error message shown when a parsed date is out of range or
    /// rejected by `selectable_day_predicate`.
    #[must_use]
    pub fn error_invalid_text(mut self, text: impl Into<String>) -> Self {
        self.error_invalid_text = Some(text.into());
        self
    }

    /// Sets the hint text shown inside the date input field.
    #[must_use]
    pub fn field_hint_text(mut self, text: impl Into<String>) -> Self {
        self.field_hint_text = Some(text.into());
        self
    }

    /// Sets the label text of the date input field.
    #[must_use]
    pub fn field_label_text(mut self, text: impl Into<String>) -> Self {
        self.field_label_text = Some(text.into());
        self
    }

    /// Sets a callback invoked when OK confirms a date.
    #[must_use]
    pub fn on_confirm(mut self, f: impl Fn(&mut EventCx<'_>, Date) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(f));
        self
    }

    /// Sets a callback invoked when Cancel is pressed.
    #[must_use]
    pub fn on_cancel(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }

    /// Sets a callback invoked when the entry mode switches.
    #[must_use]
    pub fn on_date_picker_mode_change(
        mut self,
        f: impl Fn(&mut EventCx<'_>, DatePickerEntryMode) + 'static,
    ) -> Self {
        self.on_date_picker_mode_change = Some(Rc::new(f));
        self
    }

    /// Whether `date` falls within `first_date..=last_date` and passes
    /// `selectable_day_predicate`.
    pub fn is_selectable(&self, date: Date) -> bool {
        date >= self.first_date
            && date <= self.last_date
            && self.selectable_day_predicate.as_ref().is_none_or(|f| f(date))
    }

    /// Validates compact date input (`mm/dd/yyyy`) against format, range,
    /// and `selectable_day_predicate`.
    ///
    /// # Errors
    ///
    /// Returns the format error text if `text` is not a valid calendar date,
    /// or the invalid-date error text if the date is out of range or fails
    /// `selectable_day_predicate`.
    pub fn validate_input(&self, text: &str) -> Result<Date, String> {
        let Some(date) = Date::parse_compact(text) else {
            return Err(self
                .error_format_text
                .clone()
                .unwrap_or_else(|| "Invalid format.".to_owned()));
        };
        if !self.is_selectable(date) {
            return Err(self
                .error_invalid_text
                .clone()
                .unwrap_or_else(|| "Out of range.".to_owned()));
        }
        Ok(date)
    }

    fn effective_help_text(&self) -> String {
        self.help_text.clone().unwrap_or_else(|| "Select date".to_owned())
    }

    fn effective_cancel_text(&self) -> String {
        self.cancel_text.clone().unwrap_or_else(|| "Cancel".to_owned())
    }

    fn effective_confirm_text(&self) -> String {
        self.confirm_text.clone().unwrap_or_else(|| "OK".to_owned())
    }

    fn effective_field_hint(&self) -> String {
        self.field_hint_text
            .clone()
            .unwrap_or_else(|| "mm/dd/yyyy".to_owned())
    }

    fn effective_field_label(&self) -> String {
        self.field_label_text
            .clone()
            .unwrap_or_else(|| "Enter Date".to_owned())
    }
}

/// The state of a [`DatePickerDialog`].
#[derive(Debug)]
pub struct DatePickerDialogState {
    entry_mode: DatePickerEntryMode,
    selected_date: Option<Date>,
    controller: Option<TextEditingController>,
    error_text: Option<String>,
    autovalidate: bool,
}

impl DatePickerDialogState {
    /// The active entry mode.
    pub fn entry_mode(&self) -> DatePickerEntryMode {
        self.entry_mode
    }

    /// The currently selected date.
    pub fn selected_date(&self) -> Option<Date> {
        self.selected_date
    }

    /// The current input validation error, if any.
    pub fn error_text(&self) -> Option<&str> {
        self.error_text.as_deref()
    }
}

impl StatefulWidget for DatePickerDialog {
    type State = DatePickerDialogState;

    fn create_state(&self) -> DatePickerDialogState {
        DatePickerDialogState {
            entry_mode: self.initial_entry_mode,
            selected_date: self.initial_date,
            controller: None,
            error_text: None,
            autovalidate: false,
        }
    }
}

type Handle = StateHandle<DatePickerDialogState>;

fn confirm_date(cx: &mut EventCx<'_>, handle: Handle, widget: &DatePickerDialog, element: ElementId) {
    let Some((mode, selected, controller)) =
        handle.read(cx, |s| (s.entry_mode, s.selected_date, s.controller))
    else {
        return;
    };
    let chosen = if mode.is_input() {
        let text = controller.map_or_else(String::new, |c| c.text(cx));
        match widget.validate_input(&text) {
            Ok(date) => {
                handle.set_state(cx, |s| {
                    s.selected_date = Some(date);
                    s.error_text = None;
                });
                Some(date)
            }
            Err(message) => {
                handle.set_state(cx, |s| {
                    s.error_text = Some(message);
                    s.autovalidate = true;
                });
                return;
            }
        }
    } else {
        selected
    };

    if let Some(date) = chosen {
        if let Some(f) = &widget.on_confirm {
            f(cx, date);
        }
        if let Some(nav) = Navigator::of_element(cx, element) {
            nav.pop_with(cx, date);
        }
    } else if let Some(nav) = Navigator::of_element(cx, element) {
        nav.pop(cx);
    }
}

fn cancel_dialog(cx: &mut EventCx<'_>, widget: &DatePickerDialog, element: ElementId) {
    if let Some(f) = &widget.on_cancel {
        f(cx);
    }
    if let Some(nav) = Navigator::of_element(cx, element) {
        nav.pop(cx);
    }
}

fn toggle_entry_mode(cx: &mut EventCx<'_>, handle: Handle, widget: &DatePickerDialog) {
    let Some((current_mode, selected, controller)) =
        handle.read(cx, |s| (s.entry_mode, s.selected_date, s.controller))
    else {
        return;
    };
    let next_mode = match current_mode {
        DatePickerEntryMode::Calendar => DatePickerEntryMode::Input,
        DatePickerEntryMode::Input => DatePickerEntryMode::Calendar,
        DatePickerEntryMode::CalendarOnly | DatePickerEntryMode::InputOnly => return,
    };
    match next_mode {
        DatePickerEntryMode::Input => {
            if let Some(controller) = controller {
                let text = selected.map(Date::format_compact).unwrap_or_default();
                controller.set_text(cx, text);
            }
            handle.set_state(cx, |s| {
                s.entry_mode = DatePickerEntryMode::Input;
                s.error_text = None;
                s.autovalidate = false;
            });
        }
        DatePickerEntryMode::Calendar => {
            let parsed = controller
                .map(|c| c.text(cx))
                .and_then(|text| widget.validate_input(&text).ok());
            handle.set_state(cx, |s| {
                if let Some(date) = parsed {
                    s.selected_date = Some(date);
                }
                s.entry_mode = DatePickerEntryMode::Calendar;
                s.error_text = None;
                s.autovalidate = false;
            });
        }
        DatePickerEntryMode::CalendarOnly | DatePickerEntryMode::InputOnly => {}
    }
    if let Some(f) = &widget.on_date_picker_mode_change {
        f(cx, next_mode);
    }
}

impl State<DatePickerDialog> for DatePickerDialogState {
    fn build(&mut self, widget: &DatePickerDialog, cx: &mut BuildCx<'_>) -> Widget {
        let controller = *self.controller.get_or_insert_with(|| {
            let initial = self.selected_date.map(Date::format_compact).unwrap_or_default();
            cx.create_text_editing_controller(initial)
        });
        let handle = cx.handle::<Self>();
        let element = cx.element();
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;

        let width = if self.entry_mode.is_calendar() {
            DATE_PICKER_CALENDAR_WIDTH
        } else {
            DATE_PICKER_INPUT_WIDTH
        };

        let header = self.build_header(widget, handle, cx);
        let body = if self.entry_mode.is_calendar() {
            self.build_calendar(widget, handle, controller)
        } else {
            self.build_input(widget, handle, controller, element)
        };
        let actions = Self::build_actions(widget, handle, element);

        let content = SizedBox::from_options(Some(width), None).child(
            Column::new([
                header,
                Divider::new()
                    .height(1.0)
                    .color(scheme.outline_variant)
                    .into_widget(),
                body,
                actions,
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        );

        let dialog = Dialog::new()
            .inset_padding(EdgeInsets::symmetric(16.0, 24.0))
            .child(content);

        Semantics::new(
            SemanticsProperties {
                label: Some(widget.effective_help_text()),
                scopes_route: Some(true),
                ..SemanticsProperties::default()
            },
            dialog,
        )
        .into_widget()
    }
}

impl DatePickerDialogState {
    fn build_header(&self, widget: &DatePickerDialog, handle: Handle, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let help_style = theme
            .text_theme
            .label_medium
            .clone()
            .with_color(scheme.on_surface_variant);
        let headline_style = theme
            .text_theme
            .headline_large
            .clone()
            .with_color(scheme.on_surface);

        let headline = self.selected_date.map_or_else(
            || {
                if self.entry_mode.is_input() {
                    "Enter date".to_owned()
                } else {
                    "Select date".to_owned()
                }
            },
            Date::format_medium,
        );

        let mut bottom_row = vec![
            Expanded::new(
                Text::new(headline)
                    .style(headline_style)
                    .max_lines(1)
                    .overflow(TextOverflow::Ellipsis),
            )
            .into_widget(),
        ];

        if self.entry_mode.can_switch() {
            let (icon, tooltip) = if self.entry_mode.is_calendar() {
                (Icons::edit(), "Switch to input")
            } else {
                (Icons::calendar_today(), "Switch to calendar")
            };
            let config = widget.clone();
            let toggle = Tooltip::new(
                tooltip,
                IconButton::new(Icon::new(icon).color(scheme.on_surface_variant))
                    .on_pressed(move |cx| toggle_entry_mode(cx, handle, &config)),
            );
            bottom_row.push(toggle.into_widget());
        }

        SizedBox::from_options(None, Some(DATE_PICKER_HEADER_HEIGHT))
            .child(
                Padding::new(EdgeInsets::ltrb(24.0, 16.0, 12.0, 12.0)).child(
                    Column::new([
                        Text::new(widget.effective_help_text())
                            .style(help_style)
                            .into_widget(),
                        Expanded::new(
                            Align::new(Alignment::BOTTOM_LEFT)
                                .child(Row::new(bottom_row).cross_axis_alignment(CrossAxisAlignment::Center)),
                        )
                        .into_widget(),
                    ])
                    .cross_axis_alignment(CrossAxisAlignment::Stretch),
                ),
            )
            .into_widget()
    }

    fn build_calendar(
        &self,
        widget: &DatePickerDialog,
        handle: Handle,
        controller: TextEditingController,
    ) -> Widget {
        let mut picker = CalendarDatePicker::new(widget.first_date, widget.last_date)
            .initial_calendar_mode(widget.initial_calendar_mode)
            .first_day_of_week(widget.first_day_of_week)
            .on_date_changed(move |cx, date| {
                controller.set_text(cx, date.format_compact());
                handle.set_state(cx, |s| {
                    s.selected_date = Some(date);
                    s.error_text = None;
                });
            });
        if let Some(date) = self.selected_date {
            picker = picker.initial_date(date);
        }
        if let Some(today) = widget.current_date {
            picker = picker.current_date(today);
        }
        if let Some(predicate) = &widget.selectable_day_predicate {
            let predicate = Rc::clone(predicate);
            picker = picker.selectable_day_predicate(move |d| predicate(d));
        }
        picker.into_widget()
    }

    fn build_input(
        &self,
        widget: &DatePickerDialog,
        handle: Handle,
        controller: TextEditingController,
        element: ElementId,
    ) -> Widget {
        let mut decoration = InputDecoration::outlined()
            .label_text(widget.effective_field_label())
            .hint_text(widget.effective_field_hint());
        if let Some(err) = &self.error_text {
            decoration = decoration.error_text(err.clone());
        }
        let on_change_config = widget.clone();
        let on_submit_config = widget.clone();
        let field = TextField::new()
            .controller(controller)
            .decoration(Some(decoration))
            .keyboard_type(TextInputType::Datetime)
            .text_input_action(TextInputAction::Done)
            .autofocus(true)
            .on_changed(move |cx, text| {
                let parsed = on_change_config.validate_input(&text);
                handle.set_state(cx, |s| match &parsed {
                    Ok(date) => {
                        s.selected_date = Some(*date);
                        s.error_text = None;
                    }
                    Err(err) => {
                        if s.autovalidate {
                            s.error_text = Some(err.clone());
                        }
                    }
                });
            })
            .on_submitted(move |cx, _| confirm_date(cx, handle, &on_submit_config, element));
        Padding::new(EdgeInsets::ltrb(24.0, 20.0, 24.0, 12.0))
            .child(field)
            .into_widget()
    }

    fn build_actions(widget: &DatePickerDialog, handle: Handle, element: ElementId) -> Widget {
        let cancel_config = widget.clone();
        let confirm_config = widget.clone();
        Padding::new(EdgeInsets::ltrb(12.0, 8.0, 12.0, 12.0))
            .child(
                Row::new([
                    TextButton::new(Text::new(widget.effective_cancel_text()))
                        .on_pressed(move |cx| cancel_dialog(cx, &cancel_config, element))
                        .into_widget(),
                    TextButton::new(Text::new(widget.effective_confirm_text()))
                        .on_pressed(move |cx| confirm_date(cx, handle, &confirm_config, element))
                        .into_widget(),
                ])
                .main_axis_alignment(MainAxisAlignment::End)
                .spacing(8.0),
            )
            .into_widget()
    }
}

/// Shows a Material 3 [`DatePickerDialog`] above the current route of
/// `navigator`. Flutter's `showDatePicker`.
///
/// `on_result` receives `Some(date)` when confirmed with OK, or `None` when
/// cancelled or dismissed via the barrier or Escape.
pub fn show_date_picker(
    cx: &mut impl OwnerContext,
    navigator: NavigatorHandle,
    dialog: DatePickerDialog,
    on_result: impl Fn(&mut EventCx<'_>, Option<Date>) + 'static,
) -> Option<RouteId> {
    let callback: RouteResultCallback = Rc::new(move |cx, value: Option<Rc<dyn Any>>| {
        let date = value.and_then(|v| v.downcast_ref::<Date>().copied());
        on_result(cx, date);
    });
    show_dialog(
        cx,
        navigator,
        move |_| dialog.clone().into_widget(),
        Some(callback),
    )
}
