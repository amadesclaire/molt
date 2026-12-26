//! Flutter's `Chip` (with the `ActionChip` tap), Material 3 defaults.

use std::rc::Rc;

use molt_core::{BorderRadius, BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, MainAxisSize, Size};
use molt_paint::BorderSide;
use molt_widgets::{
    BuildCx, Callback, ConstrainedBox, EventCx, IntoWidget, Padding, Row, SizedBox, StatelessWidget, Widget,
};

use crate::button_style::MaterialTapTargetSize;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::icons::{Icon, Icons};
use crate::ink::InkWell;
use crate::input_padding::InputPadding;
use crate::material::{Material, MaterialType};
use crate::shape::MaterialShape;
use crate::state::WidgetStateProperty;
use crate::theme::Theme;

/// Height of a chip, without touch target padding.
pub const CHIP_HEIGHT: f64 = 32.0;
/// Size of the avatar and delete icons.
pub const CHIP_ICON_SIZE: f64 = 18.0;
/// Corner radius of a chip.
pub const CHIP_RADIUS: f64 = 8.0;

/// A compact element with a label, an optional avatar and an optional
/// delete button. Flutter's `Chip`; with `on_pressed` it acts like
/// `ActionChip`.
#[derive(Clone)]
pub struct Chip {
    /// The label, usually a `Text`.
    pub label: Widget,
    /// Before the label, usually an icon.
    pub avatar: Option<Widget>,
    /// The delete icon; a close icon when unset.
    pub delete_icon: Option<Widget>,
    /// Called when the delete icon is tapped; shows the delete icon.
    pub on_deleted: Option<Callback>,
    /// Called when the chip is tapped.
    pub on_pressed: Option<Callback>,
    /// Background.
    pub background_color: Option<Color>,
    /// Outline.
    pub side: Option<BorderSide>,
    /// Touch target size; the theme's when unset.
    pub tap_target_size: Option<MaterialTapTargetSize>,
}

impl std::fmt::Debug for Chip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chip")
            .field("deletable", &self.on_deleted.is_some())
            .field("pressable", &self.on_pressed.is_some())
            .finish_non_exhaustive()
    }
}

impl Chip {
    /// A chip showing `label`.
    pub fn new<M>(label: impl IntoWidget<M>) -> Self {
        Self {
            label: label.into_widget(),
            avatar: None,
            delete_icon: None,
            on_deleted: None,
            on_pressed: None,
            background_color: None,
            side: None,
            tap_target_size: None,
        }
    }

    /// Sets the avatar.
    pub fn avatar<M>(mut self, avatar: impl IntoWidget<M>) -> Self {
        self.avatar = Some(avatar.into_widget());
        self
    }

    /// Sets the delete icon.
    pub fn delete_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.delete_icon = Some(icon.into_widget());
        self
    }

    /// Sets the delete callback, showing the delete icon.
    pub fn on_deleted(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_deleted = Some(Rc::new(f));
        self
    }

    /// Sets the tap callback.
    pub fn on_pressed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_pressed = Some(Rc::new(f));
        self
    }

    /// Sets the background.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the touch target size.
    pub fn tap_target_size(mut self, size: MaterialTapTargetSize) -> Self {
        self.tap_target_size = Some(size);
        self
    }
}

impl StatelessWidget for Chip {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let ct = &theme.chip_theme;
        let label_style = ct.label_style.clone().unwrap_or_else(|| {
            theme
                .text_theme
                .label_large
                .clone()
                .with_color(scheme.on_surface_variant)
        });
        let icon_color = ct.icon_color.unwrap_or(scheme.primary);
        let delete_color = ct.delete_icon_color.unwrap_or(scheme.on_surface_variant);
        let padding = ct.padding.unwrap_or(EdgeInsets::symmetric(8.0, 0.0));
        let label_padding = ct.label_padding.unwrap_or(EdgeInsets::symmetric(8.0, 0.0));

        let mut row = Vec::new();
        if let Some(avatar) = &self.avatar {
            row.push(
                IconTheme::merge(
                    IconThemeData::new()
                        .with_color(icon_color)
                        .with_size(CHIP_ICON_SIZE),
                    SizedBox::new(CHIP_ICON_SIZE, CHIP_ICON_SIZE).child(avatar.clone()),
                )
                .into_widget(),
            );
        }
        row.push(
            Padding::new(label_padding)
                .child(molt_widgets::DefaultTextStyle::new(label_style, self.label.clone()).max_lines(1))
                .into_widget(),
        );
        if let Some(on_deleted) = &self.on_deleted {
            let icon = self
                .delete_icon
                .clone()
                .unwrap_or_else(|| Icon::new(Icons::close()).into_widget());
            let mut ink = InkWell::circle().child(IconTheme::merge(
                IconThemeData::new()
                    .with_color(delete_color)
                    .with_size(CHIP_ICON_SIZE),
                SizedBox::new(CHIP_ICON_SIZE, CHIP_ICON_SIZE).child(icon),
            ));
            ink.on_tap = Some(Rc::clone(on_deleted));
            row.push(ink.into_widget());
        }
        let content = ConstrainedBox::new(BoxConstraints::new(0.0, f64::INFINITY, CHIP_HEIGHT, CHIP_HEIGHT))
            .child(
                Padding::new(padding).child(
                    Row::new(row)
                        .main_axis_size(MainAxisSize::Min)
                        .cross_axis_alignment(CrossAxisAlignment::Center),
                ),
            );
        let shape = ct
            .shape
            .unwrap_or(MaterialShape::RoundedRectangle(BorderRadius::circular(
                CHIP_RADIUS,
            )));
        let mut ink = InkWell::new().shape(shape).child(content);
        ink.on_tap.clone_from(&self.on_pressed);
        let on_surface = scheme.on_surface_variant;
        ink.overlay_color = Some(WidgetStateProperty::resolve_with(move |s| {
            if s.is_pressed() || s.is_focused() {
                on_surface.scale_alpha(0.1)
            } else if s.is_hovered() {
                on_surface.scale_alpha(0.08)
            } else {
                Color::TRANSPARENT
            }
        }));
        ink.can_request_focus = self.on_pressed.is_some();
        let mut material = Material::of_type(MaterialType::Button)
            .color(
                self.background_color
                    .or(ct.background_color)
                    .unwrap_or(Color::TRANSPARENT),
            )
            .shape(shape)
            .child(ink);
        material.side = Some(
            self.side
                .or(ct.side)
                .unwrap_or_else(|| BorderSide::new(scheme.outline_variant, 1.0)),
        );
        let target = self.tap_target_size.unwrap_or(theme.material_tap_target_size);
        InputPadding::new(Size::new(0.0, target.min_size().height), material).into_widget()
    }
}
