//! Flutter's `Radio`, with Material 3 defaults.

use std::rc::Rc;

use molt_animation::AnimationController;
use molt_core::{Color, Offset, Size};
use molt_paint::{Canvas, Paint};
use molt_widgets::{
    BuildCx, Callback, CustomPainter, EventCx, FocusHandle, IntoWidget, State, StatefulWidget, ValueCallback, Widget,
};

use crate::button_style::MaterialTapTargetSize;
use crate::shape::MaterialShape;
use crate::state::{WidgetState, WidgetStateProperty, WidgetStates};
use crate::theme::Theme;
use crate::toggleable::{
    TOGGLE_DURATION, ToggleShell, animate_toward, control_states, store_states, tick, toggle_overlay,
};

/// Radius of the ring, Flutter's `_kOuterRadius`.
pub const RADIO_OUTER_RADIUS: f64 = 8.0;
/// Radius of the selected dot, Flutter's `_kInnerRadius`.
pub const RADIO_INNER_RADIUS: f64 = 4.5;
const STROKE_WIDTH: f64 = 2.0;

/// One button of a group of mutually exclusive choices: selected when
/// `group_value` equals `value`. Tapping calls `on_changed` with `value`
/// (or `None` when `toggleable` and already selected). Flutter's
/// `Radio<T>`.
#[derive(Clone)]
pub struct Radio<T> {
    /// The value this button stands for.
    pub value: T,
    /// The value selected in the group.
    pub group_value: Option<T>,
    /// Called with the newly selected value. `None` disables the button.
    pub on_changed: Option<ValueCallback<Option<T>>>,
    /// Whether tapping the selected button clears the group.
    pub toggleable: bool,
    /// Ring and dot color, by state.
    pub fill_color: Option<WidgetStateProperty<Color>>,
    /// Touch target size; the theme's when unset.
    pub tap_target_size: Option<MaterialTapTargetSize>,
    /// Focus node.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
}

impl<T: std::fmt::Debug> std::fmt::Debug for Radio<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Radio")
            .field("value", &self.value)
            .field("group_value", &self.group_value)
            .field("enabled", &self.on_changed.is_some())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> Radio<T> {
    /// A radio button for `value` in a group showing `group_value`.
    pub fn new(value: T, group_value: Option<T>) -> Self {
        Self {
            value,
            group_value,
            on_changed: None,
            toggleable: false,
            fill_color: None,
            tap_target_size: None,
            focus_node: None,
            autofocus: false,
        }
    }

    /// Sets the change callback, enabling the button.
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, Option<T>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Lets a tap on the selected button clear the group.
    pub fn toggleable(mut self, toggleable: bool) -> Self {
        self.toggleable = toggleable;
        self
    }

    /// Sets the selected color for every state.
    pub fn active_color(mut self, color: Color) -> Self {
        self.fill_color = Some(WidgetStateProperty::resolve_with(move |s: WidgetStates| {
            if s.is_selected() { color } else { Color::TRANSPARENT }
        }));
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

    /// Whether this button is selected.
    pub fn selected(&self) -> bool {
        self.group_value.as_ref() == Some(&self.value)
    }
}

/// The state of a [`Radio`].
#[derive(Debug)]
pub struct RadioState {
    states: WidgetStates,
    position: AnimationController,
}

impl RadioState {
    /// The hovered, focused and pressed states.
    pub fn states(&self) -> WidgetStates {
        self.states
    }

    /// The selection animation, 0 unselected to 1 selected.
    pub fn position(&self) -> f64 {
        self.position.value()
    }
}

impl<T: Clone + PartialEq + 'static> StatefulWidget for Radio<T> {
    type State = RadioState;

    fn create_state(&self) -> RadioState {
        RadioState {
            states: WidgetStates::NONE,
            position: AnimationController::new(TOGGLE_DURATION).with_value(if self.selected() { 1.0 } else { 0.0 }),
        }
    }
}

impl<T: Clone + PartialEq + 'static> State<Radio<T>> for RadioState {
    fn did_update_widget_with_cx(&mut self, old: &Radio<T>, new: &Radio<T>, cx: &mut BuildCx<'_>) {
        if old.selected() != new.selected() {
            animate_toward(&mut self.position, new.selected(), cx);
        }
    }

    fn on_tick(&mut self, _widget: &Radio<T>, cx: &mut BuildCx<'_>, elapsed: std::time::Duration) {
        tick(&mut self.position, cx, elapsed);
    }

    fn build(&mut self, widget: &Radio<T>, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let enabled = widget.on_changed.is_some();
        let selected = widget.selected();
        let states = control_states(self.states, enabled, selected);
        let fill = widget.fill_color.clone().or_else(|| theme.radio_theme.fill_color.clone());
        let default_color = |s: WidgetStates| {
            if s.is_disabled() {
                scheme.on_surface.scale_alpha(0.38)
            } else if s.is_selected() {
                scheme.primary
            } else {
                scheme.on_surface_variant
            }
        };
        let resolve = |s: WidgetStates| {
            fill.as_ref()
                .map(|p| p.resolve(s))
                .filter(|c| c.a > 0.0)
                .unwrap_or_else(|| default_color(s))
        };
        let active = resolve(states.with(WidgetState::Selected));
        let inactive = resolve(states.without(WidgetState::Selected));
        let overlay = theme
            .radio_theme
            .overlay_color
            .clone()
            .map(|p| {
                WidgetStateProperty::resolve_with(move |s: WidgetStates| p.resolve(s.set(WidgetState::Selected, selected)))
            })
            .unwrap_or_else(|| toggle_overlay(selected, scheme.primary, scheme.on_surface));

        let on_tap = widget.on_changed.clone().map(|f| {
            let next = if selected && widget.toggleable {
                None
            } else {
                Some(widget.value.clone())
            };
            Rc::new(move |cx: &mut EventCx<'_>| f(cx, next.clone())) as Callback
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
            painter: RadioPainter {
                t: self.position.value(),
                active_color: active,
                inactive_color: inactive,
            },
        }
        .build()
        .into_widget()
    }
}

/// Paints a radio button at animation position `t`. Flutter's
/// `_RadioPainter`.
#[derive(Clone, Debug, PartialEq)]
pub struct RadioPainter {
    /// The animation, 0 unselected to 1 selected.
    pub t: f64,
    /// Color when selected.
    pub active_color: Color,
    /// Color when unselected.
    pub inactive_color: Color,
}

impl CustomPainter for RadioPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let center = size.center();
        #[allow(clippy::cast_possible_truncation)]
        let color = Color::lerp(self.inactive_color, self.active_color, self.t as f32);
        canvas.draw_circle(center, RADIO_OUTER_RADIUS, &Paint::stroke(color, STROKE_WIDTH));
        if self.t > 0.0 {
            canvas.draw_circle(center, RADIO_INNER_RADIUS * self.t, &Paint::fill(color));
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}
