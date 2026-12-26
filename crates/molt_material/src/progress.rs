//! Flutter's `LinearProgressIndicator` and `CircularProgressIndicator`,
//! with Material 3 (2023) defaults.

use std::f64::consts::PI;
use std::time::Duration;

use molt_animation::{AnimationController, Cubic, Curve, Interval, curves};
use molt_core::{BoxConstraints, Color, Offset, Rect, Size, TextDirection};
use molt_paint::{Canvas, Paint, StrokeCap};
use molt_widgets::{
    BuildCx, ConstrainedBox, CustomPaint, CustomPainter, Directionality, IntoWidget, State, StatefulWidget,
    Widget,
};

use crate::theme::Theme;

/// Minimum height of a linear indicator, Flutter's
/// `_kLinearProgressIndicatorHeight`.
pub const LINEAR_PROGRESS_HEIGHT: f64 = 4.0;
/// Minimum side of a circular indicator, Flutter's
/// `_kMinCircularProgressIndicatorSize`.
pub const CIRCULAR_PROGRESS_SIZE: f64 = 36.0;
/// Default stroke width of a circular indicator.
pub const CIRCULAR_PROGRESS_STROKE: f64 = 4.0;
/// One cycle of the indeterminate linear animation, Flutter's
/// `_kIndeterminateLinearDuration`.
pub const LINEAR_INDETERMINATE_PERIOD: Duration = Duration::from_millis(1800);
/// One head-and-tail cycle of the indeterminate circular animation.
pub const CIRCULAR_INDETERMINATE_PERIOD: Duration = Duration::from_millis(1333);

/// The state of both indicators: the repeating controller of the
/// indeterminate animation.
#[derive(Debug)]
pub struct ProgressIndicatorState {
    controller: AnimationController,
    running: bool,
}

impl ProgressIndicatorState {
    fn new(period: Duration) -> Self {
        Self {
            controller: AnimationController::new(period),
            running: false,
        }
    }

    /// The indeterminate animation, 0 to 1 over a cycle.
    pub fn animation_value(&self) -> f64 {
        self.controller.value()
    }

    /// Whether the indeterminate animation runs.
    pub fn is_animating(&self) -> bool {
        self.running
    }

    fn sync(&mut self, indeterminate: bool, cx: &mut BuildCx<'_>) {
        if indeterminate && !self.running {
            self.controller.repeat(None, None, false, None);
            self.running = true;
            cx.start_ticker();
        } else if !indeterminate && self.running {
            self.controller.stop();
            self.running = false;
            cx.stop_ticker();
        }
    }

    fn on_tick(&mut self, cx: &mut BuildCx<'_>, elapsed: Duration) {
        if self.controller.tick(elapsed).changed {
            cx.mark_needs_build();
        }
    }
}

// ---------------------------------------------------------------------------
// Linear.

/// A horizontal bar showing progress, or an endless animation without a
/// value. Flutter's `LinearProgressIndicator`.
///
/// It fills the available width and is 4 high unless `min_height` says
/// otherwise.
#[derive(Clone, Debug, Default)]
pub struct LinearProgressIndicator {
    /// Progress in `0..=1`; indeterminate when `None`.
    pub value: Option<f64>,
    /// Bar color; the theme's primary when unset.
    pub color: Option<Color>,
    /// Track color; the theme's secondary container when unset.
    pub background_color: Option<Color>,
    /// Height.
    pub min_height: Option<f64>,
}

impl LinearProgressIndicator {
    /// An indeterminate indicator.
    pub fn new() -> Self {
        Self::default()
    }

    /// A determinate indicator at `value`.
    pub fn value(value: f64) -> Self {
        Self {
            value: Some(value),
            ..Self::default()
        }
    }

    /// Sets the bar color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the track color.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the height.
    pub fn min_height(mut self, height: f64) -> Self {
        self.min_height = Some(height);
        self
    }
}

impl StatefulWidget for LinearProgressIndicator {
    type State = ProgressIndicatorState;

    fn create_state(&self) -> ProgressIndicatorState {
        ProgressIndicatorState::new(LINEAR_INDETERMINATE_PERIOD)
    }
}

impl State<LinearProgressIndicator> for ProgressIndicatorState {
    fn init_state(&mut self, widget: &LinearProgressIndicator, cx: &mut BuildCx<'_>) {
        self.sync(widget.value.is_none(), cx);
    }

    fn did_update_widget_with_cx(
        &mut self,
        _old: &LinearProgressIndicator,
        new: &LinearProgressIndicator,
        cx: &mut BuildCx<'_>,
    ) {
        self.sync(new.value.is_none(), cx);
    }

    fn on_tick(&mut self, _widget: &LinearProgressIndicator, cx: &mut BuildCx<'_>, elapsed: Duration) {
        ProgressIndicatorState::on_tick(self, cx, elapsed);
    }

    fn build(&mut self, widget: &LinearProgressIndicator, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let pt = &theme.progress_indicator_theme;
        let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        let height = widget
            .min_height
            .or(pt.linear_min_height)
            .unwrap_or(LINEAR_PROGRESS_HEIGHT);
        let painter = LinearProgressPainter {
            value: widget.value,
            animation: self.controller.value(),
            color: widget.color.or(pt.color).unwrap_or(scheme.primary),
            background_color: widget
                .background_color
                .or(pt.linear_track_color)
                .unwrap_or(scheme.secondary_container),
            rtl,
        };
        ConstrainedBox::new(BoxConstraints::new(
            f64::INFINITY,
            f64::INFINITY,
            height,
            f64::INFINITY,
        ))
        .child(CustomPaint::new(painter))
        .into_widget()
    }
}

/// Paints a linear indicator. Flutter's `_LinearProgressIndicatorPainter`.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearProgressPainter {
    /// Progress, or `None` for the indeterminate animation.
    pub value: Option<f64>,
    /// The indeterminate animation, 0 to 1.
    pub animation: f64,
    /// Bar color.
    pub color: Color,
    /// Track color.
    pub background_color: Color,
    /// Whether progress runs right to left.
    pub rtl: bool,
}

impl LinearProgressPainter {
    /// The bars drawn at animation value `t` for a width, as (x, width)
    /// pairs in left-to-right coordinates.
    pub fn indeterminate_bars(t: f64, width: f64) -> [(f64, f64); 2] {
        let ms = |v: f64| v / 1800.0;
        let line1_head = Interval::with_curve(0.0, ms(750.0), Cubic::new(0.2, 0.0, 0.8, 1.0)).transform(t);
        let line1_tail =
            Interval::with_curve(ms(333.0), ms(333.0 + 750.0), Cubic::new(0.4, 0.0, 1.0, 1.0)).transform(t);
        let line2_head =
            Interval::with_curve(ms(1000.0), ms(1000.0 + 567.0), Cubic::new(0.0, 0.0, 0.65, 1.0))
                .transform(t);
        let line2_tail =
            Interval::with_curve(ms(1267.0), ms(1267.0 + 533.0), Cubic::new(0.10, 0.0, 0.45, 1.0))
                .transform(t);
        [
            (width * line1_tail, width * (line1_head - line1_tail)),
            (width * line2_tail, width * (line2_head - line2_tail)),
        ]
    }
}

impl CustomPainter for LinearProgressPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        canvas.draw_rect(
            Rect::from_origin_size(Offset::ZERO, size),
            &Paint::fill(self.background_color),
        );
        let mut bar = |x: f64, w: f64| {
            if w <= 0.0 {
                return;
            }
            let left = if self.rtl { size.width - x - w } else { x };
            canvas.draw_rect(
                Rect::from_ltwh(left, 0.0, w, size.height),
                &Paint::fill(self.color),
            );
        };
        match self.value {
            Some(v) => bar(0.0, v.clamp(0.0, 1.0) * size.width),
            None => {
                for (x, w) in Self::indeterminate_bars(self.animation, size.width) {
                    bar(x, w);
                }
            }
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

// ---------------------------------------------------------------------------
// Circular.

/// A circle showing progress as an arc, or a spinning arc without a value.
/// Flutter's `CircularProgressIndicator`.
///
/// It is at least 36 x 36.
#[derive(Clone, Debug, Default)]
pub struct CircularProgressIndicator {
    /// Progress in `0..=1`; indeterminate when `None`.
    pub value: Option<f64>,
    /// Arc color; the theme's primary when unset.
    pub color: Option<Color>,
    /// Color of the full circle behind the arc; none when unset.
    pub background_color: Option<Color>,
    /// Stroke width.
    pub stroke_width: f64,
}

impl CircularProgressIndicator {
    /// An indeterminate indicator.
    pub fn new() -> Self {
        Self {
            stroke_width: CIRCULAR_PROGRESS_STROKE,
            ..Self::default()
        }
    }

    /// A determinate indicator at `value`.
    pub fn value(value: f64) -> Self {
        Self {
            value: Some(value),
            ..Self::new()
        }
    }

    /// Sets the arc color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the track color.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the stroke width.
    pub fn stroke_width(mut self, width: f64) -> Self {
        self.stroke_width = width;
        self
    }
}

impl StatefulWidget for CircularProgressIndicator {
    type State = ProgressIndicatorState;

    fn create_state(&self) -> ProgressIndicatorState {
        ProgressIndicatorState::new(CIRCULAR_INDETERMINATE_PERIOD)
    }
}

impl State<CircularProgressIndicator> for ProgressIndicatorState {
    fn init_state(&mut self, widget: &CircularProgressIndicator, cx: &mut BuildCx<'_>) {
        self.sync(widget.value.is_none(), cx);
    }

    fn did_update_widget_with_cx(
        &mut self,
        _old: &CircularProgressIndicator,
        new: &CircularProgressIndicator,
        cx: &mut BuildCx<'_>,
    ) {
        self.sync(new.value.is_none(), cx);
    }

    fn on_tick(&mut self, _widget: &CircularProgressIndicator, cx: &mut BuildCx<'_>, elapsed: Duration) {
        ProgressIndicatorState::on_tick(self, cx, elapsed);
    }

    fn build(&mut self, widget: &CircularProgressIndicator, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let pt = &theme.progress_indicator_theme;
        let painter = CircularProgressPainter {
            value: widget.value,
            animation: self.controller.value(),
            color: widget.color.or(pt.color).unwrap_or(theme.color_scheme.primary),
            background_color: widget.background_color.or(pt.circular_track_color),
            stroke_width: widget.stroke_width,
        };
        ConstrainedBox::new(BoxConstraints::new(
            CIRCULAR_PROGRESS_SIZE,
            f64::INFINITY,
            CIRCULAR_PROGRESS_SIZE,
            f64::INFINITY,
        ))
        .child(CustomPaint::new(painter))
        .into_widget()
    }
}

/// Paints a circular indicator. Flutter's
/// `_CircularProgressIndicatorPainter`.
#[derive(Clone, Debug, PartialEq)]
pub struct CircularProgressPainter {
    /// Progress, or `None` for the indeterminate animation.
    pub value: Option<f64>,
    /// The indeterminate animation, 0 to 1 per head-and-tail cycle.
    pub animation: f64,
    /// Arc color.
    pub color: Color,
    /// Full circle behind the arc.
    pub background_color: Option<Color>,
    /// Stroke width.
    pub stroke_width: f64,
}

impl CircularProgressPainter {
    /// Start angle and sweep (radians, clockwise from three o'clock) at
    /// animation value `t` of the indeterminate animation.
    pub fn indeterminate_arc(t: f64) -> (f64, f64) {
        let head = Interval::with_curve(0.0, 0.5, curves::FAST_OUT_SLOW_IN).transform(t);
        let tail = Interval::with_curve(0.5, 1.0, curves::FAST_OUT_SLOW_IN).transform(t);
        let start = -PI / 2.0 + tail * 1.5 * PI + t * 2.0 * PI * 2.0 + t * 0.5 * PI;
        let sweep = ((head - tail) * 1.5 * PI).max(0.001);
        (start, sweep)
    }
}

impl CustomPainter for CircularProgressPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let rect = Rect::from_origin_size(Offset::ZERO, size).deflate(self.stroke_width / 2.0);
        if let Some(bg) = self.background_color {
            canvas.draw_arc(rect, 0.0, 2.0 * PI, false, &Paint::stroke(bg, self.stroke_width));
        }
        let (start, sweep, cap) = if let Some(v) = self.value {
            (-PI / 2.0, v.clamp(0.0, 1.0) * 2.0 * PI, StrokeCap::Butt)
        } else {
            let (start, sweep) = Self::indeterminate_arc(self.animation);
            (start, sweep, StrokeCap::Square)
        };
        if sweep > 0.0 {
            canvas.draw_arc(
                rect,
                start,
                sweep,
                false,
                &Paint::stroke(self.color, self.stroke_width).with_stroke_cap(cap),
            );
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}
