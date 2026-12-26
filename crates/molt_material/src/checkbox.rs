//! Flutter's `Checkbox`, with Material 3 defaults.

use std::rc::Rc;

use molt_animation::AnimationController;
use molt_core::{Color, Offset, RRect, Radius, Rect, Size};
use molt_paint::{Canvas, Paint, Path};
use molt_widgets::{
    BuildCx, CustomPainter, EventCx, FocusHandle, IntoWidget, State, StatefulWidget, ValueCallback, Widget,
};

use crate::button_style::MaterialTapTargetSize;
use crate::shape::MaterialShape;
use crate::state::{WidgetState, WidgetStateProperty, WidgetStates};
use crate::theme::Theme;
use crate::toggleable::{
    TOGGLE_DURATION, ToggleShell, animate_toward, control_states, store_states, themed_overlay, tick,
};

/// Side of the checkbox square, Flutter's `Checkbox.width`.
pub const CHECKBOX_SIZE: f64 = 18.0;
const STROKE_WIDTH: f64 = 2.0;
const CORNER_RADIUS: f64 = 2.0;

/// A checkbox. With `tristate` the value cycles `false`, `true`, `None`.
/// Flutter's `Checkbox`.
///
/// The control is 40 x 40 (the 18 x 18 box in the middle) inside a 48 x 48
/// touch target unless the tap target size is shrink-wrapped.
#[derive(Clone)]
pub struct Checkbox {
    /// Checked (`Some(true)`), unchecked (`Some(false)`) or mixed (`None`,
    /// only with `tristate`).
    pub value: Option<bool>,
    /// Whether `None` is a value of the cycle.
    pub tristate: bool,
    /// Called with the next value. `None` disables the checkbox.
    pub on_changed: Option<ValueCallback<Option<bool>>>,
    /// Fill of the box when checked, by state.
    pub fill_color: Option<WidgetStateProperty<Color>>,
    /// Color of the check mark.
    pub check_color: Option<Color>,
    /// Touch target size; the theme's when unset.
    pub tap_target_size: Option<MaterialTapTargetSize>,
    /// Focus node.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
}

impl std::fmt::Debug for Checkbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checkbox")
            .field("value", &self.value)
            .field("tristate", &self.tristate)
            .field("enabled", &self.on_changed.is_some())
            .finish_non_exhaustive()
    }
}

impl Checkbox {
    /// A two-state checkbox showing `value`.
    pub fn new(value: bool) -> Self {
        Self {
            value: Some(value),
            tristate: false,
            on_changed: None,
            fill_color: None,
            check_color: None,
            tap_target_size: None,
            focus_node: None,
            autofocus: false,
        }
    }

    /// A tristate checkbox showing `value`.
    pub fn tristate(value: Option<bool>) -> Self {
        Self {
            value,
            tristate: true,
            ..Self::new(false)
        }
    }

    /// Sets the change callback, enabling the checkbox.
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, Option<bool>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets the checked fill color for every state.
    pub fn active_color(mut self, color: Color) -> Self {
        self.fill_color = Some(WidgetStateProperty::all(color));
        self
    }

    /// Sets the check mark color.
    pub fn check_color(mut self, color: Color) -> Self {
        self.check_color = Some(color);
        self
    }

    /// Sets the touch target size.
    pub fn tap_target_size(mut self, size: MaterialTapTargetSize) -> Self {
        self.tap_target_size = Some(size);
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

    /// The value after a tap.
    pub fn next_value(&self) -> Option<bool> {
        match self.value {
            Some(false) => Some(true),
            Some(true) if self.tristate => None,
            Some(true) | None => Some(false),
        }
    }
}

/// The state of a [`Checkbox`].
#[derive(Debug)]
pub struct CheckboxState {
    states: WidgetStates,
    position: AnimationController,
    /// The value before the current animation.
    old_value: Option<bool>,
}

impl CheckboxState {
    /// The hovered, focused and pressed states.
    pub fn states(&self) -> WidgetStates {
        self.states
    }

    /// The check animation, 0 unchecked to 1 checked or mixed.
    pub fn position(&self) -> f64 {
        self.position.value()
    }
}

impl StatefulWidget for Checkbox {
    type State = CheckboxState;

    fn create_state(&self) -> CheckboxState {
        let on = self.value != Some(false);
        CheckboxState {
            states: WidgetStates::NONE,
            position: AnimationController::new(TOGGLE_DURATION).with_value(if on { 1.0 } else { 0.0 }),
            old_value: self.value,
        }
    }
}

impl State<Checkbox> for CheckboxState {
    fn did_update_widget_with_cx(&mut self, old: &Checkbox, new: &Checkbox, cx: &mut BuildCx<'_>) {
        if old.value != new.value {
            self.old_value = old.value;
            if new.value.is_none() || old.value.is_none() {
                // Between checked and mixed: replay the mark.
                if old.value == Some(true) || new.value == Some(true) {
                    self.position.forward(Some(0.5));
                    cx.start_ticker();
                    return;
                }
            }
            animate_toward(&mut self.position, new.value != Some(false), cx);
        }
    }

    fn on_tick(&mut self, _widget: &Checkbox, cx: &mut BuildCx<'_>, elapsed: std::time::Duration) {
        tick(&mut self.position, cx, elapsed);
    }

    fn build(&mut self, widget: &Checkbox, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let enabled = widget.on_changed.is_some();
        let selected = widget.value != Some(false);
        let states = control_states(self.states, enabled, selected);

        let default_fill = {
            let primary = scheme.primary;
            let on_surface = scheme.on_surface;
            WidgetStateProperty::resolve_with(move |s: WidgetStates| {
                if s.is_disabled() {
                    if s.is_selected() {
                        on_surface.scale_alpha(0.38)
                    } else {
                        Color::TRANSPARENT
                    }
                } else if s.is_selected() {
                    primary
                } else {
                    Color::TRANSPARENT
                }
            })
        };
        let fill = widget
            .fill_color
            .clone()
            .or_else(|| theme.checkbox_theme.fill_color.clone())
            .unwrap_or(default_fill);
        let active = fill.resolve(states.with(WidgetState::Selected));
        let border = if states.is_disabled() {
            scheme.on_surface.scale_alpha(0.38)
        } else {
            scheme.on_surface_variant
        };
        let check = widget
            .check_color
            .or_else(|| {
                theme
                    .checkbox_theme
                    .check_color
                    .as_ref()
                    .map(|p| p.resolve(states.with(WidgetState::Selected)))
            })
            .unwrap_or(if states.is_disabled() {
                scheme.surface
            } else {
                scheme.on_primary
            });
        let overlay = themed_overlay(
            theme.checkbox_theme.overlay_color.as_ref(),
            selected,
            scheme.primary,
            scheme.on_surface,
        );

        let painter = CheckboxPainter {
            value: widget.value,
            old_value: self.old_value,
            t: self.position.value(),
            active_color: active,
            border_color: border,
            check_color: check,
        };
        let on_tap = widget.on_changed.clone().map(|f| {
            let next = widget.next_value();
            Rc::new(move |cx: &mut EventCx<'_>| f(cx, next)) as molt_widgets::Callback
        });
        let tap_target = widget.tap_target_size.unwrap_or(theme.material_tap_target_size);
        ToggleShell {
            size: Size::new(40.0, 40.0),
            tap_target: tap_target.min_size(),
            ink_shape: Some(MaterialShape::Circle),
            overlay,
            on_tap,
            focus_node: widget.focus_node,
            autofocus: widget.autofocus,
            on_states_changed: store_states(cx.handle::<Self>(), |s: &mut Self, st| s.states = st),
            painter,
        }
        .build()
        .into_widget()
    }
}

/// Paints a checkbox at animation position `t`. Flutter's
/// `_CheckboxPainter`.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckboxPainter {
    /// The value shown.
    pub value: Option<bool>,
    /// The value animated from.
    pub old_value: Option<bool>,
    /// The animation, 0 unchecked to 1 checked or mixed.
    pub t: f64,
    /// Fill when checked.
    pub active_color: Color,
    /// Border when unchecked.
    pub border_color: Color,
    /// The check mark.
    pub check_color: Color,
}

impl CheckboxPainter {
    /// The box at `t`: it shrinks by a stroke width halfway through.
    fn outer_rect_at(origin: Offset, t: f64) -> RRect {
        let inset = 1.0 - (t - 0.5).abs() * 2.0;
        let size = CHECKBOX_SIZE - inset * STROKE_WIDTH;
        let rect = Rect::from_ltwh(origin.dx + inset, origin.dy + inset, size, size);
        RRect::from_rect_and_radius(rect, Radius::circular(CORNER_RADIUS))
    }

    fn color_at(&self, t: f64) -> Color {
        if t >= 0.25 {
            self.active_color
        } else {
            #[allow(clippy::cast_possible_truncation)]
            Color::lerp(self.border_color, self.active_color, (t * 4.0) as f32)
        }
    }

    /// The check mark drawn up to `t`.
    fn draw_check(canvas: &mut Canvas, origin: Offset, t: f64, paint: &Paint) {
        let at = |x: f64, y: f64| Offset::new(origin.dx + CHECKBOX_SIZE * x, origin.dy + CHECKBOX_SIZE * y);
        let start = at(0.15, 0.45);
        let mid = at(0.4, 0.7);
        let end = at(0.85, 0.25);
        let mut path = Path::new();
        path.move_to(start);
        if t < 0.5 {
            path.line_to(Offset::lerp(start, mid, t * 2.0));
        } else {
            path.line_to(mid);
            path.line_to(Offset::lerp(mid, end, (t - 0.5) * 2.0));
        }
        canvas.draw_path(&path, paint);
    }

    /// The dash of the mixed state drawn up to `t`, growing from the middle.
    fn draw_dash(canvas: &mut Canvas, origin: Offset, t: f64, paint: &Paint) {
        let at = |x: f64| Offset::new(origin.dx + CHECKBOX_SIZE * x, origin.dy + CHECKBOX_SIZE * 0.5);
        let mid = at(0.5);
        canvas.draw_line(
            Offset::lerp(mid, at(0.2), t),
            Offset::lerp(mid, at(0.8), t),
            paint,
        );
    }
}

impl CustomPainter for CheckboxPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let origin = Offset::new(
            (size.width - CHECKBOX_SIZE) / 2.0,
            (size.height - CHECKBOX_SIZE) / 2.0,
        );
        let mark = Paint::stroke(self.check_color, STROKE_WIDTH);
        let t = self.t;
        if t <= 0.5 {
            // The border, turning toward the fill color.
            let outer = Self::outer_rect_at(origin, t);
            let color = self.color_at(t);
            let inner = RRect::from_rect_and_radius(
                outer.rect.deflate(STROKE_WIDTH / 2.0),
                Radius::circular(CORNER_RADIUS - STROKE_WIDTH / 2.0),
            );
            if color.a > 0.0 {
                canvas.draw_rrect(inner, &Paint::stroke(color, STROKE_WIDTH));
            }
        } else {
            let outer = Self::outer_rect_at(origin, t);
            canvas.draw_rrect(outer, &Paint::fill(self.color_at(t)));
            let t_shrink = (t - 0.5) * 2.0;
            let mixed = self.value.is_none() || (self.value == Some(false) && self.old_value.is_none());
            if mixed {
                Self::draw_dash(canvas, origin, t_shrink, &mark);
            } else {
                Self::draw_check(canvas, origin, t_shrink, &mark);
            }
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}
