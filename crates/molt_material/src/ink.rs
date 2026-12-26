//! Ink: state layers and ripples. Flutter's `InkWell`, `InkResponse`,
//! `InkHighlight` and `InkRipple`.
//!
//! Flutter draws ink on the nearest `Material` through ink features. Here
//! an [`InkWell`] paints its own ink behind its child, clipped to its
//! shape, which looks the same for the usual case of an ink well directly
//! inside a Material.

use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, Interval, curves};
use molt_core::{Color, Offset, Rect, Size};
use molt_paint::{BorderSide, Canvas, Paint};
use molt_widgets::{
    ActivateIntent, BuildCx, Callback, CustomPaint, CustomPainter, EventCx, FocusHandle,
    FocusableActionDetector, GestureDetector, HitTestBehavior, IntoWidget, MouseCursor, SizedBox, State,
    StateHandle, StatefulWidget, TapDownDetails, ValueCallback, Widget,
};

use crate::shape::MaterialShape;
use crate::state::{WidgetState, WidgetStateProperty, WidgetStates};
use crate::theme::Theme;

/// How long an unconfirmed ripple takes to grow, Flutter's
/// `_kUnconfirmedRippleDuration`.
pub const UNCONFIRMED_RIPPLE_DURATION: Duration = Duration::from_secs(1);
/// Ripple fade-in, Flutter's `_kFadeInDuration`.
pub const RIPPLE_FADE_IN_DURATION: Duration = Duration::from_millis(75);
/// Ripple growth after confirmation, Flutter's `_kRadiusDuration`.
pub const RIPPLE_RADIUS_DURATION: Duration = Duration::from_millis(225);
/// Ripple fade-out after confirmation, Flutter's `_kFadeOutDuration`.
pub const RIPPLE_FADE_OUT_DURATION: Duration = Duration::from_millis(375);
/// Ripple fade-out after cancellation, Flutter's `_kCancelDuration`.
pub const RIPPLE_CANCEL_DURATION: Duration = Duration::from_millis(75);
/// Fade of the pressed and focus highlights.
pub const HIGHLIGHT_FADE_DURATION: Duration = Duration::from_millis(200);
/// Fade of the hover highlight, Flutter's default `hoverDuration`.
pub const HOVER_FADE_DURATION: Duration = Duration::from_millis(50);

/// One ripple.
#[derive(Debug)]
struct Ripple {
    /// Where it started, in local coordinates; `None` for the center.
    origin: Option<Offset>,
    color: Color,
    radius: AnimationController,
    fade_in: AnimationController,
    fade_out: AnimationController,
}

impl Ripple {
    fn new(origin: Option<Offset>, color: Color) -> Self {
        let mut radius = AnimationController::new(UNCONFIRMED_RIPPLE_DURATION);
        radius.forward(None);
        let mut fade_in = AnimationController::new(RIPPLE_FADE_IN_DURATION);
        fade_in.forward(None);
        Self {
            origin,
            color,
            radius,
            fade_in,
            fade_out: AnimationController::new(RIPPLE_FADE_OUT_DURATION),
        }
    }

    fn confirm(&mut self) {
        self.radius.duration = RIPPLE_RADIUS_DURATION;
        self.radius.forward(None);
        self.fade_in.forward(None);
        self.fade_out
            .animate_to(1.0, Some(RIPPLE_FADE_OUT_DURATION), curves::LINEAR);
    }

    fn cancel(&mut self) {
        self.fade_in.stop();
        let fade_out_value = 1.0 - self.fade_in.value();
        self.fade_out.set_value(fade_out_value);
        if fade_out_value < 1.0 {
            self.fade_out
                .animate_to(1.0, Some(RIPPLE_CANCEL_DURATION), curves::LINEAR);
        }
    }

    fn tick(&mut self, elapsed: Duration) -> (bool, bool) {
        let a = self.radius.tick(elapsed);
        let b = self.fade_in.tick(elapsed);
        let c = self.fade_out.tick(elapsed);
        (
            a.changed || b.changed || c.changed,
            a.animating || b.animating || c.animating,
        )
    }

    fn is_done(&self) -> bool {
        self.fade_out.is_completed()
    }

    /// The alpha factor (0 to 1) of the ripple color now.
    fn alpha(&self) -> f64 {
        if self.fade_in.is_animating() {
            self.fade_in.value()
        } else {
            1.0 - Interval::new(
                RIPPLE_RADIUS_DURATION.as_secs_f64() / RIPPLE_FADE_OUT_DURATION.as_secs_f64(),
                1.0,
            )
            .transform(self.fade_out.value())
        }
    }

    fn snapshot(&self) -> RipplePaint {
        #[allow(clippy::cast_possible_truncation)]
        let alpha = self.alpha() as f32;
        RipplePaint {
            origin: self.origin,
            progress: curves::EASE.transform(self.radius.value()),
            color: self.color.scale_alpha(alpha),
        }
    }
}

/// A ripple as it is painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RipplePaint {
    /// Where it started; `None` for the center.
    pub origin: Option<Offset>,
    /// Eased radius progress, 0 to 1.
    pub progress: f64,
    /// Color with the current alpha.
    pub color: Color,
}

impl RipplePaint {
    /// The ripple's target radius in a box of `size`: half the box's
    /// diagonal, Flutter's `InkRipple` `_getTargetRadius`.
    pub fn target_radius(size: Size) -> f64 {
        size.width.hypot(size.height) / 2.0
    }

    /// The circle (center, radius) painted for a box of `size`. The center
    /// moves from the origin to the box center and the radius grows from
    /// 30% of the target radius to the target plus 5, as in `InkRipple`.
    pub fn circle(&self, size: Size, radius: Option<f64>) -> (Offset, f64) {
        let target = radius.unwrap_or_else(|| Self::target_radius(size));
        let center = size.center();
        let origin = self.origin.unwrap_or(center);
        let c = Offset::lerp(origin, center, self.progress);
        let r = target * 0.3 + (target + 5.0 - target * 0.3) * self.progress;
        (c, r)
    }
}

/// Paints the highlights and ripples of an [`InkWell`].
#[derive(Clone, Debug, PartialEq)]
pub struct InkPainter {
    /// The ink's outline.
    pub shape: MaterialShape,
    /// Highlight colors with their current alpha, painted in order.
    pub highlights: Vec<Color>,
    /// Ripples, oldest first.
    pub ripples: Vec<RipplePaint>,
    /// Fixed ripple radius, or `None` for the box's half diagonal.
    pub radius: Option<f64>,
    /// A ring drawn inside the outline while focused.
    pub focus_ring: Option<BorderSide>,
}

impl CustomPainter for InkPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        let visible =
            self.highlights.iter().any(|c| c.a > 0.0) || self.ripples.iter().any(|r| r.color.a > 0.0);
        if visible {
            canvas.save();
            match self.shape.rrect(rect) {
                Some(rounded) => canvas.clip_rrect(rounded),
                None => canvas.clip_path(&self.shape.path(rect)),
            }
            for &color in &self.highlights {
                if color.a > 0.0 {
                    match self.shape.rrect(rect) {
                        Some(rounded) => canvas.draw_rrect(rounded, &Paint::fill(color)),
                        None => canvas.draw_oval(MaterialShape::circle(rect), &Paint::fill(color)),
                    }
                }
            }
            for ripple in &self.ripples {
                if ripple.color.a > 0.0 {
                    let (center, radius) = ripple.circle(size, self.radius);
                    canvas.draw_circle(center, radius, &Paint::fill(ripple.color));
                }
            }
            canvas.restore();
        }
        if let Some(side) = self.focus_ring
            && side.is_visible()
        {
            let inner = rect.deflate(side.width / 2.0);
            let paint = Paint::stroke(side.color, side.width);
            match self.shape.rrect(inner) {
                Some(rounded) => canvas.draw_rrect(rounded, &paint),
                None => canvas.draw_oval(MaterialShape::circle(inner), &paint),
            }
        }
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

/// A rectangular area that responds to touch with ink: a ripple from the
/// touch point and state layers for hover, focus and press. Flutter's
/// `InkWell`. With [`InkWell::circle`] it is Flutter's `InkResponse` with a
/// circular highlight that fills the box.
///
/// Keyboard: when focused, the `ActivateIntent` (Enter and Space with the
/// default shortcuts) runs `on_tap` and plays a ripple from the center.
#[derive(Clone, Default)]
pub struct InkWell {
    /// The content.
    pub child: Option<Widget>,
    /// Called on a tap.
    pub on_tap: Option<Callback>,
    /// Called when a tap starts.
    pub on_tap_down: Option<ValueCallback<TapDownDetails>>,
    /// Called when a started tap is cancelled.
    pub on_tap_cancel: Option<Callback>,
    /// Called on a long press.
    pub on_long_press: Option<Callback>,
    /// Called when the pointer enters (true) or leaves (false).
    pub on_hover: Option<ValueCallback<bool>>,
    /// Called when keyboard focus is gained or lost.
    pub on_focus_change: Option<ValueCallback<bool>>,
    /// Called with the new hovered, focused and pressed states whenever one
    /// of them changes. Flutter's `statesController` listeners.
    pub on_states_changed: Option<ValueCallback<WidgetStates>>,
    /// State layer and ripple color per state (`Pressed` gives the ripple
    /// color), overriding the single colors below.
    pub overlay_color: Option<WidgetStateProperty<Color>>,
    /// Ripple color.
    pub splash_color: Option<Color>,
    /// Pressed state layer color.
    pub highlight_color: Option<Color>,
    /// Hover state layer color.
    pub hover_color: Option<Color>,
    /// Focus state layer color.
    pub focus_color: Option<Color>,
    /// Outline of the highlights and the clip of the ripples.
    pub shape: MaterialShape,
    /// Fixed ripple radius.
    pub radius: Option<f64>,
    /// A ring drawn inside the outline while focused.
    pub focus_ring: Option<BorderSide>,
    /// Uses this node for focus.
    pub focus_node: Option<FocusHandle>,
    /// Requests focus when first built.
    pub autofocus: bool,
    /// Whether the ink well can take focus (when enabled).
    pub can_request_focus: bool,
    /// Mouse cursor when enabled.
    pub mouse_cursor: MouseCursor,
}

impl std::fmt::Debug for InkWell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InkWell")
            .field("enabled", &self.enabled())
            .field("shape", &self.shape)
            .finish_non_exhaustive()
    }
}

impl InkWell {
    /// An ink well with no callbacks (disabled) and no child.
    pub fn new() -> Self {
        Self {
            can_request_focus: true,
            mouse_cursor: MouseCursor::Click,
            ..Self::default()
        }
    }

    /// An ink well whose highlight is the circle filling its box. Flutter's
    /// `InkResponse` (with `highlightShape: BoxShape.circle`).
    pub fn circle() -> Self {
        Self {
            shape: MaterialShape::Circle,
            ..Self::new()
        }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the tap callback.
    pub fn on_tap(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_tap = Some(Rc::new(f));
        self
    }

    /// Sets the long press callback.
    pub fn on_long_press(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_long_press = Some(Rc::new(f));
        self
    }

    /// Sets the hover callback.
    pub fn on_hover(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_hover = Some(Rc::new(f));
        self
    }

    /// Sets the states callback.
    pub fn on_states_changed(mut self, f: impl Fn(&mut EventCx<'_>, WidgetStates) + 'static) -> Self {
        self.on_states_changed = Some(Rc::new(f));
        self
    }

    /// Sets the overlay color property.
    pub fn overlay_color(mut self, color: WidgetStateProperty<Color>) -> Self {
        self.overlay_color = Some(color);
        self
    }

    /// Sets the ripple color.
    pub fn splash_color(mut self, color: Color) -> Self {
        self.splash_color = Some(color);
        self
    }

    /// Sets the shape.
    pub fn shape(mut self, shape: MaterialShape) -> Self {
        self.shape = shape;
        self
    }

    /// Sets the focus node.
    pub fn focus_node(mut self, node: FocusHandle) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Requests focus when first built.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Sets the focus ring.
    pub fn focus_ring(mut self, side: BorderSide) -> Self {
        self.focus_ring = Some(side);
        self
    }

    /// Whether any gesture callback is set.
    pub fn enabled(&self) -> bool {
        self.on_tap.is_some() || self.on_long_press.is_some() || self.on_tap_down.is_some()
    }
}

/// The highlight kinds, in paint order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HighlightKind {
    Hover,
    Focus,
    Pressed,
}

const KINDS: [HighlightKind; 3] = [HighlightKind::Hover, HighlightKind::Focus, HighlightKind::Pressed];

/// The colors an ink well resolved at its last build.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct InkColors {
    hover: Color,
    focus: Color,
    pressed: Color,
    splash: Color,
}

/// The state of an [`InkWell`].
#[derive(Debug)]
pub struct InkWellState {
    states: WidgetStates,
    highlights: [AnimationController; 3],
    ripples: Vec<Ripple>,
    /// Index into `ripples` of the ripple of the tap in progress.
    current: Option<usize>,
    colors: InkColors,
}

impl InkWellState {
    /// The hovered, focused and pressed states.
    pub fn states(&self) -> WidgetStates {
        self.states
    }

    /// Number of ripples alive (growing or fading).
    pub fn ripple_count(&self) -> usize {
        self.ripples.len()
    }

    fn highlight(&mut self, kind: HighlightKind) -> &mut AnimationController {
        &mut self.highlights[kind as usize]
    }

    fn set_highlight(&mut self, kind: HighlightKind, on: bool) {
        let state = match kind {
            HighlightKind::Hover => WidgetState::Hovered,
            HighlightKind::Focus => WidgetState::Focused,
            HighlightKind::Pressed => WidgetState::Pressed,
        };
        self.states = self.states.set(state, on);
        let controller = self.highlight(kind);
        if on {
            controller.forward(None);
        } else {
            controller.reverse(None);
        }
    }

    fn start_ripple(&mut self, origin: Option<Offset>) {
        if let Some(current) = self.current.take()
            && let Some(ripple) = self.ripples.get_mut(current)
        {
            ripple.cancel();
        }
        self.ripples.push(Ripple::new(origin, self.colors.splash));
        self.current = Some(self.ripples.len() - 1);
    }

    fn confirm_ripple(&mut self) {
        if let Some(current) = self.current.take()
            && let Some(ripple) = self.ripples.get_mut(current)
        {
            ripple.confirm();
        }
    }

    fn cancel_ripple(&mut self) {
        if let Some(current) = self.current.take()
            && let Some(ripple) = self.ripples.get_mut(current)
        {
            ripple.cancel();
        }
    }
}

impl StatefulWidget for InkWell {
    type State = InkWellState;

    fn create_state(&self) -> InkWellState {
        let controller = |d| AnimationController::new(d);
        InkWellState {
            states: WidgetStates::NONE,
            highlights: [
                controller(HOVER_FADE_DURATION),
                controller(HIGHLIGHT_FADE_DURATION),
                controller(HIGHLIGHT_FADE_DURATION),
            ],
            ripples: Vec::new(),
            current: None,
            colors: InkColors::default(),
        }
    }
}

/// Changes the state through `handle`, makes sure the ticker runs, and
/// reports a change of states.
fn update(
    cx: &mut EventCx<'_>,
    handle: StateHandle<InkWellState>,
    on_states_changed: Option<&ValueCallback<WidgetStates>>,
    f: impl FnOnce(&mut InkWellState),
) {
    let before = handle.read(cx, |s| s.states);
    handle.set_state(cx, f);
    handle.start_ticker(cx);
    let after = handle.read(cx, |s| s.states);
    if let (Some(callback), Some(after)) = (on_states_changed, after)
        && before != Some(after)
    {
        callback(cx, after);
    }
}

impl State<InkWell> for InkWellState {
    fn did_update_widget_with_cx(&mut self, _old: &InkWell, new: &InkWell, cx: &mut BuildCx<'_>) {
        if !new.enabled() && (self.states.is_hovered() || self.states.is_pressed()) {
            self.set_highlight(HighlightKind::Hover, false);
            self.set_highlight(HighlightKind::Pressed, false);
            self.cancel_ripple();
            cx.start_ticker();
        }
    }

    fn on_tick(&mut self, _widget: &InkWell, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let mut changed = false;
        let mut animating = false;
        for controller in &mut self.highlights {
            let r = controller.tick(elapsed);
            changed |= r.changed;
            animating |= r.animating;
        }
        for ripple in &mut self.ripples {
            let (c, a) = ripple.tick(elapsed);
            changed |= c;
            animating |= a;
        }
        let mut kept = Vec::with_capacity(self.ripples.len());
        let mut current = None;
        for (i, ripple) in self.ripples.drain(..).enumerate() {
            if ripple.is_done() {
                changed = true;
                continue;
            }
            if Some(i) == self.current {
                current = Some(kept.len());
            }
            kept.push(ripple);
        }
        self.ripples = kept;
        self.current = current;
        if changed {
            cx.mark_needs_build();
        }
        if !animating {
            cx.stop_ticker();
        }
    }

    #[allow(clippy::too_many_lines)]
    fn build(&mut self, widget: &InkWell, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let on_surface = theme.color_scheme.on_surface;
        let overlay = |state: WidgetState| {
            widget
                .overlay_color
                .as_ref()
                .map(|p| p.resolve(WidgetStates::NONE.with(state)))
        };
        self.colors = InkColors {
            hover: overlay(WidgetState::Hovered)
                .or(widget.hover_color)
                .unwrap_or(on_surface.scale_alpha(0.08)),
            focus: overlay(WidgetState::Focused)
                .or(widget.focus_color)
                .unwrap_or(on_surface.scale_alpha(0.1)),
            pressed: overlay(WidgetState::Pressed)
                .or(widget.highlight_color)
                .unwrap_or(on_surface.scale_alpha(0.1)),
            splash: overlay(WidgetState::Pressed)
                .or(widget.splash_color)
                .unwrap_or(on_surface.scale_alpha(0.1)),
        };
        let highlights = KINDS
            .iter()
            .map(|&kind| {
                let base = match kind {
                    HighlightKind::Hover => self.colors.hover,
                    HighlightKind::Focus => self.colors.focus,
                    HighlightKind::Pressed => self.colors.pressed,
                };
                #[allow(clippy::cast_possible_truncation)]
                let t = self.highlights[kind as usize].value() as f32;
                base.scale_alpha(t)
            })
            .collect();
        let painter = InkPainter {
            shape: widget.shape,
            highlights,
            ripples: self.ripples.iter().map(Ripple::snapshot).collect(),
            radius: widget.radius,
            focus_ring: if self.states.is_focused() {
                widget.focus_ring
            } else {
                None
            },
        };
        let child = widget
            .child
            .clone()
            .unwrap_or_else(|| SizedBox::shrink().into_widget());
        let ink_layer = CustomPaint::new(painter).child(child);

        let handle = cx.handle::<Self>();
        let enabled = widget.enabled();
        let mut detector = GestureDetector::new().behavior(HitTestBehavior::Opaque);
        if enabled {
            let notify = widget.on_states_changed.clone();
            let user = widget.on_tap_down.clone();
            detector = detector.on_tap_down(move |cx, details| {
                let origin = details.local_position;
                update(cx, handle, notify.as_ref(), |s| {
                    s.start_ripple(Some(origin));
                    s.set_highlight(HighlightKind::Pressed, true);
                });
                if let Some(user) = &user {
                    user(cx, *details);
                }
            });
            let notify = widget.on_states_changed.clone();
            let user = widget.on_tap.clone();
            detector = detector.on_tap(move |cx| {
                update(cx, handle, notify.as_ref(), |s| {
                    s.confirm_ripple();
                    s.set_highlight(HighlightKind::Pressed, false);
                });
                if let Some(user) = &user {
                    user(cx);
                }
            });
            let notify = widget.on_states_changed.clone();
            let user = widget.on_tap_cancel.clone();
            detector = detector.on_tap_cancel(move |cx| {
                update(cx, handle, notify.as_ref(), |s| {
                    s.cancel_ripple();
                    s.set_highlight(HighlightKind::Pressed, false);
                });
                if let Some(user) = &user {
                    user(cx);
                }
            });
            if let Some(user) = widget.on_long_press.clone() {
                let notify = widget.on_states_changed.clone();
                detector = detector.on_long_press(move |cx| {
                    update(cx, handle, notify.as_ref(), |s| {
                        s.confirm_ripple();
                        s.set_highlight(HighlightKind::Pressed, false);
                    });
                    user(cx);
                });
            }
        }
        let detector = detector.child(ink_layer);

        let mut focusable = FocusableActionDetector::new(detector)
            .enabled(enabled && widget.can_request_focus)
            .autofocus(widget.autofocus)
            .cursor(if enabled {
                widget.mouse_cursor
            } else {
                MouseCursor::Defer
            });
        if let Some(node) = widget.focus_node {
            focusable = focusable.focus_node(node);
        }
        if enabled {
            let notify = widget.on_states_changed.clone();
            let user = widget.on_tap.clone();
            focusable = focusable.on::<ActivateIntent>(move |cx, _| {
                update(cx, handle, notify.as_ref(), |s| {
                    s.start_ripple(None);
                    s.confirm_ripple();
                });
                if let Some(user) = &user {
                    user(cx);
                }
            });
        }
        let notify = widget.on_states_changed.clone();
        let user = widget.on_focus_change.clone();
        focusable = focusable.on_focus_change(move |cx, focused| {
            update(cx, handle, notify.as_ref(), |s| {
                s.set_highlight(HighlightKind::Focus, focused);
            });
            if let Some(user) = &user {
                user(cx, focused);
            }
        });
        let notify = widget.on_states_changed.clone();
        let user = widget.on_hover.clone();
        focusable = focusable.on_show_hover_highlight(move |cx, hovered| {
            update(cx, handle, notify.as_ref(), |s| {
                s.set_highlight(HighlightKind::Hover, hovered);
            });
            if let Some(user) = &user {
                user(cx, hovered);
            }
        });
        focusable.into_widget()
    }

    fn dispose(&mut self) {
        self.ripples.clear();
    }
}
