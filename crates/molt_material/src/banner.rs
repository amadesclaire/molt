//! Flutter's `MaterialBanner`, Material 3. Show one with
//! [`ScaffoldMessengerHandle::show_material_banner`](crate::ScaffoldMessengerHandle::show_material_banner).

use std::time::Duration;

use molt_animation::{Curve, curves};
use molt_core::{Alignment, Color, CrossAxisAlignment, EdgeInsets, EdgeInsetsDirectional, MainAxisAlignment};
use molt_widgets::{
    Align, BuildCx, Column, DefaultTextStyle, Expanded, IntoWidget, Padding, PaddingDirectional, Row,
    StatelessWidget, Widget,
};

use crate::divider::Divider;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::material::Material;
use crate::theme::Theme;

/// How long a banner takes to come in and to go.
pub const MATERIAL_BANNER_TRANSITION_DURATION: Duration = Duration::from_millis(250);

/// Overrides for [`MaterialBanner`]s. Flutter's `MaterialBannerThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct MaterialBannerThemeData {
    pub background_color: Option<Color>,
    pub content_text_style: Option<molt_text::TextStyle>,
    pub elevation: Option<f64>,
    pub divider_color: Option<Color>,
}

/// A message across the top of the body with actions under or beside it.
/// Flutter's `MaterialBanner` with Material 3 defaults: surface container
/// low fill, body medium text, a 1 px outline variant divider at the
/// bottom when flat, actions at the end with 8 px between them.
///
/// With one action and no `force_actions_below` the actions sit on the
/// same row as the content, as in Flutter.
#[derive(Clone, Debug)]
pub struct MaterialBanner {
    /// The message, usually a `Text`.
    pub content: Widget,
    /// The buttons, usually `TextButton`s.
    pub actions: Vec<Widget>,
    /// Before the content, usually an icon.
    pub leading: Option<Widget>,
    /// Fill; the theme's surface container low when unset.
    pub background_color: Option<Color>,
    /// Elevation; 0 when unset.
    pub elevation: Option<f64>,
    /// Whether the actions go below the content even when there is one.
    pub force_actions_below: bool,
}

impl MaterialBanner {
    /// A banner showing `content` with `actions`.
    pub fn new<M>(content: impl IntoWidget<M>, actions: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            content: content.into_widget(),
            actions: actions.into_iter().collect(),
            leading: None,
            background_color: None,
            elevation: None,
            force_actions_below: false,
        }
    }

    /// Sets the leading widget.
    #[must_use]
    pub fn leading<M>(mut self, leading: impl IntoWidget<M>) -> Self {
        self.leading = Some(leading.into_widget());
        self
    }

    /// Sets the background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the elevation.
    #[must_use]
    pub fn elevation(mut self, elevation: f64) -> Self {
        self.elevation = Some(elevation);
        self
    }

    /// Puts the actions below the content.
    #[must_use]
    pub fn force_actions_below(mut self, below: bool) -> Self {
        self.force_actions_below = below;
        self
    }
}

/// Set by the scaffold around the banner it shows.
#[derive(Debug)]
pub(crate) struct BannerPresentationScope {
    pub(crate) animation: f64,
    pub(crate) child: Widget,
}

impl molt_widgets::InheritedWidget for BannerPresentationScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        (self.animation - old.animation).abs() > f64::EPSILON
    }
}

impl StatelessWidget for MaterialBanner {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let bt = &theme.banner_theme;
        let single_row = self.actions.len() == 1 && !self.force_actions_below;
        let elevation = self.elevation.or(bt.elevation).unwrap_or(0.0);
        let style = bt
            .content_text_style
            .clone()
            .unwrap_or_else(|| theme.text_theme.body_medium.clone().with_color(scheme.on_surface));
        let padding = if single_row {
            EdgeInsetsDirectional::from_steb(16.0, 2.0, 0.0, 0.0)
        } else {
            EdgeInsetsDirectional::from_steb(16.0, 24.0, 16.0, 4.0)
        };
        let mut row = Vec::new();
        if let Some(leading) = &self.leading {
            row.push(
                PaddingDirectional::new(EdgeInsetsDirectional::from_steb(0.0, 0.0, 16.0, 0.0))
                    .child(IconTheme::merge(
                        IconThemeData::new().with_color(scheme.on_surface_variant),
                        leading.clone(),
                    ))
                    .into_widget(),
            );
        }
        row.push(Expanded::new(DefaultTextStyle::new(style, self.content.clone())).into_widget());
        let actions = Padding::new(EdgeInsets::symmetric(8.0, 0.0))
            .child(
                Row::new(self.actions.clone())
                    .main_axis_alignment(MainAxisAlignment::End)
                    .spacing(8.0),
            )
            .into_widget();
        if single_row {
            row.push(actions.clone());
        }
        let mut column = vec![
            PaddingDirectional::new(padding)
                .child(Row::new(row).cross_axis_alignment(CrossAxisAlignment::Center))
                .into_widget(),
        ];
        if !single_row {
            column.push(actions);
        }
        if elevation <= 0.0 {
            column.push(
                Divider::new()
                    .height(0.0)
                    .color(bt.divider_color.unwrap_or(scheme.outline_variant))
                    .into_widget(),
            );
        }
        let banner = Material::new()
            .color(
                self.background_color
                    .or(bt.background_color)
                    .unwrap_or(scheme.surface_container_low),
            )
            .elevation(elevation)
            .shadow_color(scheme.shadow)
            .child(
                Column::new(column)
                    .main_axis_size(molt_core::MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch),
            )
            .into_widget();
        match cx.depend_on::<BannerPresentationScope>().map(|s| s.animation) {
            Some(t) => Align::new(Alignment::BOTTOM_LEFT)
                .factors(None, Some(banner_height_factor(t)))
                .child(banner)
                .into_widget(),
            None => banner,
        }
    }
}

/// The height factor of a banner at animation value `t` (fast out, slow
/// in), as Flutter's `_materialBannerHeightCurve`.
pub fn banner_height_factor(t: f64) -> f64 {
    curves::FAST_OUT_SLOW_IN.transform(t)
}
