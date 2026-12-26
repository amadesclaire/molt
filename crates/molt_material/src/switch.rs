//! Flutter's `Switch`, with Material 3 defaults.

use std::rc::Rc;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{Color, Offset, RRect, Radius, Rect, Size};
use molt_paint::{Canvas, Paint};
use molt_widgets::{
    BuildCx, Callback, CustomPainter, EventCx, FocusHandle, IntoWidget, State, StatefulWidget, ValueCallback,
    Widget,
};

use crate::button_style::MaterialTapTargetSize;
use crate::state::{WidgetState, WidgetStateProperty, WidgetStates};
use crate::theme::Theme;
use crate::toggleable::{
    RADIAL_REACTION_RADIUS, TOGGLE_DURATION, ToggleShell, animate_toward, control_states, store_states,
    themed_overlay, tick,
};

/// Width of the track.
pub const SWITCH_TRACK_WIDTH: f64 = 52.0;
/// Height of the track.
pub const SWITCH_TRACK_HEIGHT: f64 = 32.0;
/// Width of the control: the track plus room for the state layer.
pub const SWITCH_WIDTH: f64 = SWITCH_TRACK_WIDTH - SWITCH_TRACK_HEIGHT + 2.0 * RADIAL_REACTION_RADIUS;
/// Thumb radius when off.
pub const SWITCH_THUMB_RADIUS_OFF: f64 = 8.0;
/// Thumb radius when on.
pub const SWITCH_THUMB_RADIUS_ON: f64 = 12.0;
/// Thumb radius while pressed.
pub const SWITCH_THUMB_RADIUS_PRESSED: f64 = 14.0;
const OUTLINE_WIDTH: f64 = 2.0;

/// An on/off switch. Flutter's `Switch` (Material 3).
///
/// The control is 60 x 40 with a 52 x 32 track, inside a 60 x 48 touch
/// target unless the tap target size is shrink-wrapped.
#[derive(Clone)]
pub struct Switch {
    /// On or off.
    pub value: bool,
    /// Called with the new value. `None` disables the switch.
    pub on_changed: Option<ValueCallback<bool>>,
    /// Thumb color, by state.
    pub thumb_color: Option<WidgetStateProperty<Color>>,
    /// Track color, by state.
    pub track_color: Option<WidgetStateProperty<Color>>,
    /// Touch target size; the theme's when unset.
    pub tap_target_size: Option<MaterialTapTargetSize>,
    /// Focus node.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
}

impl std::fmt::Debug for Switch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Switch")
            .field("value", &self.value)
            .field("enabled", &self.on_changed.is_some())
            .finish_non_exhaustive()
    }
}

impl Switch {
    /// A switch showing `value`.
    pub fn new(value: bool) -> Self {
        Self {
            value,
            on_changed: None,
            thumb_color: None,
            track_color: None,
            tap_target_size: None,
            focus_node: None,
            autofocus: false,
        }
    }

    /// Sets the change callback, enabling the switch.
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Sets the thumb colors.
    pub fn thumb_color(mut self, color: WidgetStateProperty<Color>) -> Self {
        self.thumb_color = Some(color);
        self
    }

    /// Sets the track colors.
    pub fn track_color(mut self, color: WidgetStateProperty<Color>) -> Self {
        self.track_color = Some(color);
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
}

/// The state of a [`Switch`].
#[derive(Debug)]
pub struct SwitchState {
    states: WidgetStates,
    position: AnimationController,
}

impl SwitchState {
    /// The hovered, focused and pressed states.
    pub fn states(&self) -> WidgetStates {
        self.states
    }

    /// The thumb animation, 0 off to 1 on.
    pub fn position(&self) -> f64 {
        self.position.value()
    }
}

impl StatefulWidget for Switch {
    type State = SwitchState;

    fn create_state(&self) -> SwitchState {
        SwitchState {
            states: WidgetStates::NONE,
            position: AnimationController::new(TOGGLE_DURATION).with_value(if self.value {
                1.0
            } else {
                0.0
            }),
        }
    }
}

/// The Material 3 switch colors for `states`: thumb, track, track outline.
fn default_colors(scheme: &crate::ColorScheme, s: WidgetStates) -> (Color, Color, Color) {
    if s.is_disabled() {
        if s.is_selected() {
            (
                scheme.surface,
                scheme.on_surface.scale_alpha(0.12),
                Color::TRANSPARENT,
            )
        } else {
            (
                scheme.on_surface.scale_alpha(0.38),
                scheme.surface_container_highest.scale_alpha(0.12),
                scheme.on_surface.scale_alpha(0.12),
            )
        }
    } else if s.is_selected() {
        let thumb = if s.is_pressed() || s.is_hovered() || s.is_focused() {
            scheme.primary_container
        } else {
            scheme.on_primary
        };
        (thumb, scheme.primary, Color::TRANSPARENT)
    } else {
        let thumb = if s.is_pressed() || s.is_hovered() || s.is_focused() {
            scheme.on_surface_variant
        } else {
            scheme.outline
        };
        (thumb, scheme.surface_container_highest, scheme.outline)
    }
}

impl State<Switch> for SwitchState {
    fn did_update_widget_with_cx(&mut self, old: &Switch, new: &Switch, cx: &mut BuildCx<'_>) {
        if old.value != new.value {
            animate_toward(&mut self.position, new.value, cx);
        }
    }

    fn on_tick(&mut self, _widget: &Switch, cx: &mut BuildCx<'_>, elapsed: std::time::Duration) {
        tick(&mut self.position, cx, elapsed);
    }

    fn build(&mut self, widget: &Switch, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let enabled = widget.on_changed.is_some();
        let states = control_states(self.states, enabled, widget.value);
        let switch_theme = &theme.switch_theme;
        let colors_for = |s: WidgetStates| {
            let (thumb, track, outline) = default_colors(scheme, s);
            let pick = |own: Option<&WidgetStateProperty<Color>>,
                        themed: Option<&WidgetStateProperty<Color>>,
                        d| { own.or(themed).map_or(d, |p| p.resolve(s)) };
            (
                pick(
                    widget.thumb_color.as_ref(),
                    switch_theme.thumb_color.as_ref(),
                    thumb,
                ),
                pick(
                    widget.track_color.as_ref(),
                    switch_theme.track_color.as_ref(),
                    track,
                ),
                pick(None, switch_theme.track_outline_color.as_ref(), outline),
            )
        };
        let on = colors_for(states.with(WidgetState::Selected));
        let off = colors_for(states.without(WidgetState::Selected));
        let selected = widget.value;
        let overlay = themed_overlay(
            switch_theme.overlay_color.as_ref(),
            selected,
            scheme.primary,
            scheme.on_surface,
        );
        let painter = SwitchPainter {
            t: self.position.value(),
            pressed: states.is_pressed(),
            on_colors: on,
            off_colors: off,
            reaction_color: overlay.resolve(states),
        };
        let on_tap = widget.on_changed.clone().map(|f| {
            let next = !widget.value;
            Rc::new(move |cx: &mut EventCx<'_>| f(cx, next)) as Callback
        });
        let tap_target = widget.tap_target_size.unwrap_or(theme.material_tap_target_size);
        let target = Size::new(SWITCH_WIDTH, tap_target.min_size().height);
        ToggleShell {
            size: Size::new(SWITCH_WIDTH, 2.0 * RADIAL_REACTION_RADIUS),
            tap_target: target,
            ink_shape: None,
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

/// Paints a switch at animation position `t`. Flutter's `_SwitchPainter`
/// (Material 3).
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchPainter {
    /// The animation, 0 off to 1 on.
    pub t: f64,
    /// Whether the thumb is pressed (and grows).
    pub pressed: bool,
    /// Thumb, track and outline colors when on.
    pub on_colors: (Color, Color, Color),
    /// Thumb, track and outline colors when off.
    pub off_colors: (Color, Color, Color),
    /// The state layer around the thumb.
    pub reaction_color: Color,
}

impl SwitchPainter {
    /// The track rectangle in a box of `size`.
    pub fn track_rect(size: Size) -> Rect {
        Rect::from_center(size.center(), SWITCH_TRACK_WIDTH, SWITCH_TRACK_HEIGHT)
    }

    /// The thumb center at position `t` in a box of `size`.
    pub fn thumb_center(size: Size, t: f64) -> Offset {
        let track = Self::track_rect(size);
        let half = SWITCH_TRACK_HEIGHT / 2.0;
        let x = track.left + half + (track.width() - 2.0 * half) * t;
        Offset::new(x, track.center().dy)
    }
}

impl CustomPainter for SwitchPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let t = curves::EASE_IN_OUT.transform(self.t);
        #[allow(clippy::cast_possible_truncation)]
        let mix = |a: Color, b: Color| Color::lerp(a, b, t as f32);
        let thumb_color = mix(self.off_colors.0, self.on_colors.0);
        let track_color = mix(self.off_colors.1, self.on_colors.1);
        let outline_color = mix(self.off_colors.2, self.on_colors.2);

        let track = Self::track_rect(size);
        let rrect = RRect::from_rect_and_radius(track, Radius::circular(SWITCH_TRACK_HEIGHT / 2.0));
        canvas.draw_rrect(rrect, &Paint::fill(track_color));
        if outline_color.a > 0.0 {
            let inner = track.deflate(OUTLINE_WIDTH / 2.0);
            let radius = Radius::circular(inner.height() / 2.0);
            canvas.draw_rrect(
                RRect::from_rect_and_radius(inner, radius),
                &Paint::stroke(outline_color, OUTLINE_WIDTH),
            );
        }

        let center = Self::thumb_center(size, t);
        if self.reaction_color.a > 0.0 {
            canvas.draw_circle(center, RADIAL_REACTION_RADIUS, &Paint::fill(self.reaction_color));
        }
        let radius = if self.pressed {
            SWITCH_THUMB_RADIUS_PRESSED
        } else {
            SWITCH_THUMB_RADIUS_OFF + (SWITCH_THUMB_RADIUS_ON - SWITCH_THUMB_RADIUS_OFF) * t
        };
        canvas.draw_circle(center, radius, &Paint::fill(thumb_color));
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}
