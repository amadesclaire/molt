//! Material 3 buttons: Flutter's `ButtonStyleButton` and the four text
//! buttons built on it (`ElevatedButton`, `FilledButton`,
//! `OutlinedButton`, `TextButton`).

use std::rc::Rc;

use molt_core::{BoxConstraints, Clip, Color, EdgeInsets, MainAxisSize, Size};
use molt_paint::BorderSide;
use molt_widgets::{
    Align, BuildCx, Callback, ConstrainedBox, EventCx, FocusHandle, IntoWidget, Padding, Row, SizedBox,
    State, StatefulWidget, StatelessWidget, Widget,
};

use crate::button_style::ButtonStyle;
use crate::color_scheme::ColorScheme;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::input_padding::InputPadding;
use crate::material::{Material, MaterialType};
use crate::shape::MaterialShape;
use crate::state::{WidgetState, WidgetStateProperty, WidgetStates};
use crate::text_theme::TextTheme;
use crate::theme::{Theme, ThemeData};

/// The common callbacks and focus settings of every button.
#[derive(Clone, Default)]
pub struct ButtonCallbacks {
    /// Called on a tap or keyboard activation. `None` disables the button.
    pub on_pressed: Option<Callback>,
    /// Called on a long press.
    pub on_long_press: Option<Callback>,
    /// Uses this node for focus.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
}

impl ButtonCallbacks {
    /// Whether the button reacts to input.
    pub fn enabled(&self) -> bool {
        self.on_pressed.is_some() || self.on_long_press.is_some()
    }
}

impl std::fmt::Debug for ButtonCallbacks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ButtonCallbacks")
            .field("enabled", &self.enabled())
            .field("autofocus", &self.autofocus)
            .finish_non_exhaustive()
    }
}

/// A button drawn entirely from a fully resolved [`ButtonStyle`]: the
/// shared implementation of every Material 3 button. Flutter's
/// `ButtonStyleButton`.
///
/// Layout, from the outside in: touch target padding (48 x 48 when
/// padded), the style's size constraints, a [`Material`] with the
/// background, elevation, shape and outline, an [`InkWell`] for the state
/// layers and ripple, then the padding and the aligned child.
#[derive(Clone, Debug)]
pub struct ButtonStyleButton {
    /// The complete style (the widget's, merged over the theme's, merged
    /// over the defaults).
    pub style: ButtonStyle,
    /// Callbacks and focus.
    pub callbacks: ButtonCallbacks,
    /// Whether the button shows as selected (icon buttons).
    pub selected: bool,
    /// Clipping of the content to the shape.
    pub clip_behavior: Clip,
    /// The content.
    pub child: Widget,
}

/// The state of a [`ButtonStyleButton`]: its interactive states.
#[derive(Debug, Default)]
pub struct ButtonStyleButtonState {
    states: WidgetStates,
}

impl ButtonStyleButtonState {
    /// The hovered, focused and pressed states.
    pub fn states(&self) -> WidgetStates {
        self.states
    }
}

impl StatefulWidget for ButtonStyleButton {
    type State = ButtonStyleButtonState;

    fn create_state(&self) -> ButtonStyleButtonState {
        ButtonStyleButtonState::default()
    }
}

/// The size constraints of a resolved style, Flutter's
/// `ButtonStyleButton` effective constraints (without visual density).
pub fn button_constraints(min: Size, max: Size, fixed: Option<Size>) -> BoxConstraints {
    let mut c = BoxConstraints::new(
        min.width,
        max.width.max(min.width),
        min.height,
        max.height.max(min.height),
    );
    if let Some(fixed) = fixed {
        let size = c.constrain(fixed);
        if size.width.is_finite() {
            c = BoxConstraints::new(size.width, size.width, c.min_height, c.max_height);
        }
        if size.height.is_finite() {
            c = BoxConstraints::new(c.min_width, c.max_width, size.height, size.height);
        }
    }
    c
}

impl State<ButtonStyleButton> for ButtonStyleButtonState {
    fn build(&mut self, widget: &ButtonStyleButton, cx: &mut BuildCx<'_>) -> Widget {
        let enabled = widget.callbacks.enabled();
        let mut states = self.states.set(WidgetState::Selected, widget.selected);
        if !enabled {
            states = states
                .with(WidgetState::Disabled)
                .without(WidgetState::Hovered)
                .without(WidgetState::Pressed);
        }
        let r = widget.style.resolve(states);
        let constraints = button_constraints(r.minimum_size, r.maximum_size, r.fixed_size);
        let content = Padding::new(r.padding).child(
            Align::new(r.alignment)
                .factors(Some(1.0), Some(1.0))
                .child(widget.child.clone()),
        );
        let themed = IconTheme::merge(
            IconThemeData::new()
                .with_color(r.icon_color)
                .with_size(r.icon_size),
            content,
        );
        let handle = cx.handle::<Self>();
        let selected = widget.selected;
        let overlay = widget.style.overlay_color.clone().map(|p| {
            WidgetStateProperty::resolve_with(move |s: WidgetStates| {
                p.resolve(s.set(WidgetState::Selected, selected))
            })
        });
        let mut ink = InkWell::new().shape(r.shape).child(themed);
        ink.overlay_color = overlay;
        ink.on_tap.clone_from(&widget.callbacks.on_pressed);
        ink.on_long_press.clone_from(&widget.callbacks.on_long_press);
        ink.focus_node = widget.callbacks.focus_node;
        ink.autofocus = widget.callbacks.autofocus;
        ink.mouse_cursor = r.mouse_cursor;
        ink.on_states_changed = Some(Rc::new(move |cx: &mut EventCx<'_>, s: WidgetStates| {
            handle.set_state(cx, |state| state.states = s);
        }));
        let mut material = Material::of_type(MaterialType::Button)
            .color(r.background_color)
            .shadow_color(r.shadow_color)
            .elevation(r.elevation)
            .shape(r.shape)
            .clip_behavior(widget.clip_behavior)
            .text_style(r.text_style.clone().with_color(r.foreground_color))
            .child(ink);
        if r.surface_tint_color.a > 0.0 {
            material = material.surface_tint_color(r.surface_tint_color);
        }
        material.side = r.side;
        InputPadding::new(
            r.tap_target_size.min_size(),
            ConstrainedBox::new(constraints).child(material),
        )
        .into_widget()
    }
}

// ---------------------------------------------------------------------------
// Defaults.

#[allow(clippy::unnecessary_wraps, reason = "fills the optional fields of a style")]
fn by_state<T: Clone + 'static>(f: impl Fn(WidgetStates) -> T + 'static) -> Option<WidgetStateProperty<T>> {
    Some(WidgetStateProperty::resolve_with(f))
}

/// The Material 3 state layer for `color`: 10% pressed, 8% hovered, 10%
/// focused, transparent otherwise.
pub fn state_layer(color: Color) -> WidgetStateProperty<Color> {
    WidgetStateProperty::resolve_with(move |s| {
        if s.is_pressed() {
            color.scale_alpha(0.1)
        } else if s.is_hovered() {
            color.scale_alpha(0.08)
        } else if s.is_focused() {
            color.scale_alpha(0.1)
        } else {
            Color::TRANSPARENT
        }
    })
}

/// Common defaults: label style, shadow, tint, sizes, shape.
fn base_style(text: &TextTheme, scheme: &ColorScheme, theme: &ThemeData) -> ButtonStyle {
    ButtonStyle {
        text_style: Some(WidgetStateProperty::all(text.label_large.clone())),
        shadow_color: Some(WidgetStateProperty::all(scheme.shadow)),
        surface_tint_color: Some(WidgetStateProperty::all(Color::TRANSPARENT)),
        padding: Some(WidgetStateProperty::all(EdgeInsets::symmetric(24.0, 0.0))),
        minimum_size: Some(WidgetStateProperty::all(Size::new(64.0, 40.0))),
        maximum_size: Some(WidgetStateProperty::all(Size::INFINITE)),
        icon_size: Some(WidgetStateProperty::all(18.0)),
        side: Some(WidgetStateProperty::all(None)),
        shape: Some(WidgetStateProperty::all(MaterialShape::Stadium)),
        mouse_cursor: by_state(|s| {
            if s.is_disabled() {
                molt_widgets::MouseCursor::Basic
            } else {
                molt_widgets::MouseCursor::Click
            }
        }),
        tap_target_size: Some(theme.material_tap_target_size),
        alignment: Some(molt_core::Alignment::CENTER),
        ..ButtonStyle::default()
    }
}

/// Foreground `color`, or `on_surface` at 38% when disabled.
fn fg(scheme: &ColorScheme, color: Color) -> Option<WidgetStateProperty<Color>> {
    let disabled = scheme.on_surface.scale_alpha(0.38);
    by_state(move |s| if s.is_disabled() { disabled } else { color })
}

/// Background `color`, or `on_surface` at 12% when disabled.
fn bg(scheme: &ColorScheme, color: Color) -> Option<WidgetStateProperty<Color>> {
    let disabled = scheme.on_surface.scale_alpha(0.12);
    by_state(move |s| if s.is_disabled() { disabled } else { color })
}

/// Flutter's `_ElevatedButtonDefaultsM3`.
pub fn elevated_button_defaults(theme: &ThemeData) -> ButtonStyle {
    let scheme = &theme.color_scheme;
    ButtonStyle {
        background_color: bg(scheme, scheme.surface_container_low),
        foreground_color: fg(scheme, scheme.primary),
        icon_color: fg(scheme, scheme.primary),
        overlay_color: Some(state_layer(scheme.primary)),
        elevation: by_state(|s| {
            if s.is_disabled() {
                0.0
            } else if s.is_pressed() {
                1.0
            } else if s.is_hovered() {
                3.0
            } else {
                1.0
            }
        }),
        ..base_style(&theme.text_theme, scheme, theme)
    }
}

/// Flutter's `_FilledButtonDefaultsM3`.
pub fn filled_button_defaults(theme: &ThemeData) -> ButtonStyle {
    let scheme = &theme.color_scheme;
    ButtonStyle {
        background_color: bg(scheme, scheme.primary),
        foreground_color: fg(scheme, scheme.on_primary),
        icon_color: fg(scheme, scheme.on_primary),
        overlay_color: Some(state_layer(scheme.on_primary)),
        elevation: by_state(|s| {
            if !s.is_disabled() && s.is_hovered() && !s.is_pressed() {
                1.0
            } else {
                0.0
            }
        }),
        ..base_style(&theme.text_theme, scheme, theme)
    }
}

/// Flutter's `_FilledTonalButtonDefaultsM3`.
pub fn filled_tonal_button_defaults(theme: &ThemeData) -> ButtonStyle {
    let scheme = &theme.color_scheme;
    ButtonStyle {
        background_color: bg(scheme, scheme.secondary_container),
        foreground_color: fg(scheme, scheme.on_secondary_container),
        icon_color: fg(scheme, scheme.on_secondary_container),
        overlay_color: Some(state_layer(scheme.on_secondary_container)),
        ..filled_button_defaults(theme)
    }
}

/// Flutter's `_OutlinedButtonDefaultsM3`.
pub fn outlined_button_defaults(theme: &ThemeData) -> ButtonStyle {
    let scheme = &theme.color_scheme;
    let (outline, primary, disabled) = (
        scheme.outline,
        scheme.primary,
        scheme.on_surface.scale_alpha(0.12),
    );
    ButtonStyle {
        background_color: Some(WidgetStateProperty::all(Color::TRANSPARENT)),
        foreground_color: fg(scheme, scheme.primary),
        icon_color: fg(scheme, scheme.primary),
        overlay_color: Some(state_layer(scheme.primary)),
        elevation: Some(WidgetStateProperty::all(0.0)),
        side: by_state(move |s| {
            Some(if s.is_disabled() {
                BorderSide::new(disabled, 1.0)
            } else if s.is_focused() {
                BorderSide::new(primary, 1.0)
            } else {
                BorderSide::new(outline, 1.0)
            })
        }),
        ..base_style(&theme.text_theme, scheme, theme)
    }
}

/// Flutter's `_TextButtonDefaultsM3`.
pub fn text_button_defaults(theme: &ThemeData) -> ButtonStyle {
    let scheme = &theme.color_scheme;
    ButtonStyle {
        background_color: Some(WidgetStateProperty::all(Color::TRANSPARENT)),
        foreground_color: fg(scheme, scheme.primary),
        icon_color: fg(scheme, scheme.primary),
        overlay_color: Some(state_layer(scheme.primary)),
        elevation: Some(WidgetStateProperty::all(0.0)),
        padding: Some(WidgetStateProperty::all(EdgeInsets::symmetric(12.0, 8.0))),
        ..base_style(&theme.text_theme, scheme, theme)
    }
}

/// An icon, an 8 px gap and a label in a row: the child of the `icon`
/// constructors.
pub(crate) fn icon_and_label(icon: Widget, label: Widget) -> Widget {
    Row::new([icon, SizedBox::new(8.0, 0.0).into_widget(), label])
        .main_axis_size(MainAxisSize::Min)
        .into_widget()
}

macro_rules! text_button {
    (
        $(#[$doc:meta])*
        $name:ident, $theme_field:ident, $defaults:expr, $icon_padding:expr
    ) => {
        $(#[$doc])*
        #[derive(Clone, Debug)]
        pub struct $name {
            /// Overrides of the theme's and the default style.
            pub style: Option<ButtonStyle>,
            /// Callbacks and focus. No `on_pressed` disables the button.
            pub callbacks: ButtonCallbacks,
            /// Clipping of the content to the shape.
            pub clip_behavior: Clip,
            /// The label.
            pub child: Widget,
            /// Padding used instead of the default when built with `icon`.
            icon_padding: Option<EdgeInsets>,
            /// Which default style to use.
            variant: u8,
        }

        impl $name {
            /// A button showing `child`, disabled until `on_pressed` is set.
            pub fn new<M>(child: impl IntoWidget<M>) -> Self {
                Self {
                    style: None,
                    callbacks: ButtonCallbacks::default(),
                    clip_behavior: Clip::None,
                    child: child.into_widget(),
                    icon_padding: None,
                    variant: 0,
                }
            }

            /// A button showing `icon` and `label` in a row, with the
            /// padding Flutter's `.icon` constructor uses.
            pub fn icon<M1, M2>(icon: impl IntoWidget<M1>, label: impl IntoWidget<M2>) -> Self {
                let mut button = Self::new(icon_and_label(icon.into_widget(), label.into_widget()));
                button.icon_padding = Some($icon_padding);
                button
            }

            /// Sets the press callback, enabling the button.
            pub fn on_pressed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
                self.callbacks.on_pressed = Some(Rc::new(f));
                self
            }

            /// Sets the long press callback.
            pub fn on_long_press(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
                self.callbacks.on_long_press = Some(Rc::new(f));
                self
            }

            /// Sets the style overrides.
            pub fn style(mut self, style: ButtonStyle) -> Self {
                self.style = Some(style);
                self
            }

            /// Uses `node` for focus.
            pub fn focus_node(mut self, node: FocusHandle) -> Self {
                self.callbacks.focus_node = Some(node);
                self
            }

            /// Requests focus when first built.
            pub fn autofocus(mut self, autofocus: bool) -> Self {
                self.callbacks.autofocus = autofocus;
                self
            }

            /// The complete style for `theme`: the widget's, then the
            /// theme's, then the Material 3 defaults.
            pub fn effective_style(&self, theme: &ThemeData) -> ButtonStyle {
                let defaults: fn(&ThemeData, u8) -> ButtonStyle = $defaults;
                let mut defaults = defaults(theme, self.variant);
                if let Some(padding) = self.icon_padding {
                    defaults.padding = Some(WidgetStateProperty::all(padding));
                }
                let theme_style = theme.$theme_field.clone().unwrap_or_default();
                self.style.clone().unwrap_or_default().merge(&theme_style).merge(&defaults)
            }
        }

        impl StatelessWidget for $name {
            fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
                let theme = Theme::of(cx);
                ButtonStyleButton {
                    style: self.effective_style(&theme),
                    callbacks: self.callbacks.clone(),
                    selected: false,
                    clip_behavior: self.clip_behavior,
                    child: self.child.clone(),
                }
                .into_widget()
            }
        }
    };
}

text_button!(
    /// A filled, lightly elevated button on a low surface container color.
    /// Flutter's `ElevatedButton` (Material 3).
    ElevatedButton,
    elevated_button_style,
    |t, _| elevated_button_defaults(t),
    EdgeInsets::ltrb(16.0, 0.0, 24.0, 0.0)
);

text_button!(
    /// A high-emphasis button filled with the primary color, or with the
    /// secondary container color when built with [`FilledButton::tonal`].
    /// Flutter's `FilledButton`.
    FilledButton,
    filled_button_style,
    |t, variant| if variant == 1 {
        filled_tonal_button_defaults(t)
    } else {
        filled_button_defaults(t)
    },
    EdgeInsets::ltrb(16.0, 0.0, 24.0, 0.0)
);

text_button!(
    /// A medium-emphasis button with an outline and no fill. Flutter's
    /// `OutlinedButton`.
    OutlinedButton,
    outlined_button_style,
    |t, _| outlined_button_defaults(t),
    EdgeInsets::ltrb(16.0, 0.0, 24.0, 0.0)
);

text_button!(
    /// A low-emphasis button: a label with ink and no surface. Flutter's
    /// `TextButton`.
    TextButton,
    text_button_style,
    |t, _| text_button_defaults(t),
    EdgeInsets::ltrb(12.0, 8.0, 16.0, 8.0)
);

impl FilledButton {
    /// A filled tonal button (secondary container). Flutter's
    /// `FilledButton.tonal`.
    pub fn tonal<M>(child: impl IntoWidget<M>) -> Self {
        let mut button = Self::new(child);
        button.variant = 1;
        button
    }

    /// A filled tonal button with an icon and a label. Flutter's
    /// `FilledButton.tonalIcon`.
    pub fn tonal_icon<M1, M2>(icon: impl IntoWidget<M1>, label: impl IntoWidget<M2>) -> Self {
        let mut button = Self::icon(icon, label);
        button.variant = 1;
        button
    }
}
