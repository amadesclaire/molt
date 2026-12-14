//! [`Dismissible`]: Flutter's `dismissible.dart`.
//!
//! Dragging the child along the dismiss axis slides it over its
//! background. Let go past the threshold (40% of the child's extent by
//! default), it slides out over `movement_duration`; flung, it slides
//! out (or back, flung the other way) with the controller's spring fling,
//! as in Flutter; otherwise it slides back. Once out,
//! `confirm_dismiss` may veto (it slides back); then the space it took
//! shrinks to nothing along the other axis over `resize_duration`
//! (Flutter's `Interval(0.4, 1.0, curve: ease)`), calling `on_resize` on
//! every frame of it, and `on_dismissed` runs at the end. The parent must
//! then remove the dismissible, as in Flutter.
//!
//! Differences from Flutter: `confirm_dismiss` answers at once (Flutter's
//! returns a future); the background is not clipped to the revealed part
//! (the sliding child covers the rest).

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, AnimationStatus, Curve, Interval};
use molt_core::{Axis, Offset, Size, TextDirection};
use molt_gestures::{DragEndDetails, DragStartDetails, DragUpdateDetails};

use crate::context::{BuildCx, Callback, EventCx, OwnerContext, StateHandle};
use crate::listener::HitTestBehavior;
use crate::text::Directionality;
use crate::widget::{IntoWidget, State, StatefulWidget, Widget};
use crate::{FractionalTranslation, GestureDetector, Positioned, SizeTransition, SizedBox, Stack};

/// Which ways a [`Dismissible`] can go. Flutter's `DismissDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DismissDirection {
    /// Up or down.
    Vertical,
    /// Either way along the reading direction.
    Horizontal,
    /// Against the reading direction (right to left in left-to-right text).
    EndToStart,
    /// Along the reading direction.
    StartToEnd,
    /// Up.
    Up,
    /// Down.
    Down,
    /// Not at all.
    None,
}

impl DismissDirection {
    fn is_horizontal(self) -> bool {
        matches!(self, Self::Horizontal | Self::EndToStart | Self::StartToEnd)
    }
}

/// Asked whether to dismiss, once the child slid out.
pub type ConfirmDismissCallback = Rc<dyn Fn(&mut EventCx<'_>, DismissDirection) -> bool>;

/// Told the direction a dismissible went.
pub type DismissDirectionCallback = Rc<dyn Fn(&mut EventCx<'_>, DismissDirection)>;

/// Flutter's `_kMinFlingVelocity`.
const MIN_FLING_VELOCITY: f64 = 700.0;
/// Flutter's `_kMinFlingVelocityDelta`.
const MIN_FLING_VELOCITY_DELTA: f64 = 400.0;
/// Flutter's `_kFlingVelocityScale`: pixels per second to slide
/// fractions per second.
const FLING_VELOCITY_SCALE: f64 = 1.0 / 300.0;
/// Flutter's `_kDismissThreshold`.
const DEFAULT_THRESHOLD: f64 = 0.4;

/// A child the user drags away. Flutter's `Dismissible`. See the
/// [module docs](crate::dismissible).
#[derive(Clone)]
pub struct Dismissible {
    child: Widget,
    background: Option<Widget>,
    secondary_background: Option<Widget>,
    direction: DismissDirection,
    thresholds: Vec<(DismissDirection, f64)>,
    movement_duration: Duration,
    resize_duration: Option<Duration>,
    confirm_dismiss: Option<ConfirmDismissCallback>,
    on_dismissed: Option<DismissDirectionCallback>,
    on_resize: Option<Callback>,
    behavior: HitTestBehavior,
}

impl fmt::Debug for Dismissible {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dismissible")
            .field("direction", &self.direction)
            .finish_non_exhaustive()
    }
}

impl Dismissible {
    /// A horizontally dismissible `child`, 200 ms to slide, 300 ms to
    /// resize.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
            background: None,
            secondary_background: None,
            direction: DismissDirection::Horizontal,
            thresholds: Vec::new(),
            movement_duration: Duration::from_millis(200),
            resize_duration: Some(Duration::from_millis(300)),
            confirm_dismiss: None,
            on_dismissed: None,
            on_resize: None,
            behavior: HitTestBehavior::Opaque,
        }
    }

    /// Shown behind the child as it slides (both ways, unless
    /// `secondary_background` is set).
    pub fn background<M>(mut self, background: impl IntoWidget<M>) -> Self {
        self.background = Some(background.into_widget());
        self
    }

    /// Shown behind the child sliding end to start (or up).
    pub fn secondary_background<M>(mut self, background: impl IntoWidget<M>) -> Self {
        self.secondary_background = Some(background.into_widget());
        self
    }

    /// The directions it may go.
    pub fn direction(mut self, direction: DismissDirection) -> Self {
        self.direction = direction;
        self
    }

    /// The fraction of the extent past which letting go dismisses, for one
    /// direction (default 0.4; 1 or more never dismisses by dragging).
    pub fn dismiss_threshold(mut self, direction: DismissDirection, threshold: f64) -> Self {
        self.thresholds.retain(|(d, _)| *d != direction);
        self.thresholds.push((direction, threshold));
        self
    }

    /// How long sliding out or back takes.
    pub fn movement_duration(mut self, duration: Duration) -> Self {
        self.movement_duration = duration;
        self
    }

    /// How long the shrinking takes; `None` dismisses right after sliding
    /// out.
    pub fn resize_duration(mut self, duration: Option<Duration>) -> Self {
        self.resize_duration = duration;
        self
    }

    /// Asked, once slid out, whether to dismiss.
    pub fn confirm_dismiss(
        mut self,
        f: impl Fn(&mut EventCx<'_>, DismissDirection) -> bool + 'static,
    ) -> Self {
        self.confirm_dismiss = Some(Rc::new(f));
        self
    }

    /// Called when dismissed.
    pub fn on_dismissed(mut self, f: impl Fn(&mut EventCx<'_>, DismissDirection) + 'static) -> Self {
        self.on_dismissed = Some(Rc::new(f));
        self
    }

    /// Called on every frame of the shrinking.
    pub fn on_resize(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_resize = Some(Rc::new(f));
        self
    }

    /// How the drag area takes hits (default opaque, as in Flutter).
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }

    fn threshold(&self, direction: DismissDirection) -> f64 {
        self.thresholds
            .iter()
            .find(|(d, _)| *d == direction)
            .map_or(DEFAULT_THRESHOLD, |(_, t)| *t)
    }
}

/// The state of a [`Dismissible`].
#[derive(Debug)]
pub struct DismissibleState {
    widget: Option<Dismissible>,
    drag_extent: f64,
    dragging: bool,
    /// The slide: the dragged distance over the extent.
    slide: AnimationController,
    /// The shrink, once dismissed.
    resize: Option<AnimationController>,
    size_before_resize: Option<Size>,
    text_direction: TextDirection,
}

impl DismissibleState {
    /// The direction the current drag points to.
    fn dismiss_direction(&self, horizontal: bool) -> DismissDirection {
        extent_to_direction(self.drag_extent, horizontal, self.text_direction)
    }

    /// How far the child slid, as a fraction of its extent.
    pub fn slide_fraction(&self) -> f64 {
        self.slide.value()
    }

    /// Whether the dismissible is shrinking after a dismiss.
    pub fn is_resizing(&self) -> bool {
        self.resize.is_some()
    }
}

fn extent_to_direction(extent: f64, horizontal: bool, direction: TextDirection) -> DismissDirection {
    if extent == 0.0 {
        return DismissDirection::None;
    }
    if horizontal {
        let forward = (extent > 0.0) == (direction == TextDirection::Ltr);
        if forward {
            DismissDirection::StartToEnd
        } else {
            DismissDirection::EndToStart
        }
    } else if extent > 0.0 {
        DismissDirection::Down
    } else {
        DismissDirection::Up
    }
}

impl StatefulWidget for Dismissible {
    type State = DismissibleState;

    fn create_state(&self) -> DismissibleState {
        DismissibleState {
            widget: None,
            drag_extent: 0.0,
            dragging: false,
            slide: AnimationController::new(self.movement_duration),
            resize: None,
            size_before_resize: None,
            text_direction: TextDirection::Ltr,
        }
    }
}

type Handle = StateHandle<DismissibleState>;

/// The child's extent along the drag axis.
fn axis_extent(cx: &EventCx<'_>, handle: Handle, horizontal: bool) -> f64 {
    let owner = cx.owner();
    let size = owner
        .render_object_of(handle.element())
        .and_then(|id| owner.render_tree().size(id))
        .unwrap_or(Size::ZERO);
    if horizontal { size.width } else { size.height }
}

fn drag_start(cx: &mut EventCx<'_>, handle: Handle, horizontal: bool) {
    let extent = axis_extent(cx, handle, horizontal);
    handle.set_state(cx, |s| {
        s.dragging = true;
        if s.slide.is_animating() {
            s.drag_extent = s.slide.value() * extent * s.drag_extent.signum();
            s.slide.stop();
        } else {
            s.drag_extent = 0.0;
            s.slide.set_value(0.0);
        }
    });
}

fn drag_update(cx: &mut EventCx<'_>, handle: Handle, horizontal: bool, delta: f64) {
    let extent = axis_extent(cx, handle, horizontal);
    handle.set_state(cx, |s| {
        let Some(widget) = &s.widget else {
            return;
        };
        if !s.dragging || s.slide.is_animating() {
            return;
        }
        let next = s.drag_extent + delta;
        let allowed = match widget.direction {
            DismissDirection::Horizontal | DismissDirection::Vertical => true,
            DismissDirection::None => false,
            DismissDirection::Up => next < 0.0,
            DismissDirection::Down => next > 0.0,
            d @ (DismissDirection::StartToEnd | DismissDirection::EndToStart) => {
                extent_to_direction(next, true, s.text_direction) == d
            }
        };
        if allowed {
            s.drag_extent = next;
        }
        if extent > 0.0 {
            s.slide.set_value((s.drag_extent.abs() / extent).min(1.0));
        }
    });
}

fn drag_end(cx: &mut EventCx<'_>, handle: Handle, horizontal: bool, details: &DragEndDetails) {
    let velocity = details.velocity.pixels_per_second;
    let (along, across) = if horizontal {
        (velocity.dx, velocity.dy)
    } else {
        (velocity.dy, velocity.dx)
    };
    let completed = handle.read(cx, |s| s.slide.is_completed()).unwrap_or(false);
    handle.set_state(cx, |s| {
        s.dragging = false;
        let Some(widget) = s.widget.clone() else {
            return;
        };
        let direction = s.dismiss_direction(horizontal);
        let threshold = widget.threshold(direction);
        let is_fling =
            along.abs() - across.abs() >= MIN_FLING_VELOCITY_DELTA && along.abs() >= MIN_FLING_VELOCITY;
        if completed {
            return;
        }
        if is_fling && s.drag_extent != 0.0 {
            let speed = along.abs() * FLING_VELOCITY_SCALE;
            if extent_to_direction(along, horizontal, s.text_direction) == direction && threshold < 1.0 {
                s.slide.fling(speed, None);
            } else {
                s.slide.fling(-speed, None);
            }
        } else if !s.slide.is_dismissed() {
            if s.slide.value() > threshold {
                s.slide.forward(None);
            } else {
                s.slide.reverse(None);
            }
        }
    });
    handle.start_ticker(cx);
    if completed {
        slid_out(cx, handle);
    }
}

/// The child slid all the way out: confirm, then shrink or dismiss.
fn slid_out(cx: &mut EventCx<'_>, handle: Handle) {
    let Some((widget, direction)) = handle
        .read(cx, |s| {
            let widget = s.widget.clone()?;
            let direction = s.dismiss_direction(widget.direction.is_horizontal());
            Some((widget, direction))
        })
        .flatten()
    else {
        return;
    };
    if widget.threshold(direction) >= 1.0 {
        handle.set_state(cx, |s| {
            s.slide.reverse(None);
        });
        handle.start_ticker(cx);
        return;
    }
    let confirmed = widget.confirm_dismiss.as_ref().is_none_or(|f| f(cx, direction));
    if !confirmed {
        handle.set_state(cx, |s| {
            s.slide.reverse(None);
        });
        handle.start_ticker(cx);
        return;
    }
    let Some(duration) = widget.resize_duration else {
        if let Some(on_dismissed) = &widget.on_dismissed {
            on_dismissed(cx, direction);
        }
        return;
    };
    let owner = cx.owner();
    let size = owner
        .render_object_of(handle.element())
        .and_then(|id| owner.render_tree().size(id));
    handle.set_state(cx, |s| {
        s.size_before_resize = size;
        let mut resize = AnimationController::new(duration);
        resize.forward(Some(0.0));
        s.resize = Some(resize);
    });
    handle.start_ticker(cx);
}

/// A frame of the shrink: `on_resize`, or `on_dismissed` at the end.
fn resized(cx: &mut EventCx<'_>, handle: Handle, done: bool) {
    let Some((widget, direction)) = handle
        .read(cx, |s| {
            let widget = s.widget.clone()?;
            let direction = s.dismiss_direction(widget.direction.is_horizontal());
            Some((widget, direction))
        })
        .flatten()
    else {
        return;
    };
    if done {
        if let Some(on_dismissed) = &widget.on_dismissed {
            on_dismissed(cx, direction);
        }
    } else if let Some(on_resize) = &widget.on_resize {
        on_resize(cx);
    }
}

impl State<Dismissible> for DismissibleState {
    fn on_tick(&mut self, _widget: &Dismissible, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let handle: Handle = cx.handle();
        if let Some(resize) = &mut self.resize {
            let result = resize.tick(elapsed);
            let done = result.status_changed == Some(AnimationStatus::Completed);
            if result.changed || done {
                cx.mark_needs_build();
                cx.run_after_ticks(move |cx| resized(cx, handle, done));
            }
            if !result.animating {
                cx.stop_ticker();
            }
            return;
        }
        let result = self.slide.tick(elapsed);
        if result.changed {
            cx.mark_needs_build();
        }
        if result.status_changed == Some(AnimationStatus::Completed) && !self.dragging {
            cx.run_after_ticks(move |cx| slid_out(cx, handle));
        }
        if !result.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &Dismissible, cx: &mut BuildCx<'_>) -> Widget {
        self.widget = Some(widget.clone());
        self.text_direction = Directionality::of(cx);
        let horizontal = widget.direction.is_horizontal();
        let direction = self.dismiss_direction(horizontal);
        let background = match direction {
            DismissDirection::EndToStart | DismissDirection::Up => widget
                .secondary_background
                .clone()
                .or_else(|| widget.background.clone()),
            _ => widget.background.clone(),
        };
        if let Some(resize) = &self.resize {
            let curve = Interval::with_curve(0.4, 1.0, molt_animation::curves::EASE);
            let factor = 1.0 - curve.transform(resize.value());
            let size = self.size_before_resize.unwrap_or(Size::ZERO);
            let axis = if horizontal {
                Axis::Vertical
            } else {
                Axis::Horizontal
            };
            let shown = background.unwrap_or_else(|| SizedBox::shrink().into_widget());
            return SizeTransition::new(factor)
                .axis(axis)
                .child(SizedBox::from_options(Some(size.width), Some(size.height)).child(shown))
                .into_widget();
        }
        let sign = self.drag_extent.signum();
        let fraction = if self.drag_extent == 0.0 {
            0.0
        } else {
            sign * self.slide.value()
        };
        let offset = if horizontal {
            Offset::new(fraction, 0.0)
        } else {
            Offset::new(0.0, fraction)
        };
        let content = FractionalTranslation::new(offset)
            .child(widget.child.clone())
            .into_widget();
        let content = match background {
            Some(background) if fraction != 0.0 => {
                Stack::new([Positioned::fill(background).into_widget(), content]).into_widget()
            }
            _ => Stack::new([content]).into_widget(),
        };
        let handle: Handle = cx.handle();
        let detector = GestureDetector::new().behavior(widget.behavior).child(content);
        let detector = if widget.direction == DismissDirection::None {
            detector
        } else if horizontal {
            detector
                .on_horizontal_drag_start(move |cx, _: &DragStartDetails| drag_start(cx, handle, true))
                .on_horizontal_drag_update(move |cx, d: &DragUpdateDetails| {
                    drag_update(cx, handle, true, d.primary_delta.unwrap_or(d.delta.dx));
                })
                .on_horizontal_drag_end(move |cx, d: &DragEndDetails| drag_end(cx, handle, true, d))
        } else {
            detector
                .on_vertical_drag_start(move |cx, _: &DragStartDetails| drag_start(cx, handle, false))
                .on_vertical_drag_update(move |cx, d: &DragUpdateDetails| {
                    drag_update(cx, handle, false, d.primary_delta.unwrap_or(d.delta.dy));
                })
                .on_vertical_drag_end(move |cx, d: &DragEndDetails| drag_end(cx, handle, false, d))
        };
        detector.into_widget()
    }
}

impl StateHandle<DismissibleState> {
    /// How far the child slid, as a fraction of its extent.
    pub fn slide_fraction(&self, cx: &impl OwnerContext) -> Option<f64> {
        self.read(cx, DismissibleState::slide_fraction)
    }
}
