//! What the selection controls share: Flutter's `ToggleableStateMixin`.
//!
//! A control is a fixed-size painted box inside touch target padding, with
//! an [`InkWell`] for taps, keyboard activation, focus and hover. The
//! interactive states are mirrored into the control's own state so its
//! painter can use them.

use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, TickResult};
use molt_core::{Color, Size};
use molt_widgets::{
    BuildCx, Callback, CustomPaint, CustomPainter, FocusHandle, IntoWidget, SizedBox, StateHandle,
    ValueCallback, Widget,
};

use crate::ink::InkWell;
use crate::input_padding::InputPadding;
use crate::shape::MaterialShape;
use crate::state::{WidgetState, WidgetStateProperty, WidgetStates};

/// How long a selection control animates a change of value, the
/// `toggleDuration` of Flutter's `ToggleableStateMixin`.
pub const TOGGLE_DURATION: Duration = Duration::from_millis(200);

/// The radius of the circular state layer of a selection control, Flutter's
/// `kRadialReactionRadius`.
pub const RADIAL_REACTION_RADIUS: f64 = 20.0;

/// The pieces of a selection control.
pub(crate) struct ToggleShell<P: CustomPainter> {
    /// Size of the painted box.
    pub size: Size,
    /// Size of the touch target around it.
    pub tap_target: Size,
    /// Shape of the ink state layer; `None` draws no ink (the painter
    /// draws its own state layer).
    pub ink_shape: Option<MaterialShape>,
    /// The state layer colors, resolved for the control's selection.
    pub overlay: WidgetStateProperty<Color>,
    /// Called on a tap or activation. `None` disables the control.
    pub on_tap: Option<Callback>,
    /// Focus node.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
    /// Receives the interactive states.
    pub on_states_changed: ValueCallback<WidgetStates>,
    /// Paints the control.
    pub painter: P,
}

impl<P: CustomPainter> ToggleShell<P> {
    pub(crate) fn build(self) -> Widget {
        let paint = CustomPaint::new(self.painter).child(SizedBox::new(self.size.width, self.size.height));
        let mut ink = InkWell::new()
            .shape(self.ink_shape.unwrap_or(MaterialShape::Rectangle))
            .child(paint);
        ink.overlay_color = Some(if self.ink_shape.is_some() {
            self.overlay
        } else {
            WidgetStateProperty::all(Color::TRANSPARENT)
        });
        ink.radius = Some(RADIAL_REACTION_RADIUS);
        ink.on_tap = self.on_tap;
        ink.focus_node = self.focus_node;
        ink.autofocus = self.autofocus;
        ink.on_states_changed = Some(self.on_states_changed);
        InputPadding::new(self.tap_target, ink).into_widget()
    }
}

/// A state callback that stores the states through `handle` with `store`.
pub(crate) fn store_states<S: 'static>(
    handle: StateHandle<S>,
    store: impl Fn(&mut S, WidgetStates) + 'static,
) -> ValueCallback<WidgetStates> {
    Rc::new(move |cx, states| {
        handle.set_state(cx, |s| store(s, states));
    })
}

/// The common states of a control: the stored interactive states plus
/// disabled and selected.
pub(crate) fn control_states(stored: WidgetStates, enabled: bool, selected: bool) -> WidgetStates {
    let states = stored.set(WidgetState::Selected, selected);
    if enabled {
        states
    } else {
        states
            .with(WidgetState::Disabled)
            .without(WidgetState::Hovered)
            .without(WidgetState::Pressed)
            .without(WidgetState::Focused)
    }
}

/// Animates `controller` toward `selected` and starts the ticker.
pub(crate) fn animate_toward(controller: &mut AnimationController, selected: bool, cx: &mut BuildCx<'_>) {
    if selected {
        controller.forward(None);
    } else {
        controller.reverse(None);
    }
    cx.start_ticker();
}

/// One tick of a control animation.
pub(crate) fn tick(controller: &mut AnimationController, cx: &mut BuildCx<'_>, elapsed: Duration) {
    let TickResult {
        changed, animating, ..
    } = controller.tick(elapsed);
    if changed {
        cx.mark_needs_build();
    }
    if !animating {
        cx.stop_ticker();
    }
}

/// The selection-dependent Material 3 state layer of checkboxes, radios and
/// switches: `selected_color` (hover and focus while selected, press while
/// unselected) and `other_color` for the rest.
pub(crate) fn toggle_overlay(
    selected: bool,
    primary: Color,
    on_surface: Color,
) -> WidgetStateProperty<Color> {
    WidgetStateProperty::resolve_with(move |s: WidgetStates| {
        if s.is_pressed() {
            if selected {
                on_surface.scale_alpha(0.1)
            } else {
                primary.scale_alpha(0.1)
            }
        } else if s.is_hovered() {
            if selected {
                primary.scale_alpha(0.08)
            } else {
                on_surface.scale_alpha(0.08)
            }
        } else if s.is_focused() {
            if selected {
                primary.scale_alpha(0.1)
            } else {
                on_surface.scale_alpha(0.1)
            }
        } else {
            Color::TRANSPARENT
        }
    })
}

/// The state layer of a selection control: the theme's `themed` overlay
/// resolved with the control's selection, or [`toggle_overlay`].
pub(crate) fn themed_overlay(
    themed: Option<&WidgetStateProperty<Color>>,
    selected: bool,
    primary: Color,
    on_surface: Color,
) -> WidgetStateProperty<Color> {
    themed.map_or_else(
        || toggle_overlay(selected, primary, on_surface),
        |p| {
            let p = p.clone();
            WidgetStateProperty::resolve_with(move |s: WidgetStates| {
                p.resolve(s.set(WidgetState::Selected, selected))
            })
        },
    )
}
