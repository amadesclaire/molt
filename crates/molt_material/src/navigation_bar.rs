//! Flutter's `NavigationBar` and `NavigationDestination`, Material 3.

use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{
    Color, CrossAxisAlignment, MainAxisAlignment, MainAxisSize, Offset, RRect, Radius, Rect, Size,
};
use molt_paint::{Canvas, Paint};
use molt_widgets::{
    BuildCx, Center, Column, CustomPaint, CustomPainter, DefaultTextStyle, EventCx, Expanded, IntoWidget,
    Row, SizedBox, State, StatefulWidget, Text, ValueCallback, Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::material::Material;
use crate::state::{WidgetStateProperty, WidgetStates};
use crate::theme::Theme;

/// Height of a navigation bar.
pub const NAVIGATION_BAR_HEIGHT: f64 = 80.0;
/// Size of the selection indicator.
pub const NAVIGATION_INDICATOR_SIZE: Size = Size::new(64.0, 32.0);
/// How long the indicator takes to appear, Flutter's default
/// `animationDuration`.
pub const NAVIGATION_ANIMATION_DURATION: Duration = Duration::from_millis(500);

/// One destination of a [`NavigationBar`]. Flutter's
/// `NavigationDestination`.
#[derive(Clone, Debug)]
pub struct NavigationDestination {
    /// The icon.
    pub icon: Widget,
    /// The icon when selected; `icon` when unset.
    pub selected_icon: Option<Widget>,
    /// The label under the icon.
    pub label: String,
}

impl NavigationDestination {
    /// A destination with `icon` and `label`.
    pub fn new<M>(icon: impl IntoWidget<M>, label: impl Into<String>) -> Self {
        Self {
            icon: icon.into_widget(),
            selected_icon: None,
            label: label.into(),
        }
    }

    /// Sets the selected icon.
    pub fn selected_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.selected_icon = Some(icon.into_widget());
        self
    }
}

/// A bottom bar of three to five destinations, the selected one marked by
/// a pill behind its icon. Flutter's `NavigationBar` (labels always
/// shown).
#[derive(Clone)]
pub struct NavigationBar {
    /// The destinations.
    pub destinations: Vec<NavigationDestination>,
    /// Index of the selected destination.
    pub selected_index: usize,
    /// Called with the index of a tapped destination.
    pub on_destination_selected: Option<ValueCallback<usize>>,
    /// Background; the theme's surface container when unset.
    pub background_color: Option<Color>,
    /// Indicator color; the theme's secondary container when unset.
    pub indicator_color: Option<Color>,
    /// Height; 80 when unset.
    pub height: Option<f64>,
}

impl std::fmt::Debug for NavigationBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavigationBar")
            .field("destinations", &self.destinations.len())
            .field("selected_index", &self.selected_index)
            .finish_non_exhaustive()
    }
}

impl NavigationBar {
    /// A bar with `destinations`, the first selected.
    pub fn new(destinations: impl IntoIterator<Item = NavigationDestination>) -> Self {
        Self {
            destinations: destinations.into_iter().collect(),
            selected_index: 0,
            on_destination_selected: None,
            background_color: None,
            indicator_color: None,
            height: None,
        }
    }

    /// Selects a destination.
    pub fn selected_index(mut self, index: usize) -> Self {
        self.selected_index = index;
        self
    }

    /// Sets the selection callback.
    pub fn on_destination_selected(mut self, f: impl Fn(&mut EventCx<'_>, usize) + 'static) -> Self {
        self.on_destination_selected = Some(Rc::new(f));
        self
    }

    /// Sets the background.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }
}

/// The state of a [`NavigationBar`]: one selection animation and the
/// interactive states per destination.
#[derive(Debug, Default)]
pub struct NavigationBarState {
    animations: Vec<AnimationController>,
    states: Vec<WidgetStates>,
}

impl NavigationBarState {
    /// The selection animation of destination `index`, 0 to 1.
    pub fn selection(&self, index: usize) -> f64 {
        self.animations.get(index).map_or(0.0, AnimationController::value)
    }

    fn sync_len(&mut self, widget: &NavigationBar) {
        let n = widget.destinations.len();
        self.animations.truncate(n);
        self.states.truncate(n);
        while self.animations.len() < n {
            let i = self.animations.len();
            let v = if i == widget.selected_index { 1.0 } else { 0.0 };
            self.animations
                .push(AnimationController::new(NAVIGATION_ANIMATION_DURATION).with_value(v));
            self.states.push(WidgetStates::NONE);
        }
    }
}

impl StatefulWidget for NavigationBar {
    type State = NavigationBarState;

    fn create_state(&self) -> NavigationBarState {
        NavigationBarState::default()
    }
}

impl State<NavigationBar> for NavigationBarState {
    fn init_state(&mut self, widget: &NavigationBar, _cx: &mut BuildCx<'_>) {
        self.sync_len(widget);
    }

    fn did_update_widget_with_cx(&mut self, old: &NavigationBar, new: &NavigationBar, cx: &mut BuildCx<'_>) {
        self.sync_len(new);
        if old.selected_index != new.selected_index {
            for (i, controller) in self.animations.iter_mut().enumerate() {
                if i == new.selected_index {
                    controller.forward(None);
                } else {
                    // Flutter drops the old indicator at once.
                    controller.set_value(0.0);
                }
            }
            cx.start_ticker();
        }
    }

    fn on_tick(&mut self, _widget: &NavigationBar, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let mut changed = false;
        let mut animating = false;
        for controller in &mut self.animations {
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

    #[allow(clippy::too_many_lines, reason = "one table of defaults or one widget tree")]
    fn build(&mut self, widget: &NavigationBar, cx: &mut BuildCx<'_>) -> Widget {
        self.sync_len(widget);
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let nt = &theme.navigation_bar_theme;
        let indicator_color = widget
            .indicator_color
            .or(nt.indicator_color)
            .unwrap_or(scheme.secondary_container);
        let handle = cx.handle::<Self>();
        let items = widget.destinations.iter().enumerate().map(|(i, d)| {
            let selected = i == widget.selected_index;
            let states = self.states[i];
            let resolved_states = states.set(crate::WidgetState::Selected, selected);
            let label_style = nt.label_text_style.as_ref().map_or_else(
                || {
                    theme.text_theme.label_medium.clone().with_color(if selected {
                        scheme.on_surface
                    } else {
                        scheme.on_surface_variant
                    })
                },
                |p| p.resolve(resolved_states),
            );
            let icon_data = nt.icon_theme.as_ref().map_or_else(
                || {
                    IconThemeData::new().with_size(24.0).with_color(if selected {
                        scheme.on_secondary_container
                    } else {
                        scheme.on_surface_variant
                    })
                },
                |p| p.resolve(resolved_states),
            );
            let overlay_base = if selected {
                scheme.on_surface
            } else {
                scheme.on_surface_variant
            };
            let overlay = if states.is_pressed() {
                overlay_base.scale_alpha(0.1)
            } else if states.is_hovered() {
                overlay_base.scale_alpha(0.08)
            } else if states.is_focused() {
                overlay_base.scale_alpha(0.1)
            } else {
                Color::TRANSPARENT
            };
            let icon = if selected {
                d.selected_icon.clone().unwrap_or_else(|| d.icon.clone())
            } else {
                d.icon.clone()
            };
            let indicator = CustomPaint::new(IndicatorPainter {
                t: self.animations[i].value(),
                color: indicator_color,
                overlay,
            })
            .child(
                SizedBox::new(NAVIGATION_INDICATOR_SIZE.width, NAVIGATION_INDICATOR_SIZE.height)
                    .child(Center::new().child(IconTheme::merge(icon_data, icon))),
            );
            let column = Column::new([
                indicator.into_widget(),
                SizedBox::new(0.0, 4.0).into_widget(),
                DefaultTextStyle::new(label_style, Text::new(d.label.clone()))
                    .max_lines(1)
                    .into_widget(),
            ])
            .main_axis_size(MainAxisSize::Max)
            .main_axis_alignment(MainAxisAlignment::Center)
            .cross_axis_alignment(CrossAxisAlignment::Center);
            let mut ink = InkWell::new().child(SizedBox::new(f64::INFINITY, f64::INFINITY).child(column));
            ink.overlay_color = Some(WidgetStateProperty::all(Color::TRANSPARENT));
            ink.splash_color = Some(Color::TRANSPARENT);
            if let Some(f) = widget.on_destination_selected.clone() {
                ink.on_tap = Some(Rc::new(move |cx: &mut EventCx<'_>| f(cx, i)));
            }
            ink.on_states_changed = Some(Rc::new(move |cx: &mut EventCx<'_>, s: WidgetStates| {
                handle.set_state(cx, |state| {
                    if let Some(slot) = state.states.get_mut(i) {
                        *slot = s;
                    }
                });
            }));
            Expanded::new(ink).into_widget()
        });
        let row = Row::new(items.collect::<Vec<_>>());
        let height = widget.height.or(nt.height).unwrap_or(NAVIGATION_BAR_HEIGHT);
        let mut material = Material::new()
            .color(
                widget
                    .background_color
                    .or(nt.background_color)
                    .unwrap_or(scheme.surface_container),
            )
            .elevation(nt.elevation.unwrap_or(3.0))
            .shadow_color(nt.shadow_color.unwrap_or(Color::TRANSPARENT))
            .child(SizedBox::new(f64::INFINITY, height).child(row));
        if let Some(tint) = nt.surface_tint_color {
            material = material.surface_tint_color(tint);
        }
        material.into_widget()
    }
}

/// Paints the selection pill, growing from the middle as `t` goes from 0
/// to 1, and the state layer over it. Flutter's `NavigationIndicator`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndicatorPainter {
    /// The selection animation.
    pub t: f64,
    /// Pill color.
    pub color: Color,
    /// State layer color.
    pub overlay: Color,
}

impl IndicatorPainter {
    /// The pill's rectangle at `t` in a box of `size`, or `None` while it
    /// is invisible.
    pub fn pill(size: Size, t: f64) -> Option<Rect> {
        if t <= 0.0 {
            return None;
        }
        let scale = 0.4 + 0.6 * curves::FAST_OUT_SLOW_IN.transform(t);
        Some(Rect::from_center(size.center(), size.width * scale, size.height))
    }
}

impl CustomPainter for IndicatorPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let radius = Radius::circular(size.height / 2.0);
        if let Some(rect) = Self::pill(size, self.t) {
            #[allow(clippy::cast_possible_truncation)]
            let alpha = (self.t * 3.0).min(1.0) as f32;
            canvas.draw_rrect(
                RRect::from_rect_and_radius(rect, radius),
                &Paint::fill(self.color.scale_alpha(alpha)),
            );
        }
        if self.overlay.a > 0.0 {
            let full = Rect::from_origin_size(Offset::ZERO, size);
            canvas.draw_rrect(
                RRect::from_rect_and_radius(full, radius),
                &Paint::fill(self.overlay),
            );
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}
