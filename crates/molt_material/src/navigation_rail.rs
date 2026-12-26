//! Flutter's `NavigationRail`, Material 3.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{
    Alignment, BoxConstraints, Color, CrossAxisAlignment, MainAxisSize, Offset, RRect, Radius, Rect, Size,
};
use molt_paint::{Canvas, Paint};
use molt_widgets::{
    Align, BuildCx, Column, ConstrainedBox, CustomPaint, CustomPainter, DefaultTextStyle, EventCx,
    IntoWidget, Row, SizedBox, State, StatefulWidget, ValueCallback, Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::material::Material;
use crate::theme::Theme;

/// How long a rail destination's selection animates, Flutter's
/// `kThemeAnimationDuration` for the rail's destination controllers.
pub const NAVIGATION_RAIL_SELECTION_DURATION: Duration = Duration::from_millis(200);
/// How long the rail indicator fades in or out, Flutter's 100 ms
/// `_SelectableAnimatedBuilder` in `NavigationIndicator`.
pub const NAVIGATION_RAIL_INDICATOR_FADE_DURATION: Duration = Duration::from_millis(100);

/// The horizontal scale of a navigation indicator at selection animation
/// value `t`: 0 while dismissed, then from 40 % to full width along
/// Flutter's `easeInOutCubicEmphasized`, as `NavigationIndicator`.
pub fn navigation_indicator_scale(t: f64) -> f64 {
    if t <= 0.0 {
        0.0
    } else {
        0.4 + 0.6 * curves::EASE_IN_OUT_CUBIC_EMPHASIZED.transform(t.min(1.0))
    }
}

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
///
/// When the selection changes, the new destination's indicator grows from
/// 40 % of its width to full ([`navigation_indicator_scale`]) over 200 ms
/// and fades in over 100 ms, while the old one shrinks back and fades out,
/// as Flutter's `NavigationIndicator`. Labels shown only when selected
/// appear at once (Flutter fades them in).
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

    fn destination(
        &self,
        cx: &mut BuildCx<'_>,
        index: usize,
        d: &NavigationRailDestination,
        painter: RailIndicatorPainter,
    ) -> Widget {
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
        let indicator = CustomPaint::new(painter).child(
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

/// The state of a [`NavigationRail`]: a selection and a fade animation per
/// destination.
#[derive(Debug, Default)]
pub struct NavigationRailState {
    selection: Vec<AnimationController>,
    fade: Vec<AnimationController>,
}

impl NavigationRailState {
    /// The selection animation of destination `index`, 0 to 1.
    pub fn selection(&self, index: usize) -> f64 {
        self.selection.get(index).map_or(0.0, AnimationController::value)
    }

    /// The indicator opacity of destination `index`, 0 to 1.
    pub fn indicator_opacity(&self, index: usize) -> f64 {
        self.fade.get(index).map_or(0.0, AnimationController::value)
    }

    fn sync_len(&mut self, widget: &NavigationRail) {
        let n = widget.destinations.len();
        self.selection.truncate(n);
        self.fade.truncate(n);
        while self.selection.len() < n {
            let v = if widget.selected_index == Some(self.selection.len()) {
                1.0
            } else {
                0.0
            };
            self.selection
                .push(AnimationController::new(NAVIGATION_RAIL_SELECTION_DURATION).with_value(v));
            self.fade
                .push(AnimationController::new(NAVIGATION_RAIL_INDICATOR_FADE_DURATION).with_value(v));
        }
    }
}

impl StatefulWidget for NavigationRail {
    type State = NavigationRailState;

    fn create_state(&self) -> NavigationRailState {
        NavigationRailState::default()
    }
}

impl State<NavigationRail> for NavigationRailState {
    fn init_state(&mut self, widget: &NavigationRail, _cx: &mut BuildCx<'_>) {
        self.sync_len(widget);
    }

    fn did_update_widget_with_cx(
        &mut self,
        old: &NavigationRail,
        new: &NavigationRail,
        cx: &mut BuildCx<'_>,
    ) {
        self.sync_len(new);
        if old.selected_index == new.selected_index {
            return;
        }
        for (i, (selection, fade)) in self.selection.iter_mut().zip(&mut self.fade).enumerate() {
            if new.selected_index == Some(i) {
                selection.forward(None);
                fade.forward(None);
            } else if old.selected_index == Some(i) {
                selection.reverse(None);
                fade.reverse(None);
            }
        }
        cx.start_ticker();
    }

    fn on_tick(&mut self, _widget: &NavigationRail, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let mut changed = false;
        let mut animating = false;
        for controller in self.selection.iter_mut().chain(&mut self.fade) {
            let r = controller.tick(elapsed);
            changed |= r.changed;
            animating |= r.animating;
        }
        if changed {
            cx.mark_needs_build();
        }
        if !animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &NavigationRail, cx: &mut BuildCx<'_>) -> Widget {
        self.sync_len(widget);
        let theme = Theme::of(cx);
        let mut children = vec![SizedBox::new(0.0, 8.0).into_widget()];
        if let Some(leading) = &widget.leading {
            children.push(leading.clone());
            children.push(SizedBox::new(0.0, 8.0).into_widget());
        }
        for (i, d) in widget.destinations.iter().enumerate() {
            let indicator = RailIndicatorPainter {
                scale: navigation_indicator_scale(self.selection(i)),
                opacity: self.indicator_opacity(i),
                color: theme
                    .navigation_rail_theme
                    .indicator_color
                    .unwrap_or(theme.color_scheme.secondary_container),
            };
            children.push(widget.destination(cx, i, d, indicator));
        }
        if let Some(trailing) = &widget.trailing {
            children.push(trailing.clone());
        }
        let width = if widget.extended {
            NAVIGATION_RAIL_EXTENDED_WIDTH
        } else {
            NAVIGATION_RAIL_WIDTH
        };
        Material::new()
            .color(
                widget
                    .background_color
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

/// Paints a rail destination's stadium indicator, scaled horizontally
/// about its center and faded.
#[derive(Clone, Debug, PartialEq)]
struct RailIndicatorPainter {
    scale: f64,
    opacity: f64,
    color: Color,
}

impl CustomPainter for RailIndicatorPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        if self.scale <= 0.0 || self.opacity <= 0.0 {
            return;
        }
        let rect = Rect::from_center(
            Offset::new(size.width / 2.0, size.height / 2.0),
            size.width * self.scale,
            size.height,
        );
        #[allow(clippy::cast_possible_truncation, reason = "an opacity")]
        let alpha = self.opacity as f32;
        canvas.draw_rrect(
            RRect::from_rect_and_radius(rect, Radius::circular(size.height / 2.0)),
            &Paint::fill(self.color.scale_alpha(alpha)),
        );
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}
