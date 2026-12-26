//! Flutter's `Tooltip`, Material 3 (desktop metrics).

use std::fmt;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{BoxConstraints, Color, EdgeInsets, Offset, Rect, Size};
use molt_widgets::{
    BuildCx, CustomSingleChildLayout, DefaultTextStyle, EventCx, FadeTransition, GestureDetector,
    HitTestBehavior, IgnorePointer, IntoWidget, MouseRegion, OverlayPortal, OverlayPortalController, Padding,
    SingleChildLayoutDelegate, State, StateHandle, StatefulWidget, Text, Widget,
};

use crate::material::Material;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// How long a tooltip takes to fade in, Flutter's `_fadeInDuration`.
pub const TOOLTIP_FADE_IN_DURATION: Duration = Duration::from_millis(150);
/// How long it takes to fade out, Flutter's `_fadeOutDuration`.
pub const TOOLTIP_FADE_OUT_DURATION: Duration = Duration::from_millis(75);
/// How long a tooltip stays after a long press ends, Flutter's
/// `_defaultShowDuration`.
pub const TOOLTIP_SHOW_DURATION: Duration = Duration::from_millis(1500);
/// How long a tooltip stays after the mouse leaves, Flutter's
/// `_defaultHoverExitDuration`.
pub const TOOLTIP_EXIT_DURATION: Duration = Duration::from_millis(100);
/// Distance from the child's center to the tooltip, Flutter's
/// `_defaultVerticalOffset`.
pub const TOOLTIP_VERTICAL_OFFSET: f64 = 24.0;
/// The space a tooltip keeps from the overlay's edges, the default margin
/// of Flutter's `positionDependentBox`.
pub const TOOLTIP_SCREEN_MARGIN: f64 = 10.0;
/// The least height of a tooltip on desktop.
pub const TOOLTIP_MIN_HEIGHT: f64 = 24.0;

/// Overrides for tooltips. Flutter's `TooltipThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct TooltipThemeData {
    pub background_color: Option<Color>,
    pub text_style: Option<molt_text::TextStyle>,
    pub padding: Option<EdgeInsets>,
    pub vertical_offset: Option<f64>,
    pub prefer_below: Option<bool>,
    pub wait_duration: Option<Duration>,
    pub show_duration: Option<Duration>,
    pub exit_duration: Option<Duration>,
}

/// Where a tooltip of `child_size` goes in an overlay of `size` for a
/// child centered at `target`: below it by `vertical_offset` when it fits
/// there or above (as `prefer_below` says when both or neither fit),
/// centered across and kept `margin` from the edges. Flutter's
/// `positionDependentBox`.
pub fn position_dependent_box(
    size: Size,
    child_size: Size,
    target: Offset,
    vertical_offset: f64,
    prefer_below: bool,
    margin: f64,
) -> Offset {
    let fits_below = target.dy + vertical_offset + child_size.height <= size.height - margin;
    let fits_above = target.dy - vertical_offset - child_size.height >= margin;
    let below = if fits_above == fits_below {
        prefer_below
    } else {
        fits_below
    };
    let y = if below {
        (target.dy + vertical_offset).min(size.height - margin)
    } else {
        (target.dy - vertical_offset - child_size.height).max(margin)
    };
    let flexible = size.width - child_size.width;
    let x = if flexible <= 2.0 * margin {
        flexible / 2.0
    } else {
        (target.dx - child_size.width / 2.0).clamp(margin, flexible - margin)
    };
    Offset::new(x, y)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TooltipPositionDelegate {
    target: Offset,
    vertical_offset: f64,
    prefer_below: bool,
}

impl SingleChildLayoutDelegate for TooltipPositionDelegate {
    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        constraints.loosen()
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        position_dependent_box(
            size,
            child_size,
            self.target,
            self.vertical_offset,
            self.prefer_below,
            TOOLTIP_SCREEN_MARGIN,
        )
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// A label that shows next to its child on hover (after
/// `wait_duration`) and on long press. Flutter's `Tooltip` with Material 3
/// desktop defaults: inverse surface box rounded by 4, at least 24 tall,
/// padded 8 across and 4 down, body small text; it fades in over 150 ms
/// and out over 75 ms, 100 ms after the mouse leaves or 1.5 s after a long
/// press ends.
#[derive(Clone, Debug)]
pub struct Tooltip {
    /// The text shown.
    pub message: String,
    /// The widget the tooltip is for.
    pub child: Widget,
    /// Whether it goes below the child when it fits both ways; true when
    /// unset.
    pub prefer_below: Option<bool>,
    /// Distance from the child's center; 24 when unset.
    pub vertical_offset: Option<f64>,
    /// How long the mouse rests before it shows; at once when unset.
    pub wait_duration: Option<Duration>,
    /// How long it stays after a long press; 1.5 s when unset.
    pub show_duration: Option<Duration>,
    /// How long it stays after the mouse leaves; 100 ms when unset.
    pub exit_duration: Option<Duration>,
}

impl Tooltip {
    /// A tooltip saying `message` for `child`.
    pub fn new<M>(message: impl Into<String>, child: impl IntoWidget<M>) -> Self {
        Self {
            message: message.into(),
            child: child.into_widget(),
            prefer_below: None,
            vertical_offset: None,
            wait_duration: None,
            show_duration: None,
            exit_duration: None,
        }
    }

    /// Sets whether it prefers going below.
    #[must_use]
    pub fn prefer_below(mut self, below: bool) -> Self {
        self.prefer_below = Some(below);
        self
    }

    /// Sets the hover wait.
    #[must_use]
    pub fn wait_duration(mut self, duration: Duration) -> Self {
        self.wait_duration = Some(duration);
        self
    }

    /// Sets how long it stays after a long press.
    #[must_use]
    pub fn show_duration(mut self, duration: Duration) -> Self {
        self.show_duration = Some(duration);
        self
    }
}

/// A delay counted on the state's ticker, started at its first tick.
#[derive(Clone, Copy, Debug)]
struct Timer {
    delay: Duration,
    start: Option<Duration>,
}

impl Timer {
    fn new(delay: Duration) -> Self {
        Self { delay, start: None }
    }

    /// Whether the delay has run out at `now`.
    fn fired(&mut self, now: Duration) -> bool {
        let start = *self.start.get_or_insert(now);
        now.saturating_sub(start) >= self.delay
    }
}

/// The state of a [`Tooltip`].
pub struct TooltipState {
    controller: AnimationController,
    portal: OverlayPortalController,
    show_timer: Option<Timer>,
    hide_timer: Option<Timer>,
    /// The child's center in the overlay, measured when shown.
    target: Offset,
}

impl fmt::Debug for TooltipState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TooltipState")
            .field("value", &self.controller.value())
            .finish_non_exhaustive()
    }
}

impl TooltipState {
    /// The fade value, 0 hidden to 1 shown.
    pub fn value(&self) -> f64 {
        self.controller.value()
    }

    /// Whether the tooltip is shown or fading.
    pub fn is_visible(&self) -> bool {
        self.controller.value() > 0.0 || self.controller.is_animating()
    }

    fn needs_ticks(&self) -> bool {
        self.controller.is_animating() || self.show_timer.is_some() || self.hide_timer.is_some()
    }
}

impl StatefulWidget for Tooltip {
    type State = TooltipState;

    fn create_state(&self) -> TooltipState {
        TooltipState {
            controller: AnimationController::new(TOOLTIP_FADE_IN_DURATION)
                .with_reverse_duration(TOOLTIP_FADE_OUT_DURATION),
            portal: OverlayPortalController::new(),
            show_timer: None,
            hide_timer: None,
            target: Offset::ZERO,
        }
    }
}

/// Measures the child (the element `element`) and shows the tooltip.
fn show_now(cx: &mut EventCx<'_>, state: StateHandle<TooltipState>, element: molt_widgets::ElementId) {
    let owner = cx.owner();
    let rect = owner
        .render_object_of(element)
        .and_then(|id| owner.render_tree().global_rect(id))
        .unwrap_or(Rect::ZERO);
    let portal = state.read(cx, |s| s.portal);
    state.set_state(cx, |s| {
        s.target = rect.center();
        s.show_timer = None;
        s.hide_timer = None;
        s.controller.forward(None);
    });
    if let Some(portal) = portal {
        portal.show(cx);
    }
    state.start_ticker(cx);
}

fn schedule(
    cx: &mut EventCx<'_>,
    state: StateHandle<TooltipState>,
    show: Option<Duration>,
    hide: Option<Duration>,
) {
    state.set_state(cx, |s| {
        s.show_timer = show.map(Timer::new);
        s.hide_timer = hide.map(Timer::new);
    });
    state.start_ticker(cx);
}

impl State<Tooltip> for TooltipState {
    fn on_tick(&mut self, _widget: &Tooltip, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let tick = self.controller.tick(elapsed);
        let mut changed = tick.changed;
        let mut finished_hiding = tick
            .status_changed
            .is_some_and(molt_animation::AnimationStatus::is_dismissed);
        if let Some(timer) = &mut self.show_timer
            && timer.fired(elapsed)
        {
            self.show_timer = None;
            let element = cx.element();
            let handle = cx.handle::<TooltipState>();
            cx.add_post_build_callback(move |cx| show_now(cx, handle, element));
        }
        if let Some(timer) = &mut self.hide_timer
            && timer.fired(elapsed)
        {
            self.hide_timer = None;
            self.controller.reverse(None);
            let tick = self.controller.tick(elapsed);
            finished_hiding |= tick
                .status_changed
                .is_some_and(molt_animation::AnimationStatus::is_dismissed);
            changed = true;
        }
        if finished_hiding {
            let portal = self.portal;
            cx.add_post_build_callback(move |cx| portal.hide(cx));
        }
        if changed {
            cx.mark_needs_build();
        }
        if !self.needs_ticks() {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &Tooltip, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let tt = &theme.tooltip_theme;
        let scheme = &theme.color_scheme;
        let element = cx.element();
        let handle = cx.handle::<TooltipState>();
        let wait = widget
            .wait_duration
            .or(tt.wait_duration)
            .unwrap_or(Duration::ZERO);
        let show_duration = widget
            .show_duration
            .or(tt.show_duration)
            .unwrap_or(TOOLTIP_SHOW_DURATION);
        let exit = widget
            .exit_duration
            .or(tt.exit_duration)
            .unwrap_or(TOOLTIP_EXIT_DURATION);
        let style = tt.text_style.clone().unwrap_or_else(|| {
            theme
                .text_theme
                .body_small
                .clone()
                .with_color(scheme.on_inverse_surface)
        });
        let background = tt.background_color.unwrap_or(scheme.inverse_surface);
        let padding = tt.padding.unwrap_or(EdgeInsets::symmetric(8.0, 4.0));
        let delegate = TooltipPositionDelegate {
            target: self.target,
            vertical_offset: widget
                .vertical_offset
                .or(tt.vertical_offset)
                .unwrap_or(TOOLTIP_VERTICAL_OFFSET),
            prefer_below: widget.prefer_below.or(tt.prefer_below).unwrap_or(true),
        };
        let opacity = curves::FAST_OUT_SLOW_IN.transform(self.controller.value());
        let message = widget.message.clone();
        let overlay = move |_cx: &mut BuildCx<'_>| {
            let label = Material::new()
                .color(background)
                .shape(MaterialShape::rounded(4.0))
                .child(
                    molt_widgets::ConstrainedBox::new(BoxConstraints::new(
                        0.0,
                        f64::INFINITY,
                        TOOLTIP_MIN_HEIGHT,
                        f64::INFINITY,
                    ))
                    .child(
                        Padding::new(padding).child(
                            molt_widgets::Align::new(molt_core::Alignment::CENTER)
                                .factors(Some(1.0), Some(1.0))
                                .child(DefaultTextStyle::new(style.clone(), Text::new(message.clone()))),
                        ),
                    ),
                );
            CustomSingleChildLayout::new(delegate)
                .child(IgnorePointer {
                    ignoring: true,
                    child: Some(FadeTransition::new(opacity).child(label).into_widget()),
                })
                .into_widget()
        };
        let child = MouseRegion::new()
            .opaque(false)
            .on_enter(move |cx, _| {
                let visible = handle.read(cx, TooltipState::is_visible).unwrap_or(false);
                if visible {
                    handle.set_state(cx, |s| {
                        s.hide_timer = None;
                        s.controller.forward(None);
                    });
                    handle.start_ticker(cx);
                } else if wait.is_zero() {
                    show_now(cx, handle, element);
                } else {
                    schedule(cx, handle, Some(wait), None);
                }
            })
            .on_exit(move |cx, _| schedule(cx, handle, None, Some(exit)))
            .child(
                GestureDetector::new()
                    .behavior(HitTestBehavior::Opaque)
                    .on_long_press(move |cx| show_now(cx, handle, element))
                    .on_long_press_up(move |cx| schedule(cx, handle, None, Some(show_duration)))
                    .child(widget.child.clone()),
            );
        OverlayPortal::new(self.portal, overlay, child).into_widget()
    }
}
