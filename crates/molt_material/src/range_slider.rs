//! Flutter's Material 3 `RangeSlider`: two thumbs choosing a range, with
//! the shapes of `RoundedRectRangeSliderTrackShape`,
//! `RoundRangeSliderThumbShape` and `RoundRangeSliderTickMarkShape`.

use std::fmt;
use std::rc::Rc;

use molt_core::{Color, Offset, RRect, Radius, Rect, Size, TextDirection};
use molt_paint::{Canvas, Paint};
use molt_widgets::{
    BuildCx, CustomPaint, CustomPainter, DirectionalFocusIntent, Directionality, EventCx,
    FocusableActionDetector, GestureDetector, HitTestBehavior, IgnorePointer, IntoWidget, LayoutBuilder,
    MouseCursor, MouseRegion, Positioned, SizedBox, Stack, State, StateHandle, StatefulWidget,
    TraversalDirection, Widget,
};

use crate::slider::{
    SLIDER_ACTIVE_TRACK_EXTRA, SLIDER_HEIGHT, SLIDER_KEY_STEP, SLIDER_OVERLAY_RADIUS, SLIDER_PREFERRED_WIDTH,
    SLIDER_THUMB_RADIUS, SLIDER_TRACK_HEIGHT, SLIDER_TRACK_INSET,
};
use crate::theme::Theme;

/// A start and an end value. Flutter's `RangeValues`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeValues {
    /// The smaller value.
    pub start: f64,
    /// The larger value.
    pub end: f64,
}

impl RangeValues {
    /// The range from `start` to `end`.
    pub const fn new(start: f64, end: f64) -> Self {
        Self { start, end }
    }
}

/// Which thumb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeThumb {
    /// The start thumb.
    Start,
    /// The end thumb.
    End,
}

/// Called with new values.
pub type RangeCallback = Rc<dyn Fn(&mut EventCx<'_>, RangeValues)>;

/// A slider choosing a range. Flutter's `RangeSlider`.
///
/// Each thumb takes keyboard focus on its own (start first in reading
/// order); a focused thumb shows its state layer and moves with the arrow
/// keys by one division (or a twentieth of the range), never past the
/// other thumb. Flutter's `RangeSlider` has no keyboard support; this
/// follows its `Slider`.
#[derive(Clone)]
pub struct RangeSlider {
    /// The current range.
    pub values: RangeValues,
    /// The smallest value.
    pub min: f64,
    /// The largest value.
    pub max: f64,
    /// Snaps to this many steps.
    pub divisions: Option<u32>,
    /// Called while dragging; `None` disables the slider.
    pub on_changed: Option<RangeCallback>,
    /// Called when a drag starts.
    pub on_change_start: Option<RangeCallback>,
    /// Called when a drag ends.
    pub on_change_end: Option<RangeCallback>,
    /// Track and thumb color, the primary when `None`.
    pub active_color: Option<Color>,
    /// Inactive track color.
    pub inactive_color: Option<Color>,
}

impl fmt::Debug for RangeSlider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RangeSlider")
            .field("values", &self.values)
            .field("min", &self.min)
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

impl RangeSlider {
    /// A slider over 0 to 1 showing `values`.
    pub fn new(values: RangeValues) -> Self {
        Self {
            values,
            min: 0.0,
            max: 1.0,
            divisions: None,
            on_changed: None,
            on_change_start: None,
            on_change_end: None,
            active_color: None,
            inactive_color: None,
        }
    }

    /// Sets the value range.
    #[must_use]
    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    /// Sets the divisions.
    #[must_use]
    pub fn divisions(mut self, divisions: u32) -> Self {
        self.divisions = Some(divisions);
        self
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, RangeValues) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets `on_change_start`.
    #[must_use]
    pub fn on_change_start(mut self, f: impl Fn(&mut EventCx<'_>, RangeValues) + 'static) -> Self {
        self.on_change_start = Some(Rc::new(f));
        self
    }

    /// Sets `on_change_end`.
    #[must_use]
    pub fn on_change_end(mut self, f: impl Fn(&mut EventCx<'_>, RangeValues) + 'static) -> Self {
        self.on_change_end = Some(Rc::new(f));
        self
    }

    fn fraction(&self, value: f64) -> f64 {
        if self.max > self.min {
            ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The value at fraction `t`, snapped to the divisions.
    pub fn value_at(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let t = match self.divisions {
            Some(d) if d > 0 => (t * f64::from(d)).round() / f64::from(d),
            _ => t,
        };
        self.min + (self.max - self.min) * t
    }
}

/// The state of a [`RangeSlider`].
#[derive(Debug, Default)]
pub struct RangeSliderState {
    dragging: Option<RangeThumb>,
    /// The dragged thumb's unsnapped fraction.
    drag_fraction: f64,
    hovered: bool,
    focused: Option<RangeThumb>,
}

impl RangeSliderState {
    /// The thumb being dragged.
    pub fn dragging(&self) -> Option<RangeThumb> {
        self.dragging
    }

    /// The thumb with keyboard focus.
    pub fn focused(&self) -> Option<RangeThumb> {
        self.focused
    }
}

/// The fraction one arrow key press moves a thumb.
fn key_step(w: &RangeSlider) -> f64 {
    match w.divisions {
        Some(d) if d > 0 => 1.0 / f64::from(d),
        _ => SLIDER_KEY_STEP,
    }
}

/// Moves `thumb` one key step along `direction`.
fn nudge(cx: &mut EventCx<'_>, w: &RangeSlider, thumb: RangeThumb, direction: TraversalDirection, rtl: bool) {
    let sign = match direction {
        TraversalDirection::Up => 1.0,
        TraversalDirection::Down => -1.0,
        TraversalDirection::Right => {
            if rtl {
                -1.0
            } else {
                1.0
            }
        }
        TraversalDirection::Left => {
            if rtl {
                1.0
            } else {
                -1.0
            }
        }
    };
    let current = match thumb {
        RangeThumb::Start => w.values.start,
        RangeThumb::End => w.values.end,
    };
    apply(cx, w, thumb, w.fraction(current) + sign * key_step(w));
}

/// An invisible focus target over one thumb, taking the arrow keys.
fn thumb_focus(w: &RangeSlider, handle: Handle, thumb: RangeThumb, center: Offset, rtl: bool) -> Widget {
    let w = w.clone();
    let r = SLIDER_OVERLAY_RADIUS;
    let detector = FocusableActionDetector::new(SizedBox::new(2.0 * r, 2.0 * r))
        .on_focus_change(move |cx, on| {
            handle.set_state(cx, |s| {
                if on {
                    s.focused = Some(thumb);
                } else if s.focused == Some(thumb) {
                    s.focused = None;
                }
            });
        })
        .on::<DirectionalFocusIntent>(move |cx, intent| nudge(cx, &w, thumb, intent.direction, rtl));
    Positioned::new(IgnorePointer {
        ignoring: true,
        child: Some(detector.into_widget()),
    })
    .left(center.dx - r)
    .top(center.dy - r)
    .into_widget()
}

impl StatefulWidget for RangeSlider {
    type State = RangeSliderState;

    fn create_state(&self) -> RangeSliderState {
        RangeSliderState::default()
    }
}

/// The fraction of the track under local `x`.
fn fraction_at(x: f64, width: f64, rtl: bool) -> f64 {
    let track = (width - 2.0 * SLIDER_TRACK_INSET).max(1.0);
    let t = ((x - SLIDER_TRACK_INSET) / track).clamp(0.0, 1.0);
    if rtl { 1.0 - t } else { t }
}

type Handle = StateHandle<RangeSliderState>;

/// Starts a drag of the thumb nearest to fraction `t` (the end thumb wins a
/// tie when `t` is past both, the start thumb otherwise).
fn begin(cx: &mut EventCx<'_>, handle: Handle, w: &RangeSlider, t: f64) {
    let s = w.fraction(w.values.start);
    let e = w.fraction(w.values.end);
    let thumb = if t <= s || (t < e && t - s <= e - t) {
        RangeThumb::Start
    } else {
        RangeThumb::End
    };
    handle.set_state(cx, |st| {
        st.dragging = Some(thumb);
        st.drag_fraction = t;
    });
    if let Some(f) = &w.on_change_start {
        f(cx, w.values);
    }
    apply(cx, w, thumb, t);
}

/// Moves `thumb` to fraction `t`, never past the other thumb.
fn apply(cx: &mut EventCx<'_>, w: &RangeSlider, thumb: RangeThumb, t: f64) {
    let value = w.value_at(t);
    let values = match thumb {
        RangeThumb::Start => RangeValues::new(value.min(w.values.end), w.values.end),
        RangeThumb::End => RangeValues::new(w.values.start, value.max(w.values.start)),
    };
    if values != w.values
        && let Some(f) = &w.on_changed
    {
        f(cx, values);
    }
}

fn end(cx: &mut EventCx<'_>, handle: Handle, w: &RangeSlider) {
    let was = handle.read(cx, |s| s.dragging).flatten();
    handle.set_state(cx, |s| s.dragging = None);
    if was.is_some()
        && let Some(f) = &w.on_change_end
    {
        f(cx, w.values);
    }
}

impl RangeSliderState {
    fn painter(&self, widget: &RangeSlider, scheme: &crate::ColorScheme, rtl: bool) -> RangeSliderPainter {
        let enabled = widget.on_changed.is_some();
        let active = if enabled {
            widget.active_color.unwrap_or(scheme.primary)
        } else {
            scheme.on_surface.scale_alpha(0.38)
        };
        let inactive = if enabled {
            widget.inactive_color.unwrap_or(scheme.surface_container_highest)
        } else {
            scheme.on_surface.scale_alpha(0.12)
        };
        let thumb = if enabled {
            widget.active_color.unwrap_or(scheme.primary)
        } else {
            crate::alpha_blend(scheme.on_surface.scale_alpha(0.38), scheme.surface)
        };
        let (overlay, overlay_thumb) = match (enabled, self.dragging, self.focused, self.hovered) {
            (true, Some(thumb), _, _) | (true, None, Some(thumb), _) => {
                (active.scale_alpha(0.1), Some(thumb))
            }
            (true, None, None, true) => (active.scale_alpha(0.08), None),
            _ => (Color::TRANSPARENT, None),
        };
        RangeSliderPainter {
            start: widget.fraction(widget.values.start),
            end: widget.fraction(widget.values.end),
            rtl,
            divisions: widget.divisions,
            active_color: active,
            inactive_color: inactive,
            thumb_color: thumb,
            overlay_color: overlay,
            overlay_thumb,
            active_tick_color: scheme.on_primary.scale_alpha(0.38),
            inactive_tick_color: scheme.on_surface_variant.scale_alpha(0.38),
            shadow_color: scheme.shadow,
        }
    }
}

impl State<RangeSlider> for RangeSliderState {
    fn build(&mut self, widget: &RangeSlider, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        let enabled = widget.on_changed.is_some();
        let painter = self.painter(widget, &theme.color_scheme, rtl);
        let handle: Handle = cx.handle();
        let w = widget.clone();
        let layout = LayoutBuilder::new(move |_cx, constraints| {
            let width = if constraints.max_width.is_finite() {
                constraints.max_width
            } else {
                SLIDER_PREFERRED_WIDTH
            };
            let track = CustomPaint::new(painter.clone()).child(SizedBox::new(width, SLIDER_HEIGHT));
            if w.on_changed.is_none() {
                return track.into_widget();
            }
            let (w1, w2, w3, w4, w5) = (w.clone(), w.clone(), w.clone(), w.clone(), w.clone());
            let (start, end_center) = painter.thumb_centers(Size::new(width, SLIDER_HEIGHT));
            let gestures = GestureDetector::new()
                .behavior(HitTestBehavior::Opaque)
                .on_tap_down(move |cx, d| {
                    begin(cx, handle, &w1, fraction_at(d.local_position.dx, width, rtl));
                })
                .on_tap_up(move |cx, _| end(cx, handle, &w2))
                .on_horizontal_drag_start(move |cx, d| {
                    if handle.read(cx, |s| s.dragging.is_none()).unwrap_or(true) {
                        begin(cx, handle, &w3, fraction_at(d.local_position.dx, width, rtl));
                    }
                })
                .on_horizontal_drag_update(move |cx, d| {
                    let track = (width - 2.0 * SLIDER_TRACK_INSET).max(1.0);
                    let dx = d.primary_delta.unwrap_or(d.delta.dx) / track;
                    let dx = if rtl { -dx } else { dx };
                    let mut moved = None;
                    handle.set_state(cx, |s| {
                        s.drag_fraction = (s.drag_fraction + dx).clamp(0.0, 1.0);
                        moved = s.dragging.map(|thumb| (thumb, s.drag_fraction));
                    });
                    if let Some((thumb, t)) = moved {
                        apply(cx, &w4, thumb, t);
                    }
                })
                .on_horizontal_drag_end(move |cx, _| end(cx, handle, &w5))
                .child(track)
                .into_widget();
            // The thumbs take focus in reading order.
            let thumbs = [
                thumb_focus(&w, handle, RangeThumb::Start, start, rtl),
                thumb_focus(&w, handle, RangeThumb::End, end_center, rtl),
            ];
            Stack::new(std::iter::once(gestures).chain(thumbs)).into_widget()
        });
        MouseRegion::new()
            .cursor(if enabled {
                MouseCursor::Click
            } else {
                MouseCursor::Defer
            })
            .on_enter(move |cx, _| {
                handle.set_state(cx, |s| s.hovered = true);
            })
            .on_exit(move |cx, _| {
                handle.set_state(cx, |s| s.hovered = false);
            })
            .child(layout)
            .into_widget()
    }
}

/// Paints a range slider.
#[derive(Clone, Debug, PartialEq)]
pub struct RangeSliderPainter {
    /// The start as a fraction of the range.
    pub start: f64,
    /// The end as a fraction of the range.
    pub end: f64,
    /// Whether the minimum is on the right.
    pub rtl: bool,
    /// Divisions, for tick marks.
    pub divisions: Option<u32>,
    /// Active track color.
    pub active_color: Color,
    /// Inactive track color.
    pub inactive_color: Color,
    /// Thumb color.
    pub thumb_color: Color,
    /// State layer around the dragged (or both) thumbs.
    pub overlay_color: Color,
    /// The thumb the overlay is drawn on; both when `None`.
    pub overlay_thumb: Option<RangeThumb>,
    /// Ticks on the active track.
    pub active_tick_color: Color,
    /// Ticks on the inactive track.
    pub inactive_tick_color: Color,
    /// Thumb shadow color.
    pub shadow_color: Color,
}

impl RangeSliderPainter {
    /// The centers of the start and end thumbs in a box of `size`.
    pub fn thumb_centers(&self, size: Size) -> (Offset, Offset) {
        let track = size.width - 2.0 * SLIDER_TRACK_INSET;
        let x = |t: f64| SLIDER_TRACK_INSET + track * if self.rtl { 1.0 - t } else { t };
        let cy = size.height / 2.0;
        (Offset::new(x(self.start), cy), Offset::new(x(self.end), cy))
    }
}

impl CustomPainter for RangeSliderPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let cy = size.height / 2.0;
        let left = SLIDER_TRACK_INSET;
        let right = size.width - SLIDER_TRACK_INSET;
        let (s, e) = self.thumb_centers(size);
        let (lo, hi) = if s.dx <= e.dx { (s.dx, e.dx) } else { (e.dx, s.dx) };
        let h = SLIDER_TRACK_HEIGHT;
        let ah = h + SLIDER_ACTIVE_TRACK_EXTRA;
        let r = Radius::circular(h / 2.0);
        let left_rect = Rect::from_ltrb(left, cy - h / 2.0, lo, cy + h / 2.0);
        let right_rect = Rect::from_ltrb(hi, cy - h / 2.0, right, cy + h / 2.0);
        let active_rect = Rect::from_ltrb(lo, cy - ah / 2.0, hi, cy + ah / 2.0);
        let inactive = Paint::fill(self.inactive_color);
        if left_rect.width() > 0.0 {
            canvas.draw_rrect(
                RRect::from_rect_and_corners(left_rect, r, Radius::ZERO, Radius::ZERO, r),
                &inactive,
            );
        }
        if right_rect.width() > 0.0 {
            canvas.draw_rrect(
                RRect::from_rect_and_corners(right_rect, Radius::ZERO, r, r, Radius::ZERO),
                &inactive,
            );
        }
        if active_rect.width() > 0.0 {
            canvas.draw_rect(active_rect, &Paint::fill(self.active_color));
        }
        if let Some(d) = self.divisions.filter(|&d| d > 0) {
            let pad = h / 2.0;
            let span = right - left - 2.0 * pad;
            for i in 0..=d {
                let x = left + pad + span * f64::from(i) / f64::from(d);
                let color = if x >= lo && x <= hi {
                    self.active_tick_color
                } else {
                    self.inactive_tick_color
                };
                canvas.draw_circle(Offset::new(x, cy), h / 4.0, &Paint::fill(color));
            }
        }
        if self.overlay_color.a > 0.0 {
            let centers: Vec<Offset> = match self.overlay_thumb {
                Some(RangeThumb::Start) => vec![s],
                Some(RangeThumb::End) => vec![e],
                None => vec![s, e],
            };
            for c in centers {
                canvas.draw_circle(c, SLIDER_OVERLAY_RADIUS, &Paint::fill(self.overlay_color));
            }
        }
        for c in [s, e] {
            let rect = Rect::from_center(c, 2.0 * SLIDER_THUMB_RADIUS, 2.0 * SLIDER_THUMB_RADIUS);
            crate::material::paint_shape_shadow(
                canvas,
                crate::MaterialShape::Circle,
                rect,
                self.shadow_color,
                1.0,
            );
            canvas.draw_circle(c, SLIDER_THUMB_RADIUS, &Paint::fill(self.thumb_color));
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}
