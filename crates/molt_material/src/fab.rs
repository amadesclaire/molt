//! Flutter's Material 3 `FloatingActionButton` (small, regular, large and
//! extended).

use std::rc::Rc;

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
