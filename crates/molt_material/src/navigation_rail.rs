//! Flutter's `NavigationRail`, Material 3.

use std::fmt;
use std::rc::Rc;

use molt_core::{Alignment, BoxConstraints, Color, CrossAxisAlignment, MainAxisSize};
use molt_widgets::{
    Align, BuildCx, Column, ConstrainedBox, DefaultTextStyle, EventCx, IntoWidget, Row, SizedBox,
    StatelessWidget, ValueCallback, Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::material::Material;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// Width of a navigation rail, Flutter's `_kRailWidth` (Material 3
/// `minWidth`).
pub const NAVIGATION_RAIL_WIDTH: f64 = 80.0;
/// Width of an extended navigation rail, Flutter's `minExtendedWidth`.
pub const NAVIGATION_RAIL_EXTENDED_WIDTH: f64 = 256.0;
/// Size of the indicator behind the selected icon.
pub const NAVIGATION_RAIL_INDICATOR_WIDTH: f64 = 56.0;
/// Height of the indicator.
pub const NAVIGATION_RAIL_INDICATOR_HEIGHT: f64 = 32.0;
/// Space between destinations, Flutter's `_verticalDestinationSpacingM3`.
pub const NAVIGATION_RAIL_DESTINATION_SPACING: f64 = 12.0;
/// Space between an icon and its label, Flutter's
/// `_verticalIconLabelSpacingM3`.
pub const NAVIGATION_RAIL_ICON_LABEL_SPACING: f64 = 4.0;
/// Height of a destination without a label (the indicator plus 24 of
/// padding), Flutter's `minWidth` used as the destination height.
pub const NAVIGATION_RAIL_DESTINATION_HEIGHT: f64 = 56.0;

/// Overrides for navigation rails. Flutter's `NavigationRailThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct NavigationRailThemeData {
    pub background_color: Option<Color>,
    pub indicator_color: Option<Color>,
    pub selected_icon_color: Option<Color>,
    pub unselected_icon_color: Option<Color>,
    pub selected_label_color: Option<Color>,
    pub unselected_label_color: Option<Color>,
}

/// Which destinations of a [`NavigationRail`] show their label. Flutter's
/// `NavigationRailLabelType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NavigationRailLabelType {
    /// No labels.
    #[default]
    None,
    /// Only the selected destination's.
    Selected,
    /// Every destination's.
    All,
}

/// One destination of a [`NavigationRail`]. Flutter's
/// `NavigationRailDestination`.
#[derive(Clone, Debug)]
pub struct NavigationRailDestination {
    /// The icon.
    pub icon: Widget,
    /// The icon when selected; `icon` when unset.
    pub selected_icon: Option<Widget>,
    /// The label, usually a `Text`.
    pub label: Widget,
}

impl NavigationRailDestination {
    /// A destination with `icon` and `label`.
    pub fn new<M, N>(icon: impl IntoWidget<M>, label: impl IntoWidget<N>) -> Self {
        Self {
            icon: icon.into_widget(),
            selected_icon: None,
            label: label.into_widget(),
        }
    }

    /// Sets the selected icon.
    #[must_use]
    pub fn selected_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.selected_icon = Some(icon.into_widget());
        self
    }
}

/// A vertical strip of destinations at the side of an app. Flutter's
/// `NavigationRail` with Material 3 defaults: 80 wide (256 extended) on
/// the surface color, a 56 x 32 secondary container stadium behind the
/// selected icon, label medium labels 4 below the icons, destinations 12
/// apart, an optional leading widget above them and trailing widget below.
/// The indicator does not animate.
#[derive(Clone)]
pub struct NavigationRail {
    /// The destinations.
    pub destinations: Vec<NavigationRailDestination>,
    /// The selected destination.
    pub selected_index: Option<usize>,
    /// Called with a tapped destination's index.
    pub on_destination_selected: Option<ValueCallback<usize>>,
    /// Which labels show.
    pub label_type: NavigationRailLabelType,
    /// Whether labels sit beside the icons in a 256 wide rail.
    pub extended: bool,
    /// Above the destinations, usually a floating action button.
    pub leading: Option<Widget>,
    /// Below the destinations.
    pub trailing: Option<Widget>,
    /// Fill; the theme's surface when unset.
    pub background_color: Option<Color>,
}

impl fmt::Debug for NavigationRail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NavigationRail")
            .field("destinations", &self.destinations.len())
            .field("selected_index", &self.selected_index)
            .field("label_type", &self.label_type)
            .field("extended", &self.extended)
            .finish_non_exhaustive()
    }
}

impl NavigationRail {
    /// A rail of `destinations`.
    pub fn new(destinations: impl IntoIterator<Item = NavigationRailDestination>) -> Self {
        Self {
            destinations: destinations.into_iter().collect(),
            selected_index: None,
            on_destination_selected: None,
            label_type: NavigationRailLabelType::None,
            extended: false,
            leading: None,
            trailing: None,
            background_color: None,
        }
    }

    /// Sets the selected destination.
    #[must_use]
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = Some(index);
        self
    }

    /// Sets the selection callback.
    #[must_use]
    pub fn on_destination_selected(mut self, f: impl Fn(&mut EventCx<'_>, usize) + 'static) -> Self {
        self.on_destination_selected = Some(Rc::new(f));
        self
    }

    /// Sets which labels show.
    #[must_use]
    pub fn label_type(mut self, label_type: NavigationRailLabelType) -> Self {
        self.label_type = label_type;
        self
    }

    /// Sets whether the rail is extended.
    #[must_use]
    pub fn extended(mut self, extended: bool) -> Self {
        self.extended = extended;
        self
    }

    /// Sets the leading widget.
    #[must_use]
    pub fn leading<M>(mut self, leading: impl IntoWidget<M>) -> Self {
        self.leading = Some(leading.into_widget());
        self
    }

    fn destination(&self, cx: &mut BuildCx<'_>, index: usize, d: &NavigationRailDestination) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let rt = &theme.navigation_rail_theme;
        let selected = self.selected_index == Some(index);
        let icon_color = if selected {
            rt.selected_icon_color.unwrap_or(scheme.on_secondary_container)
        } else {
            rt.unselected_icon_color.unwrap_or(scheme.on_surface_variant)
        };
        let label_color = if selected {
            rt.selected_label_color.unwrap_or(scheme.on_surface)
        } else {
            rt.unselected_label_color.unwrap_or(scheme.on_surface_variant)
        };
        let icon = if selected {
            d.selected_icon.clone().unwrap_or_else(|| d.icon.clone())
        } else {
            d.icon.clone()
        };
        let indicator = Material::new()
            .color(if selected {
                rt.indicator_color.unwrap_or(scheme.secondary_container)
            } else {
                Color::TRANSPARENT
            })
            .shape(MaterialShape::Stadium)
            .child(
                SizedBox::new(NAVIGATION_RAIL_INDICATOR_WIDTH, NAVIGATION_RAIL_INDICATOR_HEIGHT).child(
                    Align::new(Alignment::CENTER).child(IconTheme::merge(
                        IconThemeData::new().with_color(icon_color).with_size(24.0),
                        icon,
                    )),
                ),
            );
        let label = DefaultTextStyle::new(
            theme.text_theme.label_medium.clone().with_color(label_color),
            d.label.clone(),
        )
        .max_lines(1)
        .soft_wrap(false);
        let show_label = match self.label_type {
            NavigationRailLabelType::None => false,
            NavigationRailLabelType::Selected => selected,
            NavigationRailLabelType::All => true,
        };
        let half = NAVIGATION_RAIL_DESTINATION_SPACING / 2.0;
        let content = if self.extended {
            Row::new([
                SizedBox::new(NAVIGATION_RAIL_WIDTH, NAVIGATION_RAIL_DESTINATION_HEIGHT)
                    .child(Align::new(Alignment::CENTER).child(indicator))
                    .into_widget(),
                label.into_widget(),
            ])
            .into_widget()
        } else if show_label {
            Column::new([
                SizedBox::new(0.0, half).into_widget(),
                indicator.into_widget(),
                SizedBox::new(0.0, NAVIGATION_RAIL_ICON_LABEL_SPACING).into_widget(),
                label.into_widget(),
                SizedBox::new(0.0, half).into_widget(),
            ])
            .main_axis_size(MainAxisSize::Min)
            .into_widget()
        } else {
            SizedBox::new(NAVIGATION_RAIL_WIDTH, NAVIGATION_RAIL_DESTINATION_HEIGHT)
                .child(Align::new(Alignment::CENTER).child(indicator))
                .into_widget()
        };
        let width = if self.extended {
            NAVIGATION_RAIL_EXTENDED_WIDTH
        } else {
            NAVIGATION_RAIL_WIDTH
        };
        let on_selected = self.on_destination_selected.clone();
        let mut ink = InkWell::new().child(
            ConstrainedBox::new(BoxConstraints::new(width, width, 0.0, f64::INFINITY)).child(
                Align::new(if self.extended {
                    Alignment::CENTER_LEFT
                } else {
                    Alignment::CENTER
                })
                .factors(None, Some(1.0))
                .child(content),
            ),
        );
        if let Some(f) = on_selected {
            ink = ink.on_tap(move |cx| f(cx, index));
        }
        ink.into_widget()
    }
}

impl StatelessWidget for NavigationRail {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let mut children = vec![SizedBox::new(0.0, 8.0).into_widget()];
        if let Some(leading) = &self.leading {
            children.push(leading.clone());
            children.push(SizedBox::new(0.0, 8.0).into_widget());
        }
        for (i, d) in self.destinations.iter().enumerate() {
            children.push(self.destination(cx, i, d));
        }
        if let Some(trailing) = &self.trailing {
            children.push(trailing.clone());
        }
        let width = if self.extended {
            NAVIGATION_RAIL_EXTENDED_WIDTH
        } else {
            NAVIGATION_RAIL_WIDTH
        };
        Material::new()
            .color(
                self.background_color
                    .or(theme.navigation_rail_theme.background_color)
                    .unwrap_or(theme.color_scheme.surface),
            )
            .child(
                SizedBox::new(width, f64::INFINITY)
                    .child(Column::new(children).cross_axis_alignment(CrossAxisAlignment::Center)),
            )
            .into_widget()
    }
}
