//! Flutter's `Slider`, with Material 3 (2023) defaults.

use std::rc::Rc;

use molt_core::{BorderRadius, Clip, Color, EdgeInsets, Offset, RRect, Radius, Rect, Size, TextDirection};
use molt_paint::{Canvas, Paint};
use molt_widgets::{
    Align, BuildCx, CustomPaint, CustomPainter, DecoratedBox, DirectionalFocusIntent, Directionality,
    EventCx, FocusHandle, FocusableActionDetector, GestureDetector, HitTestBehavior, IntoWidget,
    LayoutBuilder, MouseCursor, Padding, Positioned, SizedBox, Stack, State, StatefulWidget, Text,
    TraversalDirection, ValueCallback, Widget,
};

use crate::state::WidgetStates;
use crate::theme::Theme;

/// Height of a slider, Flutter's `kMinInteractiveDimension`.
pub const SLIDER_HEIGHT: f64 = 48.0;
/// Distance from each end of the slider to the track: the overlay radius.
pub const SLIDER_TRACK_INSET: f64 = 24.0;
/// Height of the inactive track.
pub const SLIDER_TRACK_HEIGHT: f64 = 4.0;
/// Extra height of the active track, Flutter's
/// `additionalActiveTrackHeight`.
pub const SLIDER_ACTIVE_TRACK_EXTRA: f64 = 2.0;
/// Radius of the thumb.
pub const SLIDER_THUMB_RADIUS: f64 = 10.0;
/// Radius of the state layer around the thumb.
pub const SLIDER_OVERLAY_RADIUS: f64 = 24.0;
/// Width of the track when the slider gets unbounded width, Flutter's
/// `_kSliderPreferredWidth`... in spirit: 144 plus the two insets.
pub const SLIDER_PREFERRED_WIDTH: f64 = 144.0 + 2.0 * SLIDER_TRACK_INSET;
/// Fraction of the range one arrow key moves a continuous slider (Flutter's
/// `_adjustmentUnit` off Apple platforms).
pub const SLIDER_KEY_STEP: f64 = 0.05;

/// Selects a value from a range by dragging or tapping the track, or with
/// the arrow keys when focused. Flutter's `Slider`.
#[derive(Clone)]
pub struct Slider {
    /// The value shown, in `min..=max`.
    pub value: f64,
    /// Lowest value.
    pub min: f64,
    /// Highest value.
    pub max: f64,
    /// Number of discrete steps; continuous when `None`.
    pub divisions: Option<u32>,
    /// Text in the value indicator shown while dragging.
    pub label: Option<String>,
    /// Called with every new value. `None` disables the slider.
    pub on_changed: Option<ValueCallback<f64>>,
    /// Called when an interaction starts, with the value then.
    pub on_change_start: Option<ValueCallback<f64>>,
    /// Called when an interaction ends, with the final value.
    pub on_change_end: Option<ValueCallback<f64>>,
    /// Active track and thumb color.
    pub active_color: Option<Color>,
    /// Inactive track color.
    pub inactive_color: Option<Color>,
    /// Focus node.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
}

impl std::fmt::Debug for Slider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slider")
            .field("value", &self.value)
            .field("min", &self.min)
            .field("max", &self.max)
            .field("divisions", &self.divisions)
            .field("enabled", &self.on_changed.is_some())
            .finish_non_exhaustive()
    }
}

impl Slider {
    /// A slider from 0 to 1 showing `value`.
    pub fn new(value: f64) -> Self {
        Self {
            value,
            min: 0.0,
            max: 1.0,
            divisions: None,
            label: None,
            on_changed: None,
            on_change_start: None,
            on_change_end: None,
            active_color: None,
            inactive_color: None,
            focus_node: None,
            autofocus: false,
        }
    }

    /// Sets the range.
    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    /// Makes the slider discrete with `divisions` steps.
    pub fn divisions(mut self, divisions: u32) -> Self {
        self.divisions = Some(divisions);
        self
    }

    /// Sets the value indicator label.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the change callback, enabling the slider.
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, f64) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets the start-of-interaction callback.
    pub fn on_change_start(mut self, f: impl Fn(&mut EventCx<'_>, f64) + 'static) -> Self {
        self.on_change_start = Some(Rc::new(f));
        self
    }

    /// Sets the end-of-interaction callback.
    pub fn on_change_end(mut self, f: impl Fn(&mut EventCx<'_>, f64) + 'static) -> Self {
        self.on_change_end = Some(Rc::new(f));
        self
    }

    /// Sets the active track and thumb color.
    pub fn active_color(mut self, color: Color) -> Self {
        self.active_color = Some(color);
        self
    }

    /// Sets the inactive track color.
    pub fn inactive_color(mut self, color: Color) -> Self {
        self.inactive_color = Some(color);
        self
    }

    /// Uses `node` for focus.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Requests focus when first built.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// `value` as a fraction of the range.
    pub fn fraction(&self) -> f64 {
        if self.max > self.min {
            ((self.value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Rounds a fraction to the nearest division.
    pub fn discretize(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self.divisions {
            Some(d) if d > 0 => (t * f64::from(d)).round() / f64::from(d),
            _ => t,
        }
    }

    /// The value at fraction `t` (after rounding to a division).
    pub fn value_at(&self, t: f64) -> f64 {
        self.min + self.discretize(t) * (self.max - self.min)
    }
}

/// The state of a [`Slider`].
#[derive(Debug, Default)]
pub struct SliderState {
    hovered: bool,
    focused: bool,
    dragging: bool,
    /// The undiscretized fraction under the drag.
    drag_fraction: f64,
}

impl SliderState {
    /// The hovered, focused and pressed (dragged) states.
    pub fn states(&self) -> WidgetStates {
        let mut s = WidgetStates::NONE;
        s = s.set(crate::WidgetState::Hovered, self.hovered);
        s = s.set(crate::WidgetState::Focused, self.focused);
        s.set(crate::WidgetState::Pressed, self.dragging)
    }

    /// Whether a drag or press is in progress.
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }
}

impl StatefulWidget for Slider {
    type State = SliderState;

    fn create_state(&self) -> SliderState {
        SliderState::default()
    }
}

/// The fraction under local x position `x` for a slider `width` wide.
fn fraction_at(x: f64, width: f64, rtl: bool) -> f64 {
    let track = (width - 2.0 * SLIDER_TRACK_INSET).max(1.0);
    let t = ((x - SLIDER_TRACK_INSET) / track).clamp(0.0, 1.0);
    if rtl { 1.0 - t } else { t }
}

impl State<Slider> for SliderState {
    #[allow(clippy::too_many_lines)]
    fn build(&mut self, widget: &Slider, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let slider_theme = &theme.slider_theme;
        let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        let enabled = widget.on_changed.is_some();
        let active = if enabled {
            widget
                .active_color
                .or(slider_theme.active_track_color)
                .unwrap_or(scheme.primary)
        } else {
            scheme.on_surface.scale_alpha(0.38)
        };
        let inactive = if enabled {
            widget
                .inactive_color
                .or(slider_theme.inactive_track_color)
                .unwrap_or(scheme.surface_container_highest)
        } else {
            scheme.on_surface.scale_alpha(0.12)
        };
        let thumb = if enabled {
            widget
                .active_color
                .or(slider_theme.thumb_color)
                .unwrap_or(scheme.primary)
        } else {
            crate::alpha_blend(scheme.on_surface.scale_alpha(0.38), scheme.surface)
        };
        let overlay_base = slider_theme.overlay_color.unwrap_or(active);
        let overlay = if !enabled {
            Color::TRANSPARENT
        } else if self.dragging {
            overlay_base.scale_alpha(0.1)
        } else if self.hovered {
            overlay_base.scale_alpha(0.08)
        } else if self.focused {
            overlay_base.scale_alpha(0.1)
        } else {
            Color::TRANSPARENT
        };
        let (active_tick, inactive_tick) = if enabled {
            (
                slider_theme
                    .active_tick_mark_color
                    .unwrap_or(scheme.on_primary.scale_alpha(0.38)),
                slider_theme
                    .inactive_tick_mark_color
                    .unwrap_or(scheme.on_surface_variant.scale_alpha(0.38)),
            )
        } else {
            (
                scheme.on_surface.scale_alpha(0.38),
                scheme.on_surface.scale_alpha(0.38),
            )
        };
        let fraction = widget.fraction();
        let painter = SliderPainter {
            fraction,
            rtl,
            divisions: widget.divisions,
            active_color: active,
            inactive_color: inactive,
            thumb_color: thumb,
            overlay_color: overlay,
            active_tick_color: active_tick,
            inactive_tick_color: inactive_tick,
            shadow_color: scheme.shadow,
        };
        let indicator = widget
            .label
            .clone()
            .filter(|_| self.dragging && enabled)
            .map(|label| {
                (
                    label,
                    theme
                        .text_theme
                        .label_medium
                        .clone()
                        .with_color(scheme.on_primary),
                    active,
                )
            });

        let handle = cx.handle::<Self>();
        let w = widget.clone();
        let layout = LayoutBuilder::new(move |_cx, constraints| {
            let width = if constraints.max_width.is_finite() {
                constraints.max_width
            } else {
                SLIDER_PREFERRED_WIDTH
            };
            let track_box = CustomPaint::new(painter.clone()).child(SizedBox::new(width, SLIDER_HEIGHT));
            let mut children = vec![track_box.into_widget()];
            if let Some((label, style, color)) = &indicator {
                let track = width - 2.0 * SLIDER_TRACK_INSET;
                let t = if rtl { 1.0 - fraction } else { fraction };
                let x = SLIDER_TRACK_INSET + track * t;
                let bubble = DecoratedBox::new(molt_paint::BoxDecoration {
                    color: Some(*color),
                    border_radius: Some(BorderRadius::circular(12.0)),
                    ..Default::default()
                })
                .child(
                    Padding::new(EdgeInsets::symmetric(8.0, 4.0))
                        .child(Text::new(label.clone()).style(style.clone())),
                );
                children.push(
                    Positioned::new(Align::new(molt_core::Alignment::BOTTOM_CENTER).child(bubble))
                        .left(x - 60.0)
                        .width(120.0)
                        .bottom(SLIDER_HEIGHT / 2.0 + SLIDER_THUMB_RADIUS + 4.0)
                        .into_widget(),
                );
            }
            let mut stack = Stack::new(children);
            stack.clip_behavior = Clip::None;
            if w.on_changed.is_none() {
                return stack.into_widget();
            }
            let start = {
                let w = w.clone();
                move |cx: &mut EventCx<'_>, x: f64| {
                    let t = fraction_at(x, width, rtl);
                    handle.set_state(cx, |s| {
                        s.dragging = true;
                        s.drag_fraction = t;
                    });
                    if let Some(f) = &w.on_change_start {
                        f(cx, w.value);
                    }
                    let value = w.value_at(t);
                    if let Some(f) = &w.on_changed
                        && value != w.value
                    {
                        f(cx, value);
                    }
                }
            };
            let end = {
                let w = w.clone();
                move |cx: &mut EventCx<'_>| {
                    let was = handle.read(cx, |s| (s.dragging, s.drag_fraction));
                    handle.set_state(cx, |s| s.dragging = false);
                    if let (Some(f), Some((true, t))) = (&w.on_change_end, was) {
                        f(cx, w.value_at(t));
                    }
                }
            };
            let tap_start = start.clone();
            let tap_end = end.clone();
            let drag_end = end;
            let update_w = w.clone();
            let detector = GestureDetector::new()
                .behavior(HitTestBehavior::Opaque)
                .on_tap_down(move |cx, d| tap_start(cx, d.local_position.dx))
                .on_tap_up(move |cx, _| tap_end(cx))
                .on_horizontal_drag_start(move |cx, d| {
                    let dragging = handle.read(cx, |s| s.dragging).unwrap_or(false);
                    if !dragging {
                        start(cx, d.local_position.dx);
                    }
                })
                .on_horizontal_drag_update(move |cx, d| {
                    let track = (width - 2.0 * SLIDER_TRACK_INSET).max(1.0);
                    let dx = d.primary_delta.unwrap_or(d.delta.dx) / track;
                    let dx = if rtl { -dx } else { dx };
                    let mut t = 0.0;
                    handle.set_state(cx, |s| {
                        s.drag_fraction = (s.drag_fraction + dx).clamp(0.0, 1.0);
                        t = s.drag_fraction;
                    });
                    let value = update_w.value_at(t);
                    if let Some(f) = &update_w.on_changed
                        && value != update_w.value
                    {
                        f(cx, value);
                    }
                })
                .on_horizontal_drag_end(move |cx, _| drag_end(cx))
                .child(stack);
            detector.into_widget()
        });

        let step = match widget.divisions {
            Some(d) if d > 0 => 1.0 / f64::from(d),
            _ => SLIDER_KEY_STEP,
        };
        let key_w = widget.clone();
        let mut focusable = FocusableActionDetector::new(layout)
            .enabled(enabled)
            .autofocus(widget.autofocus)
            .cursor(if enabled {
                MouseCursor::Click
            } else {
                MouseCursor::Defer
            })
            .on_show_hover_highlight(move |cx, on| {
                handle.set_state(cx, |s| s.hovered = on);
            })
            .on_focus_change(move |cx, on| {
                handle.set_state(cx, |s| s.focused = on);
            });
        if enabled {
            focusable = focusable.on::<DirectionalFocusIntent>(move |cx, intent| {
                let sign = match intent.direction {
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
                let t = key_w.fraction() + sign * step;
                let value = key_w.value_at(t);
                if let Some(f) = &key_w.on_changed
                    && value != key_w.value
                {
                    f(cx, value);
                }
            });
        }
        if let Some(node) = widget.focus_node {
            focusable = focusable.focus_node(node);
        }
        focusable.into_widget()
    }
}

/// Paints a slider. Flutter's `RenderSlider` paint with the Material 3
/// shapes: `RoundedRectSliderTrackShape`, `RoundSliderTickMarkShape`,
/// `RoundSliderThumbShape` and `RoundSliderOverlayShape`.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderPainter {
    /// The value as a fraction of the range.
    pub fraction: f64,
    /// Whether the minimum is on the right.
    pub rtl: bool,
    /// Number of divisions, for tick marks.
    pub divisions: Option<u32>,
    /// Active track color.
    pub active_color: Color,
    /// Inactive track color.
    pub inactive_color: Color,
    /// Thumb color.
    pub thumb_color: Color,
    /// State layer around the thumb.
    pub overlay_color: Color,
    /// Tick marks on the active track.
    pub active_tick_color: Color,
    /// Tick marks on the inactive track.
    pub inactive_tick_color: Color,
    /// Thumb shadow color.
    pub shadow_color: Color,
}

impl SliderPainter {
    /// The thumb center in a box of `size`.
    pub fn thumb_center(&self, size: Size) -> Offset {
        let track = size.width - 2.0 * SLIDER_TRACK_INSET;
        let t = if self.rtl {
            1.0 - self.fraction
        } else {
            self.fraction
        };
        Offset::new(SLIDER_TRACK_INSET + track * t, size.height / 2.0)
    }
}

impl CustomPainter for SliderPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let cy = size.height / 2.0;
        let left = SLIDER_TRACK_INSET;
        let right = size.width - SLIDER_TRACK_INSET;
        let thumb = self.thumb_center(size);
        let h = SLIDER_TRACK_HEIGHT;
        let ah = h + SLIDER_ACTIVE_TRACK_EXTRA;
        let (active_rect, inactive_rect) = if self.rtl {
            (
                Rect::from_ltrb(thumb.dx, cy - ah / 2.0, right, cy + ah / 2.0),
                Rect::from_ltrb(left, cy - h / 2.0, thumb.dx, cy + h / 2.0),
            )
        } else {
            (
                Rect::from_ltrb(left, cy - ah / 2.0, thumb.dx, cy + ah / 2.0),
                Rect::from_ltrb(thumb.dx, cy - h / 2.0, right, cy + h / 2.0),
            )
        };
        // Rounded on the outer ends only, like RoundedRectSliderTrackShape.
        let outer = Radius::circular(ah / 2.0);
        let inner_r = Radius::circular(h / 2.0);
        let (active_shape, inactive_shape) = if self.rtl {
            (
                RRect::from_rect_and_corners(active_rect, Radius::ZERO, outer, outer, Radius::ZERO),
                RRect::from_rect_and_corners(inactive_rect, inner_r, Radius::ZERO, Radius::ZERO, inner_r),
            )
        } else {
            (
                RRect::from_rect_and_corners(active_rect, outer, Radius::ZERO, Radius::ZERO, outer),
                RRect::from_rect_and_corners(inactive_rect, Radius::ZERO, inner_r, inner_r, Radius::ZERO),
            )
        };
        if inactive_rect.width() > 0.0 {
            canvas.draw_rrect(inactive_shape, &Paint::fill(self.inactive_color));
        }
        if active_rect.width() > 0.0 {
            canvas.draw_rrect(active_shape, &Paint::fill(self.active_color));
        }
        if let Some(d) = self.divisions.filter(|&d| d > 0) {
            // Ticks inside the track, inset by the track's end radius.
            let pad = h / 2.0;
            let span = right - left - 2.0 * pad;
            for i in 0..=d {
                let x = left + pad + span * f64::from(i) / f64::from(d);
                let is_active = if self.rtl { x >= thumb.dx } else { x <= thumb.dx };
                let color = if is_active {
                    self.active_tick_color
                } else {
                    self.inactive_tick_color
                };
                canvas.draw_circle(Offset::new(x, cy), h / 4.0, &Paint::fill(color));
            }
        }
        if self.overlay_color.a > 0.0 {
            canvas.draw_circle(thumb, SLIDER_OVERLAY_RADIUS, &Paint::fill(self.overlay_color));
        }
        let thumb_rect = Rect::from_center(thumb, 2.0 * SLIDER_THUMB_RADIUS, 2.0 * SLIDER_THUMB_RADIUS);
        crate::material::paint_shape_shadow(
            canvas,
            crate::MaterialShape::Circle,
            thumb_rect,
            self.shadow_color,
            1.0,
        );
        canvas.draw_circle(thumb, SLIDER_THUMB_RADIUS, &Paint::fill(self.thumb_color));
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}
