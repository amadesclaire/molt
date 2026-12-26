//! Material 3 time picker, [`TimePickerDialog`] and [`show_time_picker`].
//! Flutter's `time_picker.dart`.

use std::any::Any;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::fmt;
use std::rc::Rc;

use molt_core::{
    BorderRadius, Clip, Color, CrossAxisAlignment, EdgeInsets, MainAxisAlignment, MainAxisSize, Offset, Rect,
    Size,
};
use molt_paint::{Border, BorderSide, BoxDecoration, Canvas, Paint};
use molt_text::TextAlign;
use molt_widgets::{
    BuildCx, Callback, Center, ClipRRect, Column, CustomPaint, CustomPainter, DecoratedBox,
    DirectionalFocusIntent, ElementId, EventCx, ExcludeSemantics, FocusableActionDetector, HitTestBehavior,
    IntoWidget, Listener, MouseCursor, Navigator, NavigatorHandle, OwnerContext, Padding, Positioned,
    RouteId, RouteResultCallback, Row, Semantics, SemanticsProperties, SizedBox, Spacer, Stack, State,
    StateHandle, StatefulWidget, Text, TextEditingController, TextInputAction, TextInputType,
    TraversalDirection, ValueCallback, Widget,
};

use crate::buttons::{TextButton, state_layer};
use crate::date::{DayPeriod, TimeOfDay};
use crate::dialog::{Dialog, show_dialog};
use crate::icon_button::IconButton;
use crate::icons::{Icon, Icons};
use crate::ink::InkWell;
use crate::input_decorator::{InputBorder, InputDecoration};
use crate::shape::MaterialShape;
use crate::text_field::TextField;
use crate::theme::Theme;
use crate::tooltip::Tooltip;

/// Diameter of the Material 3 clock dial.
pub const TIME_PICKER_DIAL_SIZE: f64 = 256.0;
/// Radius of the circular selection indicator on the outer dial ring.
pub const TIME_PICKER_SELECTOR_RADIUS: f64 = 24.0;
/// Radius of the circular selection indicator on the inner 24-hour dial ring.
pub const TIME_PICKER_INNER_SELECTOR_RADIUS: f64 = 20.0;
/// Radius of the center pivot dot on the clock dial.
pub const TIME_PICKER_CENTER_DOT_RADIUS: f64 = 4.0;
/// Stroke width of the clock hand.
pub const TIME_PICKER_HAND_WIDTH: f64 = 2.0;
/// Width of the Material 3 portrait time picker dialog content.
pub const TIME_PICKER_PORTRAIT_WIDTH: f64 = 328.0;

const OUTER_RING_INSET: f64 = 26.0;
const INNER_RING_INSET: f64 = 66.0;
const INNER_RING_THRESHOLD_RATIO: f64 = 0.64;
const HEADER_FIELD_WIDTH: f64 = 96.0;
const HEADER_FIELD_HEIGHT_DIAL: f64 = 80.0;
const HEADER_FIELD_HEIGHT_INPUT: f64 = 72.0;
const PERIOD_SELECTOR_WIDTH: f64 = 52.0;
const COLON_WIDTH: f64 = 24.0;

/// How the user enters a time in [`TimePicker`] / [`TimePickerDialog`].
/// Flutter's `TimePickerEntryMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TimePickerEntryMode {
    /// Clock dial first, with a button to switch to text input.
    #[default]
    Dial,
    /// Text input fields first, with a button to switch to the clock dial.
    Input,
    /// Clock dial only; no switch button.
    DialOnly,
    /// Text input fields only; no switch button.
    InputOnly,
}

impl TimePickerEntryMode {
    /// Whether this mode shows the clock dial.
    pub fn is_dial(self) -> bool {
        matches!(self, Self::Dial | Self::DialOnly)
    }

    /// Whether this mode shows the hour/minute text input fields.
    pub fn is_input(self) -> bool {
        matches!(self, Self::Input | Self::InputOnly)
    }

    /// Whether the user can toggle between dial and text input.
    pub fn can_switch(self) -> bool {
        matches!(self, Self::Dial | Self::Input)
    }
}

/// Which component of [`TimeOfDay`] the clock dial is editing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TimePickerMode {
    /// Selecting the hour.
    #[default]
    Hour,
    /// Selecting the minute.
    Minute,
}

/// Angle in radians (standard canvas coordinates, `-PI/2` at 12 o'clock)
/// for `hour` on a 12-position ring.
pub fn dial_angle_for_hour(hour: u8) -> f64 {
    -FRAC_PI_2 + f64::from(hour % 12) * (TAU / 12.0)
}

/// Angle in radians (standard canvas coordinates, `-PI/2` at 12 o'clock)
/// for `minute` on a 60-position ring.
pub fn dial_angle_for_minute(minute: u8) -> f64 {
    -FRAC_PI_2 + f64::from(minute % 60) * (TAU / 60.0)
}

/// Point on a ring of `radius` around `center` at canvas `angle`.
pub fn dial_position_for_angle(center: Offset, radius: f64, angle: f64) -> Offset {
    Offset::new(center.dx + radius * angle.cos(), center.dy + radius * angle.sin())
}

/// Converts a local pointer position inside a dial of `size` into an updated
/// [`TimeOfDay`].
pub fn time_from_dial_offset(
    local: Offset,
    size: Size,
    current: TimeOfDay,
    mode: TimePickerMode,
    always_use_24_hour_format: bool,
) -> TimeOfDay {
    let center = size.center();
    let dx = local.dx - center.dx;
    let dy = local.dy - center.dy;
    // 0 at 12 o'clock, increasing clockwise in [0, TAU).
    let clockwise = (dy.atan2(dx) + FRAC_PI_2).rem_euclid(TAU);
    let radius = size.shortest_side() / 2.0;
    let dist = dx.hypot(dy);
    match mode {
        TimePickerMode::Hour => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let step = (((clockwise / TAU) * 12.0).round() as u8) % 12;
            let hour = if always_use_24_hour_format {
                if dist < radius * INNER_RING_THRESHOLD_RATIO {
                    step + 12
                } else {
                    step
                }
            } else {
                let base = if current.period() == DayPeriod::Pm { 12 } else { 0 };
                step + base
            };
            current.with_hour(hour)
        }
        TimePickerMode::Minute => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let minute = (((clockwise / TAU) * 60.0).round() as u8) % 60;
            current.with_minute(minute)
        }
    }
}

/// Parses hour and minute strings entered in text input mode.
///
/// In 24-hour mode, hours `0..=23` and minutes `0..=59` are accepted.
/// In 12-hour mode, hours `1..=12` and minutes `0..=59` are accepted and
/// combined with `period`.
pub fn parse_time_input(
    hour_text: &str,
    minute_text: &str,
    period: DayPeriod,
    always_use_24_hour_format: bool,
) -> Option<TimeOfDay> {
    let parse_digits = |s: &str| -> Option<u8> {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed.len() > 2 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        trimmed.parse::<u8>().ok()
    };
    let raw_hour = parse_digits(hour_text)?;
    let minute = parse_digits(minute_text)?;
    if minute > 59 {
        return None;
    }
    if always_use_24_hour_format {
        (raw_hour <= 23).then(|| TimeOfDay::new(raw_hour, minute))
    } else if (1..=12).contains(&raw_hour) {
        let base = if period == DayPeriod::Pm { 12 } else { 0 };
        Some(TimeOfDay::new((raw_hour % 12) + base, minute))
    } else {
        None
    }
}

fn format_hour_field(time: TimeOfDay, always_use_24_hour_format: bool) -> String {
    if always_use_24_hour_format {
        format!("{:02}", time.hour())
    } else {
        format!("{:02}", time.hour_of_period())
    }
}

fn format_minute_field(time: TimeOfDay) -> String {
    format!("{:02}", time.minute())
}

/// Paints the Material 3 clock dial background, center dot, hand, and
/// selection circle.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockDialPainter {
    /// Angle of the hand in canvas radians (`-PI/2` at 12 o'clock).
    pub angle: f64,
    /// Whether the hand points to the inner 24-hour ring (`12..=23`).
    pub inner_ring: bool,
    /// Whether to paint a small dot inside the selector circle (for minutes
    /// between 5-minute labels).
    pub show_selector_dot: bool,
    /// Background color of the circular dial face.
    pub background_color: Color,
    /// Accent color for the hand, center dot, and selector circle.
    pub accent_color: Color,
    /// Color of the dot inside the selector circle when `show_selector_dot`
    /// is true.
    pub on_accent_color: Color,
}

impl CustomPainter for ClockDialPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let center = size.center();
        let radius = size.shortest_side() / 2.0;
        let dial_rect = Rect::from_center(center, radius * 2.0, radius * 2.0);
        canvas.draw_oval(dial_rect, &Paint::fill(self.background_color));

        let hand_radius = if self.inner_ring {
            (radius - INNER_RING_INSET).max(0.0)
        } else {
            (radius - OUTER_RING_INSET).max(0.0)
        };
        let selector_radius = if self.inner_ring {
            TIME_PICKER_INNER_SELECTOR_RADIUS
        } else {
            TIME_PICKER_SELECTOR_RADIUS
        };
        let tip = dial_position_for_angle(center, hand_radius, self.angle);

        canvas.draw_line(
            center,
            tip,
            &Paint::stroke(self.accent_color, TIME_PICKER_HAND_WIDTH),
        );
        canvas.draw_oval(
            Rect::from_center(
                center,
                TIME_PICKER_CENTER_DOT_RADIUS * 2.0,
                TIME_PICKER_CENTER_DOT_RADIUS * 2.0,
            ),
            &Paint::fill(self.accent_color),
        );
        canvas.draw_oval(
            Rect::from_center(tip, selector_radius * 2.0, selector_radius * 2.0),
            &Paint::fill(self.accent_color),
        );
        if self.show_selector_dot {
            canvas.draw_oval(
                Rect::from_center(
                    tip,
                    TIME_PICKER_CENTER_DOT_RADIUS * 2.0,
                    TIME_PICKER_CENTER_DOT_RADIUS * 2.0,
                ),
                &Paint::fill(self.on_accent_color),
            );
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(true)
    }
}

#[derive(Clone)]
struct TimePickerViewConfig {
    always_use_24_hour_format: bool,
    hour_label: String,
    minute_label: String,
}

struct DialCallbacks {
    pointer_down: ValueCallback<Offset>,
    pointer_move: ValueCallback<Offset>,
    pointer_up: ValueCallback<Offset>,
    pointer_cancel: Callback,
    direction: ValueCallback<TraversalDirection>,
}

struct InputCallbacks {
    hour_changed: ValueCallback<String>,
    minute_changed: ValueCallback<String>,
    submit: Callback,
    period: ValueCallback<DayPeriod>,
}

fn step_time_by_key(current: TimeOfDay, mode: TimePickerMode, direction: TraversalDirection) -> TimeOfDay {
    let delta: i32 = match direction {
        TraversalDirection::Up | TraversalDirection::Right => 1,
        TraversalDirection::Down | TraversalDirection::Left => -1,
    };
    match mode {
        TimePickerMode::Hour => {
            let next = (i32::from(current.hour()) + delta).rem_euclid(24);
            current.with_hour(u8::try_from(next).unwrap_or(0))
        }
        TimePickerMode::Minute => {
            let next = (i32::from(current.minute()) + delta).rem_euclid(60);
            current.with_minute(u8::try_from(next).unwrap_or(0))
        }
    }
}

fn build_period_selector(
    period: DayPeriod,
    height: f64,
    on_select: &ValueCallback<DayPeriod>,
    cx: &mut BuildCx<'_>,
) -> Widget {
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let half_height = (height - 3.0) / 2.0;

    let half = |target: DayPeriod, text: &'static str| -> Widget {
        let selected = period == target;
        let fill = selected.then_some(scheme.tertiary_container);
        let fg = if selected {
            scheme.on_tertiary_container
        } else {
            scheme.on_surface_variant
        };
        let style = theme.text_theme.title_medium.clone().with_color(fg);
        let on_select = Rc::clone(on_select);
        let content = DecoratedBox::new(BoxDecoration {
            color: fill,
            ..BoxDecoration::default()
        })
        .child(
            InkWell::new()
                .overlay_color(state_layer(fg))
                .on_tap(move |cx| on_select(cx, target))
                .child(
                    SizedBox::new(PERIOD_SELECTOR_WIDTH - 2.0, half_height)
                        .child(Center::new().child(Text::new(text).style(style))),
                ),
        );
        Semantics::new(
            SemanticsProperties {
                label: Some(text.to_owned()),
                button: Some(true),
                selected: Some(selected),
                ..SemanticsProperties::default()
            },
            content,
        )
        .into_widget()
    };

    let divider = DecoratedBox::new(BoxDecoration {
        color: Some(scheme.outline),
        ..BoxDecoration::default()
    })
    .child(SizedBox::new(PERIOD_SELECTOR_WIDTH - 2.0, 1.0));

    let border_radius = BorderRadius::circular(8.0);
    DecoratedBox::new(BoxDecoration {
        border: Some(Border::all(BorderSide::new(scheme.outline, 1.0))),
        border_radius: Some(border_radius),
        ..BoxDecoration::default()
    })
    .child(
        Padding::new(EdgeInsets::all(1.0)).child(
            ClipRRect::new(border_radius).child(
                Column::new([
                    half(DayPeriod::Am, "AM"),
                    divider.into_widget(),
                    half(DayPeriod::Pm, "PM"),
                ])
                .main_axis_size(MainAxisSize::Min),
            ),
        ),
    )
    .into_widget()
}

fn build_dial_header(
    time: TimeOfDay,
    mode: TimePickerMode,
    always_use_24_hour_format: bool,
    on_select_mode: &ValueCallback<TimePickerMode>,
    on_period: &ValueCallback<DayPeriod>,
    cx: &mut BuildCx<'_>,
) -> Widget {
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;

    let display_box = |text: String, target: TimePickerMode, label: &'static str| -> Widget {
        let selected = mode == target;
        let fill = if selected {
            scheme.primary_container
        } else {
            scheme.surface_container_highest
        };
        let fg = if selected {
            scheme.on_primary_container
        } else {
            scheme.on_surface
        };
        let style = theme.text_theme.display_medium.clone().with_color(fg);
        let on_select_mode = Rc::clone(on_select_mode);
        let box_widget = DecoratedBox::new(BoxDecoration {
            color: Some(fill),
            border_radius: Some(BorderRadius::circular(8.0)),
            ..BoxDecoration::default()
        })
        .child(
            InkWell::new()
                .shape(MaterialShape::rounded(8.0))
                .overlay_color(state_layer(fg))
                .on_tap(move |cx| on_select_mode(cx, target))
                .child(
                    SizedBox::new(HEADER_FIELD_WIDTH, HEADER_FIELD_HEIGHT_DIAL)
                        .child(Center::new().child(Text::new(text).style(style))),
                ),
        );
        Semantics::new(
            SemanticsProperties {
                label: Some(label.to_owned()),
                button: Some(true),
                selected: Some(selected),
                ..SemanticsProperties::default()
            },
            box_widget,
        )
        .into_widget()
    };

    let colon = SizedBox::new(COLON_WIDTH, HEADER_FIELD_HEIGHT_DIAL).child(
        Center::new().child(
            Text::new(":").style(
                theme
                    .text_theme
                    .display_medium
                    .clone()
                    .with_color(scheme.on_surface),
            ),
        ),
    );

    let mut row = vec![
        display_box(
            format_hour_field(time, always_use_24_hour_format),
            TimePickerMode::Hour,
            "Select hour",
        ),
        colon.into_widget(),
        display_box(format_minute_field(time), TimePickerMode::Minute, "Select minute"),
    ];

    if !always_use_24_hour_format {
        row.push(SizedBox::new(12.0, 0.0).into_widget());
        row.push(build_period_selector(
            time.period(),
            HEADER_FIELD_HEIGHT_DIAL,
            on_period,
            cx,
        ));
    }

    Row::new(row)
        .main_axis_alignment(MainAxisAlignment::Center)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .into_widget()
}

fn push_dial_labels(
    children: &mut Vec<Widget>,
    time: TimeOfDay,
    mode: TimePickerMode,
    always_use_24_hour_format: bool,
    cx: &mut BuildCx<'_>,
) {
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let center = Size::new(TIME_PICKER_DIAL_SIZE, TIME_PICKER_DIAL_SIZE).center();
    let radius = TIME_PICKER_DIAL_SIZE / 2.0;
    let outer_radius = radius - OUTER_RING_INSET;
    let inner_radius = radius - INNER_RING_INSET;
    let label_box = TIME_PICKER_SELECTOR_RADIUS * 2.0;
    let inner_label_box = TIME_PICKER_INNER_SELECTOR_RADIUS * 2.0;

    let push_label = |out: &mut Vec<Widget>,
                      pos: Offset,
                      box_size: f64,
                      text: String,
                      selected: bool,
                      style: &molt_text::TextStyle| {
        let color = if selected {
            scheme.on_primary
        } else {
            scheme.on_surface
        };
        out.push(
            Positioned::new(ExcludeSemantics::new(SizedBox::new(box_size, box_size).child(
                Center::new().child(Text::new(text).style(style.clone().with_color(color))),
            )))
            .left(pos.dx - box_size / 2.0)
            .top(pos.dy - box_size / 2.0)
            .into_widget(),
        );
    };

    match mode {
        TimePickerMode::Hour if always_use_24_hour_format => {
            for h in 0_u8..12 {
                let pos = dial_position_for_angle(center, outer_radius, dial_angle_for_hour(h));
                let text = if h == 0 { "00".to_owned() } else { h.to_string() };
                push_label(
                    children,
                    pos,
                    label_box,
                    text,
                    time.hour() == h,
                    &theme.text_theme.body_large,
                );
            }
            for h in 12_u8..24 {
                let pos = dial_position_for_angle(center, inner_radius, dial_angle_for_hour(h));
                push_label(
                    children,
                    pos,
                    inner_label_box,
                    h.to_string(),
                    time.hour() == h,
                    &theme.text_theme.body_medium,
                );
            }
        }
        TimePickerMode::Hour => {
            for step in 0_u8..12 {
                let display = if step == 0 { 12 } else { step };
                let pos = dial_position_for_angle(center, outer_radius, dial_angle_for_hour(step));
                push_label(
                    children,
                    pos,
                    label_box,
                    display.to_string(),
                    time.hour_of_period() == display,
                    &theme.text_theme.body_large,
                );
            }
        }
        TimePickerMode::Minute => {
            for step in 0_u8..12 {
                let m = step * 5;
                let pos = dial_position_for_angle(center, outer_radius, dial_angle_for_minute(m));
                push_label(
                    children,
                    pos,
                    label_box,
                    format!("{m:02}"),
                    time.minute() == m,
                    &theme.text_theme.body_large,
                );
            }
        }
    }
}

fn build_dial_face(
    time: TimeOfDay,
    mode: TimePickerMode,
    always_use_24_hour_format: bool,
    callbacks: DialCallbacks,
    cx: &mut BuildCx<'_>,
) -> Widget {
    let scheme = Theme::of(cx).color_scheme;
    let inner_ring = mode == TimePickerMode::Hour && always_use_24_hour_format && time.hour() >= 12;
    let angle = match mode {
        TimePickerMode::Hour => dial_angle_for_hour(time.hour()),
        TimePickerMode::Minute => dial_angle_for_minute(time.minute()),
    };
    let show_selector_dot = mode == TimePickerMode::Minute && !time.minute().is_multiple_of(5);

    let painter = ClockDialPainter {
        angle,
        inner_ring,
        show_selector_dot,
        background_color: scheme.surface_container_highest,
        accent_color: scheme.primary,
        on_accent_color: scheme.on_primary,
    };

    let mut stack_children = vec![
        CustomPaint::new(painter)
            .child(SizedBox::new(TIME_PICKER_DIAL_SIZE, TIME_PICKER_DIAL_SIZE))
            .into_widget(),
    ];
    push_dial_labels(&mut stack_children, time, mode, always_use_24_hour_format, cx);

    let mut stack = Stack::new(stack_children);
    stack.clip_behavior = Clip::None;

    let DialCallbacks {
        pointer_down,
        pointer_move,
        pointer_up,
        pointer_cancel,
        direction,
    } = callbacks;

    let dial = Listener::new()
        .behavior(HitTestBehavior::Opaque)
        .on_pointer_down(move |cx, e| pointer_down(cx, e.local_position))
        .on_pointer_move(move |cx, e| pointer_move(cx, e.local_position))
        .on_pointer_up(move |cx, e| pointer_up(cx, e.local_position))
        .on_pointer_cancel(move |cx, _| pointer_cancel(cx))
        .child(SizedBox::new(TIME_PICKER_DIAL_SIZE, TIME_PICKER_DIAL_SIZE).child(stack));

    let focusable = FocusableActionDetector::new(dial)
        .cursor(MouseCursor::Click)
        .on::<DirectionalFocusIntent>(move |cx, intent| direction(cx, intent.direction));

    let label = match mode {
        TimePickerMode::Hour => format!(
            "Hour dial, {}",
            format_hour_field(time, always_use_24_hour_format)
        ),
        TimePickerMode::Minute => format!("Minute dial, {}", format_minute_field(time)),
    };
    Center::new()
        .child(Semantics::new(
            SemanticsProperties {
                label: Some(label),
                value: Some(time.format(always_use_24_hour_format)),
                ..SemanticsProperties::default()
            },
            focusable,
        ))
        .into_widget()
}

fn build_time_input_box(
    controller: TextEditingController,
    caption: String,
    autofocus: bool,
    has_error: bool,
    on_changed: ValueCallback<String>,
    on_submit: Callback,
    cx: &mut BuildCx<'_>,
) -> Widget {
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let field_border = |color: Color, width: f64| InputBorder::Outline {
        side: BorderSide::new(color, width),
        radius: BorderRadius::circular(8.0),
        gap_padding: 0.0,
    };
    let enabled_color = if has_error {
        scheme.error
    } else {
        Color::TRANSPARENT
    };
    let focused_color = if has_error { scheme.error } else { scheme.primary };
    let enabled_width = if has_error { 2.0 } else { 0.0 };
    let decoration = InputDecoration::new()
        .filled(true)
        .fill_color(scheme.surface_container_highest)
        .content_padding(EdgeInsets::symmetric(4.0, 10.0))
        .border(field_border(enabled_color, enabled_width))
        .enabled_border(field_border(enabled_color, enabled_width))
        .focused_border(field_border(focused_color, 2.0));

    let field = SizedBox::new(HEADER_FIELD_WIDTH, HEADER_FIELD_HEIGHT_INPUT).child(
        TextField::new()
            .controller(controller)
            .decoration(Some(decoration))
            .style(
                theme
                    .text_theme
                    .display_medium
                    .clone()
                    .with_color(scheme.on_surface),
            )
            .text_align(TextAlign::Center)
            .keyboard_type(TextInputType::Number)
            .text_input_action(TextInputAction::Done)
            .autofocus(autofocus)
            .on_changed(move |cx, text| on_changed(cx, text))
            .on_submitted(move |cx, _| on_submit(cx)),
    );

    let label = Padding::new(EdgeInsets::ltrb(0.0, 8.0, 0.0, 0.0)).child(
        Text::new(caption).style(
            theme
                .text_theme
                .body_small
                .clone()
                .with_color(scheme.on_surface_variant),
        ),
    );

    Column::new([field.into_widget(), label.into_widget()])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into_widget()
}

fn build_input_fields(
    time: TimeOfDay,
    config: &TimePickerViewConfig,
    hour_controller: TextEditingController,
    minute_controller: TextEditingController,
    error_text: Option<&str>,
    callbacks: InputCallbacks,
    cx: &mut BuildCx<'_>,
) -> Widget {
    let theme = Theme::of(cx);
    let scheme = theme.color_scheme;
    let has_error = error_text.is_some();

    let colon = SizedBox::new(COLON_WIDTH, HEADER_FIELD_HEIGHT_INPUT).child(
        Center::new().child(
            Text::new(":").style(
                theme
                    .text_theme
                    .display_medium
                    .clone()
                    .with_color(scheme.on_surface),
            ),
        ),
    );

    let mut row = vec![
        build_time_input_box(
            hour_controller,
            config.hour_label.clone(),
            true,
            has_error,
            callbacks.hour_changed,
            Rc::clone(&callbacks.submit),
            cx,
        ),
        colon.into_widget(),
        build_time_input_box(
            minute_controller,
            config.minute_label.clone(),
            false,
            has_error,
            callbacks.minute_changed,
            callbacks.submit,
            cx,
        ),
    ];

    if !config.always_use_24_hour_format {
        row.push(SizedBox::new(12.0, 0.0).into_widget());
        row.push(build_period_selector(
            time.period(),
            HEADER_FIELD_HEIGHT_INPUT,
            &callbacks.period,
            cx,
        ));
    }

    let mut column = vec![
        Row::new(row)
            .main_axis_alignment(MainAxisAlignment::Center)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .into_widget(),
    ];

    if let Some(error) = error_text {
        column.push(
            Padding::new(EdgeInsets::ltrb(0.0, 8.0, 0.0, 0.0))
                .child(
                    Text::new(error.to_owned())
                        .style(theme.text_theme.body_small.clone().with_color(scheme.error)),
                )
                .into_widget(),
        );
    }

    Column::new(column)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into_widget()
}

/// An embeddable Material 3 time picker with an hour/minute header, AM/PM
/// period toggle (in 12-hour format), and interactive clock dial or text
/// input fields.
#[derive(Clone)]
pub struct TimePicker {
    /// Initial time shown by the picker.
    pub initial_time: TimeOfDay,
    /// Whether to display a 24-hour clock instead of 12-hour AM/PM.
    pub always_use_24_hour_format: bool,
    /// Whether to display the dial or text input fields.
    pub entry_mode: TimePickerEntryMode,
    /// Whether the dial starts on hours or minutes.
    pub initial_mode: TimePickerMode,
    /// Caption under the hour field in input mode; `"Hour"` when unset.
    pub hour_label_text: Option<String>,
    /// Caption under the minute field in input mode; `"Minute"` when unset.
    pub minute_label_text: Option<String>,
    /// Error text shown for invalid input; `"Enter a valid time"` when unset.
    pub error_invalid_text: Option<String>,
    /// Called whenever the selected time changes.
    pub on_time_changed: Option<ValueCallback<TimeOfDay>>,
}

impl fmt::Debug for TimePicker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimePicker")
            .field("initial_time", &self.initial_time)
            .field("always_use_24_hour_format", &self.always_use_24_hour_format)
            .field("entry_mode", &self.entry_mode)
            .field("initial_mode", &self.initial_mode)
            .finish_non_exhaustive()
    }
}

impl TimePicker {
    /// A 12-hour dial time picker starting at `initial_time`.
    pub fn new(initial_time: TimeOfDay) -> Self {
        Self {
            initial_time,
            always_use_24_hour_format: false,
            entry_mode: TimePickerEntryMode::Dial,
            initial_mode: TimePickerMode::Hour,
            hour_label_text: None,
            minute_label_text: None,
            error_invalid_text: None,
            on_time_changed: None,
        }
    }

    /// Sets whether to use 24-hour format.
    #[must_use]
    pub fn always_use_24_hour_format(mut self, use_24_hour: bool) -> Self {
        self.always_use_24_hour_format = use_24_hour;
        self
    }

    /// Sets the entry mode (dial vs input).
    #[must_use]
    pub fn entry_mode(mut self, mode: TimePickerEntryMode) -> Self {
        self.entry_mode = mode;
        self
    }

    /// Sets whether the dial starts in hour or minute mode.
    #[must_use]
    pub fn initial_mode(mut self, mode: TimePickerMode) -> Self {
        self.initial_mode = mode;
        self
    }

    /// Sets the hour field caption.
    #[must_use]
    pub fn hour_label_text(mut self, text: impl Into<String>) -> Self {
        self.hour_label_text = Some(text.into());
        self
    }

    /// Sets the minute field caption.
    #[must_use]
    pub fn minute_label_text(mut self, text: impl Into<String>) -> Self {
        self.minute_label_text = Some(text.into());
        self
    }

    /// Sets the error text for invalid text input.
    #[must_use]
    pub fn error_invalid_text(mut self, text: impl Into<String>) -> Self {
        self.error_invalid_text = Some(text.into());
        self
    }

    /// Sets the callback invoked when the selected time changes.
    #[must_use]
    pub fn on_time_changed(mut self, f: impl Fn(&mut EventCx<'_>, TimeOfDay) + 'static) -> Self {
        self.on_time_changed = Some(Rc::new(f));
        self
    }
}

/// The state of a [`TimePicker`].
#[derive(Debug)]
pub struct TimePickerState {
    time: TimeOfDay,
    mode: TimePickerMode,
    dragging: bool,
    hour_controller: Option<TextEditingController>,
    minute_controller: Option<TextEditingController>,
    error_text: Option<String>,
}

impl TimePickerState {
    /// The currently selected time.
    pub fn time(&self) -> TimeOfDay {
        self.time
    }

    /// Whether the dial is editing hours or minutes.
    pub fn mode(&self) -> TimePickerMode {
        self.mode
    }

    /// Current input validation error, if any.
    pub fn error_text(&self) -> Option<&str> {
        self.error_text.as_deref()
    }
}

impl StatefulWidget for TimePicker {
    type State = TimePickerState;

    fn create_state(&self) -> TimePickerState {
        TimePickerState {
            time: self.initial_time,
            mode: self.initial_mode,
            dragging: false,
            hour_controller: None,
            minute_controller: None,
            error_text: None,
        }
    }
}

impl State<TimePicker> for TimePickerState {
    fn did_update_widget(&mut self, old: &TimePicker, new: &TimePicker) {
        if old.initial_time != new.initial_time {
            self.time = new.initial_time;
        }
    }

    #[allow(clippy::too_many_lines)]
    fn build(&mut self, widget: &TimePicker, cx: &mut BuildCx<'_>) -> Widget {
        let hour_controller = *self.hour_controller.get_or_insert_with(|| {
            cx.create_text_editing_controller(format_hour_field(self.time, widget.always_use_24_hour_format))
        });
        let minute_controller = *self
            .minute_controller
            .get_or_insert_with(|| cx.create_text_editing_controller(format_minute_field(self.time)));
        let handle = cx.handle::<Self>();
        let use_24h = widget.always_use_24_hour_format;
        let on_changed = widget.on_time_changed.clone();
        let error_msg = widget
            .error_invalid_text
            .clone()
            .unwrap_or_else(|| "Enter a valid time".to_owned());

        let sync_time = {
            let on_changed = on_changed.clone();
            Rc::new(move |cx: &mut EventCx<'_>, next: TimeOfDay| {
                let mut changed = false;
                handle.set_state(cx, |s| {
                    changed = s.time != next;
                    s.time = next;
                    s.error_text = None;
                });
                hour_controller.set_text(cx, format_hour_field(next, use_24h));
                minute_controller.set_text(cx, format_minute_field(next));
                if let (true, Some(f)) = (changed, &on_changed) {
                    f(cx, next);
                }
            })
        };

        let on_period: ValueCallback<DayPeriod> = {
            let sync_time = Rc::clone(&sync_time);
            Rc::new(move |cx, period| {
                if let Some(current) = handle.read(cx, |s| s.time) {
                    sync_time(cx, current.with_period(period));
                }
            })
        };

        if widget.entry_mode.is_dial() {
            let on_select_mode: ValueCallback<TimePickerMode> = Rc::new(move |cx, mode| {
                handle.set_state(cx, |s| s.mode = mode);
            });
            let dial_size = Size::new(TIME_PICKER_DIAL_SIZE, TIME_PICKER_DIAL_SIZE);
            let update_from_pos = {
                let sync_time = Rc::clone(&sync_time);
                Rc::new(move |cx: &mut EventCx<'_>, pos: Offset| {
                    if let Some((current, mode)) = handle.read(cx, |s| (s.time, s.mode)) {
                        let next = time_from_dial_offset(pos, dial_size, current, mode, use_24h);
                        sync_time(cx, next);
                    }
                })
            };
            let callbacks = DialCallbacks {
                pointer_down: {
                    let update = Rc::clone(&update_from_pos);
                    Rc::new(move |cx, pos| {
                        handle.set_state(cx, |s| s.dragging = true);
                        update(cx, pos);
                    })
                },
                pointer_move: {
                    let update = Rc::clone(&update_from_pos);
                    Rc::new(move |cx, pos| {
                        if handle.read(cx, |s| s.dragging).unwrap_or(false) {
                            update(cx, pos);
                        }
                    })
                },
                pointer_up: {
                    let update = Rc::clone(&update_from_pos);
                    Rc::new(move |cx, pos| {
                        if handle.read(cx, |s| s.dragging).unwrap_or(false) {
                            update(cx, pos);
                            handle.set_state(cx, |s| {
                                s.dragging = false;
                                if s.mode == TimePickerMode::Hour {
                                    s.mode = TimePickerMode::Minute;
                                }
                            });
                        }
                    })
                },
                pointer_cancel: Rc::new(move |cx| {
                    handle.set_state(cx, |s| s.dragging = false);
                }),
                direction: {
                    let sync_time = Rc::clone(&sync_time);
                    Rc::new(move |cx, dir| {
                        if let Some((current, mode)) = handle.read(cx, |s| (s.time, s.mode)) {
                            sync_time(cx, step_time_by_key(current, mode, dir));
                        }
                    })
                },
            };

            let header = build_dial_header(self.time, self.mode, use_24h, &on_select_mode, &on_period, cx);
            let dial = build_dial_face(self.time, self.mode, use_24h, callbacks, cx);
            Column::new([header, SizedBox::new(0.0, 24.0).into_widget(), dial])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Center)
                .into_widget()
        } else {
            let view_config = TimePickerViewConfig {
                always_use_24_hour_format: use_24h,
                hour_label: widget
                    .hour_label_text
                    .clone()
                    .unwrap_or_else(|| "Hour".to_owned()),
                minute_label: widget
                    .minute_label_text
                    .clone()
                    .unwrap_or_else(|| "Minute".to_owned()),
            };
            let parse_fields: Callback = {
                let on_changed = on_changed.clone();
                let error_msg = error_msg.clone();
                Rc::new(move |cx| {
                    let h = hour_controller.text(cx);
                    let m = minute_controller.text(cx);
                    let Some(current) = handle.read(cx, |s| s.time) else {
                        return;
                    };
                    if let Some(next) = parse_time_input(&h, &m, current.period(), use_24h) {
                        let mut changed = false;
                        handle.set_state(cx, |s| {
                            changed = s.time != next;
                            s.time = next;
                            s.error_text = None;
                        });
                        if let (true, Some(f)) = (changed, &on_changed) {
                            f(cx, next);
                        }
                    } else {
                        let msg = error_msg.clone();
                        handle.set_state(cx, |s| s.error_text = Some(msg));
                    }
                })
            };
            let callbacks = InputCallbacks {
                hour_changed: {
                    let parse = Rc::clone(&parse_fields);
                    Rc::new(move |cx, _| parse(cx))
                },
                minute_changed: {
                    let parse = Rc::clone(&parse_fields);
                    Rc::new(move |cx, _| parse(cx))
                },
                submit: parse_fields,
                period: on_period,
            };
            build_input_fields(
                self.time,
                &view_config,
                hour_controller,
                minute_controller,
                self.error_text.as_deref(),
                callbacks,
                cx,
            )
        }
    }
}

/// A Material 3 time picker dialog with clock dial and text input modes,
/// 12-hour AM/PM or 24-hour display, and Cancel / OK actions. Flutter's
/// `TimePickerDialog`.
///
/// When pushed with [`show_time_picker`], OK pops the route with the
/// selected [`TimeOfDay`] and Cancel (or dismissing the dialog) pops with
/// `None`.
#[derive(Clone)]
pub struct TimePickerDialog {
    /// Initial time shown by the dialog.
    pub initial_time: TimeOfDay,
    /// Whether to display a 24-hour clock instead of 12-hour AM/PM.
    pub always_use_24_hour_format: bool,
    /// Whether the dialog opens in dial or text input mode.
    pub initial_entry_mode: TimePickerEntryMode,
    /// Prompt at the top of the dialog; `"Select time"` in dial mode and
    /// `"Enter time"` in input mode when unset.
    pub help_text: Option<String>,
    /// Label of the cancel button; `"Cancel"` when unset.
    pub cancel_text: Option<String>,
    /// Label of the confirm button; `"OK"` when unset.
    pub confirm_text: Option<String>,
    /// Caption under the hour field in input mode; `"Hour"` when unset.
    pub hour_label_text: Option<String>,
    /// Caption under the minute field in input mode; `"Minute"` when unset.
    pub minute_label_text: Option<String>,
    /// Validation error in input mode; `"Enter a valid time"` when unset.
    pub error_invalid_text: Option<String>,
    /// Called with the selected time when OK is confirmed.
    pub on_confirm: Option<ValueCallback<TimeOfDay>>,
    /// Called when Cancel is pressed.
    pub on_cancel: Option<Callback>,
    /// Called whenever the entry mode switches between dial and input.
    pub on_entry_mode_changed: Option<ValueCallback<TimePickerEntryMode>>,
}

impl fmt::Debug for TimePickerDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimePickerDialog")
            .field("initial_time", &self.initial_time)
            .field("always_use_24_hour_format", &self.always_use_24_hour_format)
            .field("initial_entry_mode", &self.initial_entry_mode)
            .finish_non_exhaustive()
    }
}

impl TimePickerDialog {
    /// A Material 3 time picker dialog starting at `initial_time`.
    pub fn new(initial_time: TimeOfDay) -> Self {
        Self {
            initial_time,
            always_use_24_hour_format: false,
            initial_entry_mode: TimePickerEntryMode::Dial,
            help_text: None,
            cancel_text: None,
            confirm_text: None,
            hour_label_text: None,
            minute_label_text: None,
            error_invalid_text: None,
            on_confirm: None,
            on_cancel: None,
            on_entry_mode_changed: None,
        }
    }

    /// Sets whether to use 24-hour format.
    #[must_use]
    pub fn always_use_24_hour_format(mut self, use_24_hour: bool) -> Self {
        self.always_use_24_hour_format = use_24_hour;
        self
    }

    /// Sets the initial entry mode.
    #[must_use]
    pub fn initial_entry_mode(mut self, mode: TimePickerEntryMode) -> Self {
        self.initial_entry_mode = mode;
        self
    }

    /// Sets the header help text.
    #[must_use]
    pub fn help_text(mut self, text: impl Into<String>) -> Self {
        self.help_text = Some(text.into());
        self
    }

    /// Sets the cancel button text.
    #[must_use]
    pub fn cancel_text(mut self, text: impl Into<String>) -> Self {
        self.cancel_text = Some(text.into());
        self
    }

    /// Sets the confirm button text.
    #[must_use]
    pub fn confirm_text(mut self, text: impl Into<String>) -> Self {
        self.confirm_text = Some(text.into());
        self
    }

    /// Sets the hour field caption in input mode.
    #[must_use]
    pub fn hour_label_text(mut self, text: impl Into<String>) -> Self {
        self.hour_label_text = Some(text.into());
        self
    }

    /// Sets the minute field caption in input mode.
    #[must_use]
    pub fn minute_label_text(mut self, text: impl Into<String>) -> Self {
        self.minute_label_text = Some(text.into());
        self
    }

    /// Sets the validation error text in input mode.
    #[must_use]
    pub fn error_invalid_text(mut self, text: impl Into<String>) -> Self {
        self.error_invalid_text = Some(text.into());
        self
    }

    /// Sets a callback invoked when OK confirms a time.
    #[must_use]
    pub fn on_confirm(mut self, f: impl Fn(&mut EventCx<'_>, TimeOfDay) + 'static) -> Self {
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
    pub fn on_entry_mode_changed(
        mut self,
        f: impl Fn(&mut EventCx<'_>, TimePickerEntryMode) + 'static,
    ) -> Self {
        self.on_entry_mode_changed = Some(Rc::new(f));
        self
    }

    fn effective_help_text(&self, entry_mode: TimePickerEntryMode) -> String {
        self.help_text.clone().unwrap_or_else(|| {
            if entry_mode.is_input() {
                "Enter time".to_owned()
            } else {
                "Select time".to_owned()
            }
        })
    }

    fn effective_cancel_text(&self) -> String {
        self.cancel_text.clone().unwrap_or_else(|| "Cancel".to_owned())
    }

    fn effective_confirm_text(&self) -> String {
        self.confirm_text.clone().unwrap_or_else(|| "OK".to_owned())
    }

    fn effective_error_invalid(&self) -> String {
        self.error_invalid_text
            .clone()
            .unwrap_or_else(|| "Enter a valid time".to_owned())
    }
}

/// The state of a [`TimePickerDialog`].
#[derive(Debug)]
pub struct TimePickerDialogState {
    time: TimeOfDay,
    entry_mode: TimePickerEntryMode,
    mode: TimePickerMode,
    dragging: bool,
    hour_controller: Option<TextEditingController>,
    minute_controller: Option<TextEditingController>,
    error_text: Option<String>,
    autovalidate: bool,
}

impl TimePickerDialogState {
    /// The currently selected time.
    pub fn time(&self) -> TimeOfDay {
        self.time
    }

    /// The active entry mode (dial vs input).
    pub fn entry_mode(&self) -> TimePickerEntryMode {
        self.entry_mode
    }

    /// Whether the dial is editing hours or minutes.
    pub fn mode(&self) -> TimePickerMode {
        self.mode
    }

    /// The current input validation error, if any.
    pub fn error_text(&self) -> Option<&str> {
        self.error_text.as_deref()
    }
}

impl StatefulWidget for TimePickerDialog {
    type State = TimePickerDialogState;

    fn create_state(&self) -> TimePickerDialogState {
        TimePickerDialogState {
            time: self.initial_time,
            entry_mode: self.initial_entry_mode,
            mode: TimePickerMode::Hour,
            dragging: false,
            hour_controller: None,
            minute_controller: None,
            error_text: None,
            autovalidate: false,
        }
    }
}

type DialogHandle = StateHandle<TimePickerDialogState>;

fn confirm_time(cx: &mut EventCx<'_>, handle: DialogHandle, widget: &TimePickerDialog, element: ElementId) {
    let Some((entry_mode, current, hour_ctrl, min_ctrl)) = handle.read(cx, |s| {
        (s.entry_mode, s.time, s.hour_controller, s.minute_controller)
    }) else {
        return;
    };
    let chosen = if entry_mode.is_input() {
        let h = hour_ctrl.map_or_else(String::new, |c| c.text(cx));
        let m = min_ctrl.map_or_else(String::new, |c| c.text(cx));
        if let Some(parsed) = parse_time_input(&h, &m, current.period(), widget.always_use_24_hour_format) {
            handle.set_state(cx, |s| {
                s.time = parsed;
                s.error_text = None;
            });
            parsed
        } else {
            let msg = widget.effective_error_invalid();
            handle.set_state(cx, |s| {
                s.error_text = Some(msg);
                s.autovalidate = true;
            });
            return;
        }
    } else {
        current
    };

    if let Some(f) = &widget.on_confirm {
        f(cx, chosen);
    }
    if let Some(nav) = Navigator::of_element(cx, element) {
        nav.pop_with(cx, chosen);
    }
}

fn cancel_time_dialog(cx: &mut EventCx<'_>, widget: &TimePickerDialog, element: ElementId) {
    if let Some(f) = &widget.on_cancel {
        f(cx);
    }
    if let Some(nav) = Navigator::of_element(cx, element) {
        nav.pop(cx);
    }
}

fn toggle_time_entry_mode(cx: &mut EventCx<'_>, handle: DialogHandle, widget: &TimePickerDialog) {
    let Some((entry_mode, current, hour_ctrl, min_ctrl)) = handle.read(cx, |s| {
        (s.entry_mode, s.time, s.hour_controller, s.minute_controller)
    }) else {
        return;
    };
    let next_mode = match entry_mode {
        TimePickerEntryMode::Dial => TimePickerEntryMode::Input,
        TimePickerEntryMode::Input => TimePickerEntryMode::Dial,
        TimePickerEntryMode::DialOnly | TimePickerEntryMode::InputOnly => return,
    };
    match next_mode {
        TimePickerEntryMode::Input => {
            if let Some(c) = hour_ctrl {
                c.set_text(cx, format_hour_field(current, widget.always_use_24_hour_format));
            }
            if let Some(c) = min_ctrl {
                c.set_text(cx, format_minute_field(current));
            }
            handle.set_state(cx, |s| {
                s.entry_mode = TimePickerEntryMode::Input;
                s.error_text = None;
                s.autovalidate = false;
            });
        }
        TimePickerEntryMode::Dial => {
            let parsed = hour_ctrl.zip(min_ctrl).and_then(|(hc, mc)| {
                parse_time_input(
                    &hc.text(cx),
                    &mc.text(cx),
                    current.period(),
                    widget.always_use_24_hour_format,
                )
            });
            handle.set_state(cx, |s| {
                if let Some(time) = parsed {
                    s.time = time;
                }
                s.entry_mode = TimePickerEntryMode::Dial;
                s.error_text = None;
                s.autovalidate = false;
            });
        }
        TimePickerEntryMode::DialOnly | TimePickerEntryMode::InputOnly => {}
    }
    if let Some(f) = &widget.on_entry_mode_changed {
        f(cx, next_mode);
    }
}

impl State<TimePickerDialog> for TimePickerDialogState {
    #[allow(clippy::too_many_lines)]
    fn build(&mut self, widget: &TimePickerDialog, cx: &mut BuildCx<'_>) -> Widget {
        let use_24h = widget.always_use_24_hour_format;
        let hour_controller = *self
            .hour_controller
            .get_or_insert_with(|| cx.create_text_editing_controller(format_hour_field(self.time, use_24h)));
        let minute_controller = *self
            .minute_controller
            .get_or_insert_with(|| cx.create_text_editing_controller(format_minute_field(self.time)));

        let handle = cx.handle::<Self>();
        let element = cx.element();
        let theme = Theme::of(cx);
        let scheme = theme.color_scheme;

        let help_text = widget.effective_help_text(self.entry_mode);
        let help = Text::new(help_text.clone()).style(
            theme
                .text_theme
                .label_medium
                .clone()
                .with_color(scheme.on_surface_variant),
        );

        let on_period: ValueCallback<DayPeriod> = Rc::new(move |cx, period| {
            handle.set_state(cx, |s| {
                s.time = s.time.with_period(period);
            });
        });

        let body = if self.entry_mode.is_dial() {
            let on_select_mode: ValueCallback<TimePickerMode> = Rc::new(move |cx, mode| {
                handle.set_state(cx, |s| s.mode = mode);
            });
            let dial_size = Size::new(TIME_PICKER_DIAL_SIZE, TIME_PICKER_DIAL_SIZE);
            let update_pos = Rc::new(move |cx: &mut EventCx<'_>, pos: Offset| {
                let mut next_time = None;
                handle.set_state(cx, |s| {
                    let next = time_from_dial_offset(pos, dial_size, s.time, s.mode, use_24h);
                    s.time = next;
                    s.error_text = None;
                    next_time = Some(next);
                });
                if let Some(next) = next_time {
                    hour_controller.set_text(cx, format_hour_field(next, use_24h));
                    minute_controller.set_text(cx, format_minute_field(next));
                }
            });
            let callbacks = DialCallbacks {
                pointer_down: {
                    let update = Rc::clone(&update_pos);
                    Rc::new(move |cx, pos| {
                        handle.set_state(cx, |s| s.dragging = true);
                        update(cx, pos);
                    })
                },
                pointer_move: {
                    let update = Rc::clone(&update_pos);
                    Rc::new(move |cx, pos| {
                        if handle.read(cx, |s| s.dragging).unwrap_or(false) {
                            update(cx, pos);
                        }
                    })
                },
                pointer_up: {
                    let update = Rc::clone(&update_pos);
                    Rc::new(move |cx, pos| {
                        if handle.read(cx, |s| s.dragging).unwrap_or(false) {
                            update(cx, pos);
                            handle.set_state(cx, |s| {
                                s.dragging = false;
                                if s.mode == TimePickerMode::Hour {
                                    s.mode = TimePickerMode::Minute;
                                }
                            });
                        }
                    })
                },
                pointer_cancel: Rc::new(move |cx| {
                    handle.set_state(cx, |s| s.dragging = false);
                }),
                direction: Rc::new(move |cx, dir| {
                    let mut next_time = None;
                    handle.set_state(cx, |s| {
                        let next = step_time_by_key(s.time, s.mode, dir);
                        s.time = next;
                        next_time = Some(next);
                    });
                    if let Some(next) = next_time {
                        hour_controller.set_text(cx, format_hour_field(next, use_24h));
                        minute_controller.set_text(cx, format_minute_field(next));
                    }
                }),
            };

            let header = build_dial_header(self.time, self.mode, use_24h, &on_select_mode, &on_period, cx);
            let dial = build_dial_face(self.time, self.mode, use_24h, callbacks, cx);
            Column::new([header, SizedBox::new(0.0, 24.0).into_widget(), dial])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Center)
                .into_widget()
        } else {
            let view_config = TimePickerViewConfig {
                always_use_24_hour_format: use_24h,
                hour_label: widget
                    .hour_label_text
                    .clone()
                    .unwrap_or_else(|| "Hour".to_owned()),
                minute_label: widget
                    .minute_label_text
                    .clone()
                    .unwrap_or_else(|| "Minute".to_owned()),
            };
            let error_msg = widget.effective_error_invalid();
            let validate_live: Callback = Rc::new(move |cx| {
                let h = hour_controller.text(cx);
                let m = minute_controller.text(cx);
                let Some(current) = handle.read(cx, |s| s.time) else {
                    return;
                };
                if let Some(parsed) = parse_time_input(&h, &m, current.period(), use_24h) {
                    handle.set_state(cx, |s| {
                        s.time = parsed;
                        s.error_text = None;
                    });
                } else {
                    let msg = error_msg.clone();
                    handle.set_state(cx, |s| {
                        if s.autovalidate {
                            s.error_text = Some(msg);
                        }
                    });
                }
            });
            let submit_config = widget.clone();
            let callbacks = InputCallbacks {
                hour_changed: {
                    let v = Rc::clone(&validate_live);
                    Rc::new(move |cx, _| v(cx))
                },
                minute_changed: {
                    let v = Rc::clone(&validate_live);
                    Rc::new(move |cx, _| v(cx))
                },
                submit: Rc::new(move |cx| {
                    confirm_time(cx, handle, &submit_config, element);
                }),
                period: on_period,
            };
            build_input_fields(
                self.time,
                &view_config,
                hour_controller,
                minute_controller,
                self.error_text.as_deref(),
                callbacks,
                cx,
            )
        };

        let mut actions_row = Vec::new();
        if self.entry_mode.can_switch() {
            let (icon, tooltip) = if self.entry_mode.is_dial() {
                (Icons::keyboard(), "Switch to text input mode")
            } else {
                (Icons::schedule(), "Switch to dial mode")
            };
            let toggle_config = widget.clone();
            actions_row.push(
                Tooltip::new(
                    tooltip,
                    IconButton::new(Icon::new(icon).color(scheme.on_surface_variant))
                        .on_pressed(move |cx| toggle_time_entry_mode(cx, handle, &toggle_config)),
                )
                .into_widget(),
            );
        }
        actions_row.push(Spacer::new().into_widget());
        let cancel_config = widget.clone();
        actions_row.push(
            TextButton::new(Text::new(widget.effective_cancel_text()))
                .on_pressed(move |cx| cancel_time_dialog(cx, &cancel_config, element))
                .into_widget(),
        );
        actions_row.push(SizedBox::new(8.0, 0.0).into_widget());
        let confirm_config = widget.clone();
        actions_row.push(
            TextButton::new(Text::new(widget.effective_confirm_text()))
                .on_pressed(move |cx| confirm_time(cx, handle, &confirm_config, element))
                .into_widget(),
        );

        let content = SizedBox::from_options(Some(TIME_PICKER_PORTRAIT_WIDTH), None).child(
            Padding::new(EdgeInsets::ltrb(24.0, 24.0, 24.0, 20.0)).child(
                Column::new([
                    help.into_widget(),
                    SizedBox::new(0.0, 20.0).into_widget(),
                    body,
                    SizedBox::new(0.0, 20.0).into_widget(),
                    Row::new(actions_row)
                        .cross_axis_alignment(CrossAxisAlignment::Center)
                        .into_widget(),
                ])
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
            ),
        );

        let dialog = Dialog::new()
            .inset_padding(EdgeInsets::symmetric(16.0, 24.0))
            .child(content);

        Semantics::new(
            SemanticsProperties {
                label: Some(help_text),
                scopes_route: Some(true),
                ..SemanticsProperties::default()
            },
            dialog,
        )
        .into_widget()
    }
}

/// Shows a Material 3 [`TimePickerDialog`] above the current route of
/// `navigator`. Flutter's `showTimePicker`.
///
/// `on_result` receives `Some(time)` when confirmed with OK, or `None` when
/// cancelled or dismissed via the barrier or Escape.
pub fn show_time_picker(
    cx: &mut impl OwnerContext,
    navigator: NavigatorHandle,
    dialog: TimePickerDialog,
    on_result: impl Fn(&mut EventCx<'_>, Option<TimeOfDay>) + 'static,
) -> Option<RouteId> {
    let callback: RouteResultCallback = Rc::new(move |cx, value: Option<Rc<dyn Any>>| {
        let time = value.and_then(|v| v.downcast_ref::<TimeOfDay>().copied());
        on_result(cx, time);
    });
    show_dialog(
        cx,
        navigator,
        move |_| dialog.clone().into_widget(),
        Some(callback),
    )
}
