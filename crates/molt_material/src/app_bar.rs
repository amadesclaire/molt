//! Flutter's `AppBar`, with Material 3 defaults, and the toolbar layout it
//! uses (Flutter's `NavigationToolbar`).

use molt_core::{BoxConstraints, Color, MainAxisSize, Offset, Size, TextDirection};
use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, Center, ConstrainedBox, CustomMultiChildLayout, DefaultTextStyle, Directionality, IntoWidget,
    LayoutId, MultiChildLayoutCx, MultiChildLayoutDelegate, Row, SizedBox, StatelessWidget, Widget,
};

use std::rc::Rc;

use crate::button_style::ButtonStyle;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::material::Material;
use crate::state::WidgetStateProperty;
use crate::theme::{Theme, ThemeData};

/// Height of an app bar's toolbar, Material 3's 64.
pub const TOOLBAR_HEIGHT: f64 = 64.0;
/// Width of the leading slot, Flutter's `_kLeadingWidth`.
pub const LEADING_WIDTH: f64 = 56.0;
/// Space around the title, Flutter's `NavigationToolbar.kMiddleSpacing`.
pub const TITLE_SPACING: f64 = 16.0;

/// Lays out a leading widget, a title and trailing actions in a row: the
/// leading widget at the start, the actions at the end, the title after
/// the leading widget (or centered). Flutter's `_ToolbarLayout`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarLayout {
    /// Whether the title is centered.
    pub center_middle: bool,
    /// Space on both sides of the title.
    pub middle_spacing: f64,
    /// Reading direction.
    pub text_direction: TextDirection,
}

impl MultiChildLayoutDelegate for ToolbarLayout {
    fn perform_layout(&self, cx: &mut MultiChildLayoutCx<'_, '_>, size: Size) {
        let rtl = self.text_direction == TextDirection::Rtl;
        let mut leading_width = 0.0;
        if cx.has_child("leading") {
            let c = BoxConstraints::new(0.0, size.width, size.height, size.height);
            leading_width = cx.layout_child("leading", c).width;
            let x = if rtl { size.width - leading_width } else { 0.0 };
            cx.position_child("leading", Offset::new(x, 0.0));
        }
        let mut trailing_width = 0.0;
        if cx.has_child("trailing") {
            let c = BoxConstraints::new(0.0, size.width, 0.0, size.height);
            let s = cx.layout_child("trailing", c);
            trailing_width = s.width;
            let x = if rtl { 0.0 } else { size.width - s.width };
            cx.position_child("trailing", Offset::new(x, (size.height - s.height) / 2.0));
        }
        if cx.has_child("middle") {
            let max_width =
                (size.width - leading_width - trailing_width - self.middle_spacing * 2.0).max(0.0);
            let c = BoxConstraints::new(0.0, max_width, 0.0, size.height);
            let s = cx.layout_child("middle", c);
            let start_margin = leading_width + self.middle_spacing;
            let mut start = start_margin;
            let y = (size.height - s.height) / 2.0;
            if self.center_middle {
                start = (size.width - s.width) / 2.0;
                if start + s.width > size.width - trailing_width {
                    start = size.width - trailing_width - s.width;
                } else if start < start_margin {
                    start = start_margin;
                }
            }
            let x = if rtl { size.width - s.width - start } else { start };
            cx.position_child("middle", Offset::new(x, y));
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// A top app bar: a toolbar with an optional leading widget, a title and
/// actions. Flutter's `AppBar` (Material 3 small app bar, without
/// scrolling behavior).
#[derive(Clone, Debug, Default)]
pub struct AppBar {
    /// At the start, usually an [`IconButton`](crate::IconButton).
    pub leading: Option<Widget>,
    /// The title, usually a `Text`.
    pub title: Option<Widget>,
    /// At the end, usually icon buttons.
    pub actions: Vec<Widget>,
    /// Background color; the theme's surface when unset.
    pub background_color: Option<Color>,
    /// Text and icon color; the theme's on-surface when unset.
    pub foreground_color: Option<Color>,
    /// Elevation; 0 when unset.
    pub elevation: Option<f64>,
    /// Whether the title is centered; false when unset.
    pub center_title: Option<bool>,
    /// Space around the title; 16 when unset.
    pub title_spacing: Option<f64>,
    /// Height of the toolbar; 64 when unset.
    pub toolbar_height: Option<f64>,
    /// Style of the title; the theme's title large when unset.
    pub title_text_style: Option<TextStyle>,
    /// Whether, without a leading widget, a menu button (when the
    /// scaffold has a drawer) or a back button (when the route can be
    /// popped) is shown; true when unset.
    pub automatically_imply_leading: Option<bool>,
}

impl AppBar {
    /// An empty app bar.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the title.
    pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
        self.title = Some(title.into_widget());
        self
    }

    /// Sets the leading widget.
    pub fn leading<M>(mut self, leading: impl IntoWidget<M>) -> Self {
        self.leading = Some(leading.into_widget());
        self
    }

    /// Sets the actions.
    pub fn actions(mut self, actions: impl IntoIterator<Item = Widget>) -> Self {
        self.actions = actions.into_iter().collect();
        self
    }

    /// Sets the background color.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the foreground color.
    pub fn foreground_color(mut self, color: Color) -> Self {
        self.foreground_color = Some(color);
        self
    }

    /// Sets the elevation.
    pub fn elevation(mut self, elevation: f64) -> Self {
        self.elevation = Some(elevation);
        self
    }

    /// Centers the title.
    pub fn center_title(mut self, center: bool) -> Self {
        self.center_title = Some(center);
        self
    }

    /// Sets whether a leading button is implied.
    #[must_use]
    pub fn automatically_imply_leading(mut self, imply: bool) -> Self {
        self.automatically_imply_leading = Some(imply);
        self
    }
}

impl StatelessWidget for AppBar {
    #[allow(clippy::too_many_lines, reason = "one table of defaults or one widget tree")]
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let at = &theme.app_bar_theme;
        let background = self
            .background_color
            .or(at.background_color)
            .unwrap_or(scheme.surface);
        let foreground = self
            .foreground_color
            .or(at.foreground_color)
            .unwrap_or(scheme.on_surface);
        let actions_color = self
            .foreground_color
            .or(at.foreground_color)
            .unwrap_or(scheme.on_surface_variant);
        let height = self
            .toolbar_height
            .or(at.toolbar_height)
            .unwrap_or(TOOLBAR_HEIGHT);
        let title_style = self
            .title_text_style
            .clone()
            .or_else(|| at.title_text_style.clone())
            .unwrap_or_else(|| theme.text_theme.title_large.clone())
            .with_color(foreground);
        let text_direction = Directionality::maybe_of(cx).unwrap_or(TextDirection::Ltr);

        // Icon buttons in the leading slot use the foreground color, as
        // Flutter's Material 3 app bar does with an `IconButtonTheme`.
        let leading_theme = {
            let disabled = scheme.on_surface.scale_alpha(0.38);
            let color =
                WidgetStateProperty::resolve_with(
                    move |s: crate::WidgetStates| {
                        if s.is_disabled() { disabled } else { foreground }
                    },
                );
            let ours = ButtonStyle::new()
                .with_foreground_color(color.clone())
                .with_icon_color(color);
            let style = theme
                .icon_button_style
                .as_ref()
                .map_or(ours.clone(), |user| user.merge(&ours));
            Rc::new(ThemeData {
                icon_button_style: Some(style),
                ..(*theme).clone()
            })
        };
        let mut children = Vec::new();
        let leading = self.leading.clone().or_else(|| {
            if self.automatically_imply_leading.unwrap_or(true) {
                crate::drawer::implied_leading(cx)
            } else {
                None
            }
        });
        let mut actions = self.actions.clone();
        if actions.is_empty()
            && let Some(button) = crate::drawer::implied_end_action(cx)
        {
            actions.push(button);
        }
        if let Some(leading) = &leading {
            children.push(
                LayoutId::new(
                    "leading",
                    IconTheme::merge(
                        IconThemeData::new().with_color(foreground).with_size(24.0),
                        Theme {
                            data: leading_theme,
                            child: ConstrainedBox::new(BoxConstraints::tight_for(Some(LEADING_WIDTH), None))
                                .child(Center::new().child(leading.clone()))
                                .into_widget(),
                        },
                    ),
                )
                .into_widget(),
            );
        }
        if let Some(title) = &self.title {
            children.push(
                LayoutId::new(
                    "middle",
                    DefaultTextStyle::new(title_style, title.clone())
                        .soft_wrap(false)
                        .max_lines(1),
                )
                .into_widget(),
            );
        }
        if !actions.is_empty() {
            children.push(
                LayoutId::new(
                    "trailing",
                    IconTheme::merge(
                        IconThemeData::new().with_color(actions_color).with_size(24.0),
                        Row::new(actions).main_axis_size(MainAxisSize::Min),
                    ),
                )
                .into_widget(),
            );
        }
        let toolbar = CustomMultiChildLayout::new(
            ToolbarLayout {
                center_middle: self.center_title.or(at.center_title).unwrap_or(false),
                middle_spacing: self.title_spacing.or(at.title_spacing).unwrap_or(TITLE_SPACING),
                text_direction,
            },
            children,
        );
        let mut material = Material::new()
            .color(background)
            .elevation(self.elevation.or(at.elevation).unwrap_or(0.0))
            .shadow_color(at.shadow_color.unwrap_or(scheme.shadow))
            .child(SizedBox::new(f64::INFINITY, height).child(toolbar));
        if let Some(tint) = at.surface_tint_color {
            material = material.surface_tint_color(tint);
        }
        material.into_widget()
    }
}
