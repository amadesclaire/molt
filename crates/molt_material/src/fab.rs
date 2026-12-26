//! Flutter's Material 3 `FloatingActionButton` (small, regular, large and
//! extended).

use std::rc::Rc;
use std::time::Duration;

use molt_core::{Clip, Color, EdgeInsets, Size};
use molt_widgets::{BuildCx, EventCx, FocusHandle, IntoWidget, StatelessWidget, Widget};

use crate::button_style::ButtonStyle;
use crate::buttons::{ButtonCallbacks, ButtonStyleButton, icon_and_label, state_layer};
use crate::shape::MaterialShape;
use crate::state::{WidgetStateProperty, WidgetStates};
use crate::theme::{Theme, ThemeData};

/// The size of a [`FloatingActionButton`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FabSize {
    /// 40 x 40, corner radius 12.
    Small,
    /// 56 x 56, corner radius 16.
    #[default]
    Regular,
    /// 96 x 96, corner radius 28, 36 px icon.
    Large,
    /// 56 high with a label, at least 80 wide, corner radius 16.
    Extended,
}

/// The main action of a screen, floating above the content. Flutter's
/// `FloatingActionButton` with Material 3 defaults.
#[derive(Clone, Debug)]
pub struct FloatingActionButton {
    /// The icon (or for extended buttons without an icon, nothing).
    pub child: Option<Widget>,
    /// The label of an extended button.
    pub label: Option<Widget>,
    /// Size variant.
    pub size: FabSize,
    /// Callbacks and focus.
    pub callbacks: ButtonCallbacks,
    /// Fill override.
    pub background_color: Option<Color>,
    /// Icon and label color override.
    pub foreground_color: Option<Color>,
    /// Resting elevation override.
    pub elevation: Option<f64>,
    /// Shape override.
    pub shape: Option<MaterialShape>,
}

impl FloatingActionButton {
    fn with_size<M>(child: impl IntoWidget<M>, size: FabSize) -> Self {
        Self {
            child: Some(child.into_widget()),
            label: None,
            size,
            callbacks: ButtonCallbacks::default(),
            background_color: None,
            foreground_color: None,
            elevation: None,
            shape: None,
        }
    }

    /// A regular 56 x 56 button showing `child` (usually an icon).
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self::with_size(child, FabSize::Regular)
    }

    /// A 40 x 40 button. Flutter's `FloatingActionButton.small`.
    pub fn small<M>(child: impl IntoWidget<M>) -> Self {
        Self::with_size(child, FabSize::Small)
    }

    /// A 96 x 96 button. Flutter's `FloatingActionButton.large`.
    pub fn large<M>(child: impl IntoWidget<M>) -> Self {
        Self::with_size(child, FabSize::Large)
    }

    /// A wide button with an optional icon and a label. Flutter's
    /// `FloatingActionButton.extended`.
    pub fn extended<M>(icon: Option<Widget>, label: impl IntoWidget<M>) -> Self {
        Self {
            child: icon,
            label: Some(label.into_widget()),
            size: FabSize::Extended,
            callbacks: ButtonCallbacks::default(),
            background_color: None,
            foreground_color: None,
            elevation: None,
            shape: None,
        }
    }

    /// Sets the press callback.
    pub fn on_pressed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.callbacks.on_pressed = Some(Rc::new(f));
        self
    }

    /// Sets the fill.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the icon and label color.
    pub fn foreground_color(mut self, color: Color) -> Self {
        self.foreground_color = Some(color);
        self
    }

    /// Uses `node` for focus.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.callbacks.focus_node = Some(node);
        self
    }

    /// The complete style for `theme` (Flutter's `_FABDefaultsM3`).
    pub fn effective_style(&self, theme: &ThemeData) -> ButtonStyle {
        let t = &theme.floating_action_button_theme;
        let s = &theme.color_scheme;
        let background = self
            .background_color
            .or(t.background_color)
            .unwrap_or(s.primary_container);
        let foreground = self
            .foreground_color
            .or(t.foreground_color)
            .unwrap_or(s.on_primary_container);
        let rest = self.elevation.or(t.elevation).unwrap_or(6.0);
        let hover = t.hover_elevation.unwrap_or(8.0);
        let focus = t.focus_elevation.unwrap_or(6.0);
        let pressed = t.highlight_elevation.unwrap_or(6.0);
        let (size, radius, icon) = match self.size {
            FabSize::Small => (Some(Size::new(40.0, 40.0)), 12.0, 24.0),
            FabSize::Regular => (Some(Size::new(56.0, 56.0)), 16.0, 24.0),
            FabSize::Large => (Some(Size::new(96.0, 96.0)), 28.0, 36.0),
            FabSize::Extended => (None, 16.0, 24.0),
        };
        let shape = self.shape.or(t.shape).unwrap_or(MaterialShape::rounded(radius));
        let (min, padding) = if self.size == FabSize::Extended {
            let padding = if self.child.is_some() {
                EdgeInsets::ltrb(16.0, 0.0, 20.0, 0.0)
            } else {
                EdgeInsets::symmetric(20.0, 0.0)
            };
            (Size::new(80.0, 56.0), padding)
        } else {
            (size.unwrap_or(Size::ZERO), EdgeInsets::ZERO)
        };
        let mut style = ButtonStyle::new()
            .background_color(background)
            .foreground_color(foreground)
            .icon_color(foreground)
            .with_overlay_color(state_layer(foreground))
            .shadow_color(s.shadow)
            .surface_tint_color(Color::TRANSPARENT)
            .with_elevation(WidgetStateProperty::resolve_with(move |st: WidgetStates| {
                if st.is_pressed() {
                    pressed
                } else if st.is_hovered() {
                    hover
                } else if st.is_focused() {
                    focus
                } else {
                    rest
                }
            }))
            .padding(padding)
            .minimum_size(min)
            .maximum_size(if self.size == FabSize::Extended {
                Size::new(f64::INFINITY, 56.0)
            } else {
                min
            })
            .icon_size(icon)
            .side(None)
            .shape(shape)
            .text_style(theme.text_theme.label_large.clone())
            .tap_target_size(theme.material_tap_target_size);
        if let Some(size) = size {
            style = style.fixed_size(size);
        }
        style
    }
}

impl StatelessWidget for FloatingActionButton {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let child = match (&self.child, &self.label) {
            (Some(icon), Some(label)) => icon_and_label(icon.clone(), label.clone()),
            (None, Some(label)) => label.clone(),
            (Some(icon), None) => icon.clone(),
            (None, None) => molt_widgets::SizedBox::shrink().into_widget(),
        };
        ButtonStyleButton {
            style: self.effective_style(&theme),
            callbacks: self.callbacks.clone(),
            selected: false,
            clip_behavior: Clip::None,
            child,
        }
        .into_widget()
    }
}

/// How long a floating action button takes to scale in or out, Flutter's
/// `kFloatingActionButtonSegue`.
pub const FAB_SEGUE_DURATION: std::time::Duration = std::time::Duration::from_millis(200);
/// The part of a turn an entering floating action button rotates through,
/// Flutter's `kFloatingActionButtonTurnInterval`.
pub const FAB_TURN_INTERVAL: f64 = 0.125;

/// The scale and rotation (in turns) of an entering floating action button
/// at animation value `t`: both ease in, the rotation from -1/8 turn.
/// Flutter's `_FloatingActionButtonTransition` entrance.
pub fn fab_entrance_values(t: f64) -> (f64, f64) {
    use molt_animation::Curve;
    let eased = molt_animation::curves::EASE_IN.transform(t.clamp(0.0, 1.0));
    (eased, 1.0 - FAB_TURN_INTERVAL + FAB_TURN_INTERVAL * eased)
}

/// Scales a [`Scaffold`](crate::Scaffold)'s floating action button in and
/// out when it appears, goes away or is replaced by one with another key:
/// the old button scales out (ease in) over 200 ms, then the new one
/// scales in while turning the last eighth of a turn. A button present
/// from the start shows at once. Flutter's
/// `_FloatingActionButtonTransition` with the default scaling animator;
/// moves between locations are not animated.
#[derive(Clone, Debug, Default)]
pub struct FloatingActionButtonTransition {
    /// The button, if any.
    pub child: Option<Widget>,
}

/// The state of a [`FloatingActionButtonTransition`].
#[derive(Debug)]
pub struct FloatingActionButtonTransitionState {
    previous_child: Option<Widget>,
    previous: molt_animation::AnimationController,
    current: molt_animation::AnimationController,
}

impl FloatingActionButtonTransitionState {
    /// The entrance animation of the current button, 0 to 1.
    pub fn current_value(&self) -> f64 {
        self.current.value()
    }

    /// The exit animation of the button going away, 1 down to 0.
    pub fn previous_value(&self) -> f64 {
        self.previous.value()
    }
}

impl molt_widgets::StatefulWidget for FloatingActionButtonTransition {
    type State = FloatingActionButtonTransitionState;

    fn create_state(&self) -> FloatingActionButtonTransitionState {
        let start = if self.child.is_some() { 1.0 } else { 0.0 };
        FloatingActionButtonTransitionState {
            previous_child: None,
            previous: molt_animation::AnimationController::new(FAB_SEGUE_DURATION),
            current: molt_animation::AnimationController::new(FAB_SEGUE_DURATION).with_value(start),
        }
    }
}

impl molt_widgets::State<FloatingActionButtonTransition> for FloatingActionButtonTransitionState {
    fn did_update_widget_with_cx(
        &mut self,
        old: &FloatingActionButtonTransition,
        new: &FloatingActionButtonTransition,
        cx: &mut BuildCx<'_>,
    ) {
        let same = old.child.is_some() == new.child.is_some()
            && old.child.as_ref().and_then(Widget::key) == new.child.as_ref().and_then(Widget::key);
        if same || !self.previous.is_dismissed() {
            return;
        }
        let value = self.current.value();
        if value == 0.0 || old.child.is_none() {
            self.previous_child = None;
            if new.child.is_some() {
                self.current.forward(None);
            }
        } else {
            self.previous_child.clone_from(&old.child);
            self.previous.set_value(value);
            self.previous.reverse(None);
            self.current.set_value(0.0);
        }
        cx.start_ticker();
    }

    fn on_tick(&mut self, widget: &FloatingActionButtonTransition, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let was_exiting = self.previous.is_animating();
        let p = self.previous.tick(elapsed);
        let c = self.current.tick(elapsed);
        if was_exiting && self.previous.is_dismissed() {
            self.previous_child = None;
            if widget.child.is_some() {
                self.current.forward(None);
            }
        }
        if p.changed || c.changed {
            cx.mark_needs_build();
        }
        if !self.previous.is_animating() && !self.current.is_animating() {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &FloatingActionButtonTransition, _cx: &mut BuildCx<'_>) -> Widget {
        use molt_animation::Curve;
        use molt_widgets::{RotationTransition, ScaleTransition, Stack};
        let mut children = Vec::new();
        if let Some(previous) = &self.previous_child {
            let scale = molt_animation::curves::EASE_IN.transform(self.previous.value());
            children.push(
                ScaleTransition::new(scale)
                    .child(previous.clone())
                    .into_widget()
                    .with_key(molt_widgets::Key::value("previous")),
            );
        }
        if let Some(child) = &widget.child {
            let (scale, turns) = fab_entrance_values(self.current.value());
            children.push(
                ScaleTransition::new(scale)
                    .child(RotationTransition::new(turns).child(child.clone()))
                    .into_widget()
                    .with_key(molt_widgets::Key::value("current")),
            );
        }
        if children.is_empty() {
            return molt_widgets::SizedBox::shrink().into_widget();
        }
        Stack::new(children)
            .alignment(molt_core::Alignment::CENTER_RIGHT)
            .into_widget()
    }
}
