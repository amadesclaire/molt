//! Flutter's Material 3 `IconButton` (standard, filled, filled tonal and
//! outlined).

use std::rc::Rc;

use molt_core::{Clip, Color, EdgeInsets, Size};
use molt_paint::BorderSide;
use molt_widgets::{BuildCx, EventCx, FocusHandle, IntoWidget, StatelessWidget, Widget};

use crate::button_style::ButtonStyle;
use crate::buttons::{ButtonCallbacks, ButtonStyleButton};
use crate::shape::MaterialShape;
use crate::state::{WidgetStateProperty, WidgetStates};
use crate::theme::{Theme, ThemeData};

/// The look of an [`IconButton`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconButtonVariant {
    /// No container: the icon with ink.
    #[default]
    Standard,
    /// Filled with the primary color.
    Filled,
    /// Filled with the secondary container color.
    FilledTonal,
    /// An outline.
    Outlined,
}

/// A 40 x 40 button showing an icon (48 x 48 touch target). Flutter's
/// Material 3 `IconButton`.
#[derive(Clone, Debug)]
pub struct IconButton {
    /// The icon, usually an [`Icon`](crate::Icon).
    pub icon: Widget,
    /// Callbacks and focus. No `on_pressed` disables the button.
    pub callbacks: ButtonCallbacks,
    /// Overrides of the theme's and the default style.
    pub style: Option<ButtonStyle>,
    /// Which container to draw.
    pub variant: IconButtonVariant,
    /// For toggle buttons: whether selected. `None` for a plain button.
    pub is_selected: Option<bool>,
    /// Icon size override.
    pub icon_size: Option<f64>,
    /// Icon color override.
    pub color: Option<Color>,
}

impl IconButton {
    /// A standard icon button showing `icon`.
    pub fn new<M>(icon: impl IntoWidget<M>) -> Self {
        Self {
            icon: icon.into_widget(),
            callbacks: ButtonCallbacks::default(),
            style: None,
            variant: IconButtonVariant::Standard,
            is_selected: None,
            icon_size: None,
            color: None,
        }
    }

    /// A filled icon button. Flutter's `IconButton.filled`.
    pub fn filled<M>(icon: impl IntoWidget<M>) -> Self {
        Self {
            variant: IconButtonVariant::Filled,
            ..Self::new(icon)
        }
    }

    /// A filled tonal icon button. Flutter's `IconButton.filledTonal`.
    pub fn filled_tonal<M>(icon: impl IntoWidget<M>) -> Self {
        Self {
            variant: IconButtonVariant::FilledTonal,
            ..Self::new(icon)
        }
    }

    /// An outlined icon button. Flutter's `IconButton.outlined`.
    pub fn outlined<M>(icon: impl IntoWidget<M>) -> Self {
        Self {
            variant: IconButtonVariant::Outlined,
            ..Self::new(icon)
        }
    }

    /// Sets the press callback, enabling the button.
    pub fn on_pressed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.callbacks.on_pressed = Some(Rc::new(f));
        self
    }

    /// Sets the style overrides.
    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Makes this a toggle button in the given state.
    pub fn selected(mut self, selected: bool) -> Self {
        self.is_selected = Some(selected);
        self
    }

    /// Sets the icon size.
    pub fn icon_size(mut self, size: f64) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Sets the icon color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Uses `node` for focus.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.callbacks.focus_node = Some(node);
        self
    }

    /// The complete style for `theme`.
    pub fn effective_style(&self, theme: &ThemeData) -> ButtonStyle {
        let mut own = self.style.clone().unwrap_or_default();
        if let Some(size) = self.icon_size {
            own.icon_size = own.icon_size.or(Some(WidgetStateProperty::all(size)));
        }
        if let Some(color) = self.color {
            let disabled = theme.color_scheme.on_surface.scale_alpha(0.38);
            let p = WidgetStateProperty::resolve_with(
                move |s: WidgetStates| if s.is_disabled() { disabled } else { color },
            );
            own.foreground_color = own.foreground_color.or(Some(p.clone()));
            own.icon_color = own.icon_color.or(Some(p));
        }
        let theme_style = theme.icon_button_style.clone().unwrap_or_default();
        own.merge(&theme_style).merge(&icon_button_defaults(
            theme,
            self.variant,
            self.is_selected.is_some(),
        ))
    }
}

/// Flutter's `_IconButtonDefaultsM3` and its filled, tonal and outlined
/// siblings. `toggleable` says whether unselected filled buttons use the
/// toggle colors.
#[allow(clippy::too_many_lines, reason = "one table of defaults or one widget tree")]
pub fn icon_button_defaults(theme: &ThemeData, variant: IconButtonVariant, toggleable: bool) -> ButtonStyle {
    let s = theme.color_scheme;
    let disabled_foreground = s.on_surface.scale_alpha(0.38);
    let disabled_background = s.on_surface.scale_alpha(0.12);
    let (fg_selected, fg_unselected, bg_selected, bg_unselected) = match variant {
        IconButtonVariant::Standard => (
            s.primary,
            s.on_surface_variant,
            Color::TRANSPARENT,
            Color::TRANSPARENT,
        ),
        IconButtonVariant::Filled => (
            s.on_primary,
            if toggleable { s.primary } else { s.on_primary },
            s.primary,
            if toggleable {
                s.surface_container_highest
            } else {
                s.primary
            },
        ),
        IconButtonVariant::FilledTonal => (
            s.on_secondary_container,
            if toggleable {
                s.on_surface_variant
            } else {
                s.on_secondary_container
            },
            s.secondary_container,
            if toggleable {
                s.surface_container_highest
            } else {
                s.secondary_container
            },
        ),
        IconButtonVariant::Outlined => (
            s.on_inverse_surface,
            s.on_surface_variant,
            s.inverse_surface,
            Color::TRANSPARENT,
        ),
    };
    let has_bg = variant != IconButtonVariant::Standard && variant != IconButtonVariant::Outlined;
    let foreground = WidgetStateProperty::resolve_with(move |st: WidgetStates| {
        if st.is_disabled() {
            disabled_foreground
        } else if st.is_selected() {
            fg_selected
        } else {
            fg_unselected
        }
    });
    let outlined = variant == IconButtonVariant::Outlined;
    let background = WidgetStateProperty::resolve_with(move |st: WidgetStates| {
        if st.is_disabled() {
            if has_bg || (outlined && st.is_selected()) {
                disabled_background
            } else {
                Color::TRANSPARENT
            }
        } else if st.is_selected() {
            bg_selected
        } else {
            bg_unselected
        }
    });
    let overlay = WidgetStateProperty::resolve_with(move |st: WidgetStates| {
        let base = if st.is_selected() {
            fg_selected
        } else {
            fg_unselected
        };
        if st.is_pressed() {
            base.scale_alpha(0.1)
        } else if st.is_hovered() {
            base.scale_alpha(0.08)
        } else if st.is_focused() {
            base.scale_alpha(0.1)
        } else {
            Color::TRANSPARENT
        }
    });
    let outline = s.outline;
    ButtonStyle {
        background_color: Some(background),
        foreground_color: Some(foreground.clone()),
        icon_color: Some(foreground),
        overlay_color: Some(overlay),
        shadow_color: Some(WidgetStateProperty::all(Color::TRANSPARENT)),
        surface_tint_color: Some(WidgetStateProperty::all(Color::TRANSPARENT)),
        elevation: Some(WidgetStateProperty::all(0.0)),
        padding: Some(WidgetStateProperty::all(EdgeInsets::all(8.0))),
        minimum_size: Some(WidgetStateProperty::all(Size::new(40.0, 40.0))),
        maximum_size: Some(WidgetStateProperty::all(Size::INFINITE)),
        icon_size: Some(WidgetStateProperty::all(24.0)),
        side: Some(WidgetStateProperty::resolve_with(move |st: WidgetStates| {
            if !outlined || st.is_selected() {
                None
            } else if st.is_disabled() {
                Some(BorderSide::new(disabled_background, 1.0))
            } else {
                Some(BorderSide::new(outline, 1.0))
            }
        })),
        shape: Some(WidgetStateProperty::all(MaterialShape::Stadium)),
        tap_target_size: Some(theme.material_tap_target_size),
        ..ButtonStyle::default()
    }
}

impl StatelessWidget for IconButton {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        ButtonStyleButton {
            style: self.effective_style(&theme),
            callbacks: self.callbacks.clone(),
            selected: self.is_selected.unwrap_or(false),
            clip_behavior: Clip::None,
            child: self.icon.clone(),
        }
        .into_widget()
    }
}
