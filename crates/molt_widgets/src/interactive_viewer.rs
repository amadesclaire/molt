//! [`InteractiveViewer`] and [`TransformationController`]: Flutter's
//! `interactive_viewer.dart`.
//!
//! The viewer paints its child through a scale-and-translate transform
//! held by a [`TransformationController`]. One pointer pans; two pinch to
//! zoom around their focal point; a mouse wheel zooms around the pointer
//! by `exp(-dy / scale_factor)`. The total scale stays within
//! `min_scale..=max_scale`, and the viewport may not leave the child's
//! rect grown by `boundary_margin` (Flutter's `_matrixScale` and
//! `_matrixTranslate`: on an axis where the viewport is wider than the
//! boundary, that axis does not move). Letting go of a pan with speed
//! glides to a stop with Flutter's friction (`0.0000135`) over a
//! decelerating curve.
//!
//! Differences from Flutter: no rotation (`_rotateEnabled` is private and
//! false in Flutter too); a scale gesture ends without inertia. Trackpad
//! pan-zoom events reach the scale recognizer like touches, so a trackpad
//! pinch zooms. `PanAxis::Aligned` locks to the axis
//! the gesture first moved along, as in Flutter.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{Affine, Alignment, Clip, EdgeInsets, Offset, Rect, Size};
use molt_gestures::{PointerEvent, PointerEventKind, ScaleEndDetails, ScaleStartDetails, ScaleUpdateDetails};

use crate::context::{BuildCx, EventCx, OwnerContext, StateHandle, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::gesture_detector::GestureCallback;
use crate::key::GlobalKey;
use crate::listener::HitTestBehavior;
use crate::owner::BuildOwner;
use crate::widget::{IntoWidget, State, StatefulWidget, StatelessWidget, Widget};
use crate::{ClipRect, GestureDetector, Listener, OverflowBox, Transform};

/// Flutter's `kMinFlingVelocity` for the pan glide, pixels per second.
const MIN_FLING_VELOCITY: f64 = 50.0;
/// Flutter's `interactionEndFrictionCoefficient` default.
const FRICTION: f64 = 0.000_013_5;
/// The speed at which a glide counts as stopped: `effectivelyMotionless`
/// in Flutter's `_getFinalTime`.
const MOTIONLESS: f64 = 10.0;

// ---------------------------------------------------------------------------
// Controller.

/// The transforms of every controller, by controller id, with the viewers
/// that show each.
#[derive(Debug, Default)]
struct TransformationValues {
    values: HashMap<u64, (Affine, Vec<ElementId>)>,
    next_id: u64,
}

fn values(owner: &mut BuildOwner) -> &mut TransformationValues {
    if owner.service::<TransformationValues>().is_none() {
        owner.insert_service(TransformationValues::default());
    }
    owner
        .service_mut::<TransformationValues>()
        .unwrap_or_else(|| unreachable!("inserted above"))
}

/// The transform of an [`InteractiveViewer`], readable and settable from
/// outside it. Flutter's `TransformationController`. A Copy handle: the
/// transform lives in the [`BuildOwner`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TransformationController {
    id: u64,
}

impl TransformationController {
    /// A new controller holding the identity transform.
    pub fn new(cx: &mut impl OwnerContext) -> Self {
        Self::with_value(cx, Affine::IDENTITY)
    }

    /// A new controller holding `value`.
    pub fn with_value(cx: &mut impl OwnerContext, value: Affine) -> Self {
        let store = values(owner_of_mut(cx));
        let id = store.next_id;
        store.next_id += 1;
        store.values.insert(id, (value, Vec::new()));
        Self { id }
    }

    /// The transform (identity if the controller is unknown).
    pub fn value(self, cx: &impl OwnerContext) -> Affine {
        owner_of(cx)
            .service::<TransformationValues>()
            .and_then(|s| s.values.get(&self.id))
            .map_or(Affine::IDENTITY, |(value, _)| *value)
    }

    /// Sets the transform and rebuilds the viewers showing it.
    pub fn set_value(self, cx: &mut impl OwnerContext, value: Affine) {
        let owner = owner_of_mut(cx);
        let viewers = {
            let store = values(owner);
            let entry = store.values.entry(self.id).or_insert((value, Vec::new()));
            if entry.0 == value {
                return;
            }
            entry.0 = value;
            entry.1.clone()
        };
        for viewer in viewers {
            owner.mark_needs_build(viewer);
        }
    }

    /// Maps a point in the viewport to the child's coordinates. Flutter's
    /// `toScene`.
    pub fn to_scene(self, cx: &impl OwnerContext, viewport_point: Offset) -> Offset {
        self.value(cx)
            .inverse()
            .map_or(viewport_point, |inverse| inverse.transform_point(viewport_point))
    }

    /// The total scale of the transform.
    pub fn scale(self, cx: &impl OwnerContext) -> f64 {
        max_scale(self.value(cx))
    }

    fn attach(self, owner: &mut BuildOwner, viewer: ElementId) {
        let store = values(owner);
        let entry = store
            .values
            .entry(self.id)
            .or_insert((Affine::IDENTITY, Vec::new()));
        if !entry.1.contains(&viewer) {
            entry.1.push(viewer);
        }
    }

    fn detach(self, owner: &mut BuildOwner, viewer: ElementId) {
        if let Some((_, viewers)) = values(owner).values.get_mut(&self.id) {
            viewers.retain(|v| *v != viewer);
        }
    }
}

/// Flutter's `getMaxScaleOnAxis` for a 2D transform.
fn max_scale(m: Affine) -> f64 {
    let [a, b, c, d, _, _] = m.coeffs();
    a.hypot(b).max(c.hypot(d))
}

// ---------------------------------------------------------------------------
// Widget.

/// The axes a pan may move along. Flutter's `PanAxis`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanAxis {
    /// Only horizontally.
    Horizontal,
    /// Only vertically.
    Vertical,
    /// Along the axis the gesture first moved along.
    Aligned,
    /// Any direction.
    #[default]
    Free,
}

/// Pans and zooms its child. Flutter's `InteractiveViewer`. See the
/// [module docs](crate::interactive_viewer).
#[derive(Clone)]
pub struct InteractiveViewer {
    child: Widget,
    /// Whether one pointer pans. Default true.
    pub pan_enabled: bool,
    /// Whether pinching and the wheel zoom. Default true.
    pub scale_enabled: bool,
    /// The axes panning moves along.
    pub pan_axis: PanAxis,
    /// The smallest total scale. Default 0.8.
    pub min_scale: f64,
    /// The largest total scale. Default 2.5.
    pub max_scale: f64,
    /// How far past the child the viewport may go. Infinite sides do not
    /// bound. Default zero.
    pub boundary_margin: EdgeInsets,
    /// Whether the child gets the viewer's constraints (true) or is
    /// unconstrained, as big as it wants.
    pub constrained: bool,
    /// How the viewport clips. Default hard edge.
    pub clip_behavior: Clip,
    /// How the wheel zooms: the scale changes by `exp(-dy / scale_factor)`.
    /// Default 200.
    pub scale_factor: f64,
    /// The transform's controller; `None` uses one of the viewer's own.
    pub transformation_controller: Option<TransformationController>,
    on_interaction_start: Option<GestureCallback<ScaleStartDetails>>,
    on_interaction_update: Option<GestureCallback<ScaleUpdateDetails>>,
    on_interaction_end: Option<GestureCallback<ScaleEndDetails>>,
}

impl fmt::Debug for InteractiveViewer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InteractiveViewer")
            .field("pan_enabled", &self.pan_enabled)
            .field("scale_enabled", &self.scale_enabled)
            .field("min_scale", &self.min_scale)
            .field("max_scale", &self.max_scale)
            .field("boundary_margin", &self.boundary_margin)
            .field("transformation_controller", &self.transformation_controller)
            .finish_non_exhaustive()
    }
}

impl InteractiveViewer {
    /// A viewer of `child` with Flutter's defaults.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
            pan_enabled: true,
            scale_enabled: true,
            pan_axis: PanAxis::Free,
            min_scale: 0.8,
            max_scale: 2.5,
            boundary_margin: EdgeInsets::ZERO,
            constrained: true,
            clip_behavior: Clip::HardEdge,
            scale_factor: 200.0,
            transformation_controller: None,
            on_interaction_start: None,
            on_interaction_update: None,
            on_interaction_end: None,
        }
    }

    /// Sets whether one pointer pans.
    pub fn pan_enabled(mut self, enabled: bool) -> Self {
        self.pan_enabled = enabled;
        self
    }

    /// Sets whether pinching and the wheel zoom.
    pub fn scale_enabled(mut self, enabled: bool) -> Self {
        self.scale_enabled = enabled;
        self
    }

    /// Sets the pan axes.
    pub fn pan_axis(mut self, axis: PanAxis) -> Self {
        self.pan_axis = axis;
        self
    }

    /// Sets the smallest total scale.
    pub fn min_scale(mut self, scale: f64) -> Self {
        self.min_scale = scale;
        self
    }

    /// Sets the largest total scale.
    pub fn max_scale(mut self, scale: f64) -> Self {
        self.max_scale = scale;
        self
    }

    /// Sets how far past the child the viewport may go.
    pub fn boundary_margin(mut self, margin: EdgeInsets) -> Self {
        self.boundary_margin = margin;
        self
    }

    /// Sets whether the child gets the viewer's constraints.
    pub fn constrained(mut self, constrained: bool) -> Self {
        self.constrained = constrained;
        self
    }

    /// Sets the clip.
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }

    /// Sets the wheel zoom factor.
    pub fn scale_factor(mut self, factor: f64) -> Self {
        self.scale_factor = factor;
        self
    }

    /// Sets the controller.
    pub fn transformation_controller(mut self, controller: TransformationController) -> Self {
        self.transformation_controller = Some(controller);
        self
    }

    /// Called when a gesture (or a wheel zoom) starts.
    pub fn on_interaction_start(
        mut self,
        f: impl Fn(&mut EventCx<'_>, &ScaleStartDetails) + 'static,
    ) -> Self {
        self.on_interaction_start = Some(Rc::new(f));
        self
    }

    /// Called as a gesture (or a wheel zoom) changes the transform.
    pub fn on_interaction_update(
        mut self,
        f: impl Fn(&mut EventCx<'_>, &ScaleUpdateDetails) + 'static,
    ) -> Self {
        self.on_interaction_update = Some(Rc::new(f));
        self
    }

    /// Called when a gesture (or a wheel zoom) ends.
    pub fn on_interaction_end(mut self, f: impl Fn(&mut EventCx<'_>, &ScaleEndDetails) + 'static) -> Self {
        self.on_interaction_end = Some(Rc::new(f));
        self
    }
}

/// A running pan glide.
#[derive(Debug)]
struct Glide {
    controller: AnimationController,
    begin: Offset,
    end: Offset,
}

/// The state of an [`InteractiveViewer`].
#[derive(Debug)]
pub struct InteractiveViewerState {
    widget: Option<InteractiveViewer>,
    own_controller: Option<TransformationController>,
    attached: Option<TransformationController>,
    child_key: GlobalKey,
    /// The total scale when the gesture started.
    scale_start: f64,
    /// The scene point under the focal point.
    reference_focal_point: Option<Offset>,
    /// The axis an aligned pan locked to: true horizontal.
    aligned_horizontal: Option<bool>,
    glide: Option<Glide>,
}

impl StatefulWidget for InteractiveViewer {
    type State = InteractiveViewerState;

    fn create_state(&self) -> InteractiveViewerState {
        InteractiveViewerState {
            widget: None,
            own_controller: None,
            attached: None,
            child_key: GlobalKey::new(),
            scale_start: 1.0,
            reference_focal_point: None,
            aligned_horizontal: None,
            glide: None,
        }
    }
}

type Handle = StateHandle<InteractiveViewerState>;

/// What a transform change needs to know about the viewer.
#[derive(Clone, Copy, Debug)]
struct Frame {
    controller: TransformationController,
    viewport: Size,
    boundary: Rect,
    min_scale: f64,
    max_scale: f64,
}

impl Frame {
    /// Flutter's `_matrixScale`: post-multiplies a scale by `change`,
    /// keeping the total scale within bounds and big enough for the
    /// boundary to cover the viewport.
    fn scale(&self, m: Affine, change: f64) -> Affine {
        if change == 1.0 || !change.is_finite() || change <= 0.0 {
            return m;
        }
        let current = max_scale(m);
        let cover =
            (self.viewport.width / self.boundary.width()).max(self.viewport.height / self.boundary.height());
        let cover = if cover.is_finite() { cover } else { 0.0 };
        let total = (current * change)
            .max(cover)
            .clamp(self.min_scale, self.max_scale);
        let clamped = total / current;
        m * Affine::scale(clamped, clamped)
    }

    /// Flutter's `_matrixTranslate`: post-multiplies a translation by
    /// `delta` (scene units), keeping the viewport inside the boundary. An
    /// axis where the viewport cannot fit keeps its old translation.
    fn translate(&self, m: Affine, delta: Offset) -> Affine {
        let [a, b, c, d, tx, ty] = m.coeffs();
        let next = m * Affine::translate(delta);
        let [_, _, _, _, nx, ny] = next.coeffs();
        let s = max_scale(m);
        let clamp_axis = |old: f64, new: f64, low: f64, high: f64, extent: f64| -> f64 {
            if !low.is_finite() || !high.is_finite() {
                return new;
            }
            let min = extent - high * s;
            let max = -low * s;
            if min <= max + 1e-9 {
                new.clamp(min.min(max), max)
            } else {
                old
            }
        };
        let x = clamp_axis(
            tx,
            nx,
            self.boundary.left,
            self.boundary.right,
            self.viewport.width,
        );
        let y = clamp_axis(
            ty,
            ny,
            self.boundary.top,
            self.boundary.bottom,
            self.viewport.height,
        );
        Affine::new([a, b, c, d, x, y])
    }
}

/// The viewer's frame, from its laid out size and its child's.
fn frame(cx: &impl OwnerContext, handle: Handle) -> Option<Frame> {
    let owner = owner_of(cx);
    let (widget, controller, child_key) = handle
        .read(cx, |s| Some((s.widget.clone()?, s.attached?, s.child_key)))
        .flatten()?;
    let size_of = |element: ElementId| {
        owner
            .render_object_of(element)
            .and_then(|id| owner.render_tree().size(id))
    };
    let viewport = size_of(handle.element())?;
    let child = owner
        .element_for(&child_key)
        .and_then(size_of)
        .unwrap_or(viewport);
    let margin = widget.boundary_margin;
    let boundary = Rect::from_ltrb(
        -margin.left,
        -margin.top,
        child.width + margin.right,
        child.height + margin.bottom,
    );
    Some(Frame {
        controller,
        viewport,
        boundary,
        min_scale: widget.min_scale,
        max_scale: widget.max_scale,
    })
}

fn interaction_start(cx: &mut EventCx<'_>, handle: Handle, details: &ScaleStartDetails) {
    let Some(frame) = frame(cx, handle) else {
        return;
    };
    let scale = frame.controller.scale(cx);
    let focal = frame.controller.to_scene(cx, details.local_focal_point);
    handle.set_state(cx, |s| {
        s.glide = None;
        s.scale_start = scale;
        s.reference_focal_point = Some(focal);
        s.aligned_horizontal = None;
    });
    let callback = handle.read(cx, |s| {
        s.widget.as_ref().and_then(|w| w.on_interaction_start.clone())
    });
    if let Some(Some(callback)) = callback {
        callback(cx, details);
    }
}

/// Keeps the pan axes the widget allows. Flutter's `_alignAxis`.
fn align(delta: Offset, axis: PanAxis, aligned_horizontal: Option<bool>) -> Offset {
    match axis {
        PanAxis::Free => delta,
        PanAxis::Horizontal => Offset::new(delta.dx, 0.0),
        PanAxis::Vertical => Offset::new(0.0, delta.dy),
        PanAxis::Aligned => match aligned_horizontal {
            Some(true) => Offset::new(delta.dx, 0.0),
            Some(false) => Offset::new(0.0, delta.dy),
            None => delta,
        },
    }
}

fn interaction_update(cx: &mut EventCx<'_>, handle: Handle, details: &ScaleUpdateDetails) {
    let Some(frame) = frame(cx, handle) else {
        return;
    };
    let Some((widget, scale_start, reference, aligned)) = handle
        .read(cx, |s| {
            Some((
                s.widget.clone()?,
                s.scale_start,
                s.reference_focal_point?,
                s.aligned_horizontal,
            ))
        })
        .flatten()
    else {
        return;
    };
    let controller = frame.controller;
    let local = details.local_focal_point;
    let scale = if widget.scale_enabled { details.scale } else { 1.0 };
    let mut value = controller.value(cx);
    if (scale - 1.0).abs() > 0.0 {
        // Flutter's `_GestureType.scale`: zoom, then pin the reference
        // point under the focal point.
        let change = scale_start * scale / max_scale(value);
        value = frame.scale(value, change);
        controller.set_value(cx, value);
        let scaled = controller.to_scene(cx, local);
        value = frame.translate(value, scaled - reference);
        controller.set_value(cx, value);
    } else if widget.pan_enabled {
        let aligned = if widget.pan_axis == PanAxis::Aligned && aligned.is_none() {
            let delta = details.focal_point_delta;
            (delta != Offset::ZERO).then_some(delta.dx.abs() >= delta.dy.abs())
        } else {
            aligned
        };
        let focal = controller.to_scene(cx, local);
        let delta = align(focal - reference, widget.pan_axis, aligned);
        value = frame.translate(value, delta);
        controller.set_value(cx, value);
        handle.set_state(cx, |s| s.aligned_horizontal = aligned);
    }
    let reference = controller.to_scene(cx, local);
    handle.set_state(cx, |s| s.reference_focal_point = Some(reference));
    if let Some(callback) = widget.on_interaction_update {
        callback(cx, details);
    }
}

fn interaction_end(cx: &mut EventCx<'_>, handle: Handle, details: &ScaleEndDetails) {
    let widget = handle.read(cx, |s| s.widget.clone()).flatten();
    handle.set_state(cx, |s| s.reference_focal_point = None);
    let Some(widget) = widget else {
        return;
    };
    let velocity = details.velocity.pixels_per_second;
    let speed = velocity.distance();
    let attached = handle.read(cx, |s| s.attached).flatten();
    if widget.pan_enabled
        && details.pointer_count <= 1
        && speed >= MIN_FLING_VELOCITY
        && let Some(controller) = attached
    {
        let [_, _, _, _, tx, ty] = controller.value(cx).coeffs();
        let begin = Offset::new(tx, ty);
        let aligned = handle.read(cx, |s| s.aligned_horizontal).flatten();
        let velocity = align(velocity, widget.pan_axis, aligned);
        // FrictionSimulation's final position, and Flutter's
        // `_getFinalTime`.
        let end = begin - velocity * (1.0 / FRICTION.ln());
        let seconds = (MOTIONLESS / speed).ln() / FRICTION.ln();
        if seconds > 0.0 && seconds.is_finite() {
            let mut animation = AnimationController::new(Duration::from_secs_f64(seconds));
            animation.forward(Some(0.0));
            handle.set_state(cx, |s| {
                s.glide = Some(Glide {
                    controller: animation,
                    begin,
                    end,
                });
            });
            handle.start_ticker(cx);
        }
    }
    if let Some(callback) = widget.on_interaction_end {
        callback(cx, details);
    }
}

/// A glide frame: moves the translation toward the glide's point for
/// `t`, through the boundary clamp.
fn glide_to(cx: &mut EventCx<'_>, handle: Handle, target: Offset) {
    let Some(frame) = frame(cx, handle) else {
        return;
    };
    let value = frame.controller.value(cx);
    let [_, _, _, _, tx, ty] = value.coeffs();
    let s = max_scale(value);
    if s == 0.0 {
        return;
    }
    let delta = (target - Offset::new(tx, ty)) * (1.0 / s);
    let next = frame.translate(value, delta);
    frame.controller.set_value(cx, next);
}

/// Mouse wheel: zooms around the pointer. Flutter's
/// `_receivedPointerSignal`.
fn wheel(cx: &mut EventCx<'_>, handle: Handle, event: &PointerEvent) {
    let PointerEventKind::Scroll { scroll_delta } = event.kind else {
        return;
    };
    let Some(widget) = handle.read(cx, |s| s.widget.clone()).flatten() else {
        return;
    };
    if !widget.scale_enabled || scroll_delta.dy == 0.0 {
        return;
    }
    let Some(frame) = frame(cx, handle) else {
        return;
    };
    if !cx.owner_mut().claim_pointer_signal() {
        return;
    }
    let local = event.local_position;
    let start = ScaleStartDetails {
        focal_point: event.position,
        local_focal_point: local,
        pointer_count: 0,
        source_time_stamp: Some(event.time_stamp),
    };
    if let Some(callback) = &widget.on_interaction_start {
        callback(cx, &start);
    }
    let change = (-scroll_delta.dy / widget.scale_factor).exp();
    let controller = frame.controller;
    let focal = controller.to_scene(cx, local);
    let mut value = frame.scale(controller.value(cx), change);
    controller.set_value(cx, value);
    let scaled = controller.to_scene(cx, local);
    value = frame.translate(value, scaled - focal);
    controller.set_value(cx, value);
    if let Some(callback) = &widget.on_interaction_update {
        let update = ScaleUpdateDetails {
            focal_point: event.position,
            local_focal_point: local,
            scale: change,
            horizontal_scale: change,
            vertical_scale: change,
            rotation: 0.0,
            pointer_count: 0,
            focal_point_delta: Offset::ZERO,
            source_time_stamp: Some(event.time_stamp),
        };
        callback(cx, &update);
    }
    if let Some(callback) = &widget.on_interaction_end {
        let end = ScaleEndDetails {
            velocity: molt_gestures::Velocity::ZERO,
            scale_velocity: 0.0,
            pointer_count: 0,
        };
        callback(cx, &end);
    }
}

/// Passes its child through, so the viewer can find the child's size
/// without taking over a key the child has.
#[derive(Clone, Debug)]
struct ViewerChild(Widget);

impl StatelessWidget for ViewerChild {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.0.clone()
    }
}

impl State<InteractiveViewer> for InteractiveViewerState {
    fn on_tick(&mut self, _widget: &InteractiveViewer, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let Some(glide) = &mut self.glide else {
            cx.stop_ticker();
            return;
        };
        glide.controller.tick(elapsed);
        let t = curves::DECELERATE.transform(glide.controller.value());
        let target = glide.begin + (glide.end - glide.begin) * t;
        if !glide.controller.is_animating() {
            self.glide = None;
            cx.stop_ticker();
        }
        let handle: Handle = cx.handle();
        cx.run_after_ticks(move |cx| glide_to(cx, handle, target));
    }

    fn build(&mut self, widget: &InteractiveViewer, cx: &mut BuildCx<'_>) -> Widget {
        self.widget = Some(widget.clone());
        let element = cx.element();
        let controller = match widget.transformation_controller {
            Some(controller) => controller,
            None => *self
                .own_controller
                .get_or_insert_with(|| TransformationController::new(owner_of_mut(cx))),
        };
        if self.attached != Some(controller) {
            let owner = owner_of_mut(cx);
            if let Some(old) = self.attached {
                old.detach(owner, element);
            }
            controller.attach(owner, element);
            self.attached = Some(controller);
        }
        let value = controller.value(cx);
        let child = ViewerChild(widget.child.clone())
            .into_widget()
            .with_key(self.child_key);
        let child = if widget.constrained {
            child
        } else {
            let mut overflow = OverflowBox::new();
            overflow.min_width = Some(0.0);
            overflow.min_height = Some(0.0);
            overflow.max_width = Some(f64::INFINITY);
            overflow.max_height = Some(f64::INFINITY);
            overflow.alignment = Alignment::TOP_LEFT;
            overflow.child(child).into_widget()
        };
        let mut clip = ClipRect::new();
        clip.clip_behavior = widget.clip_behavior;
        let content = clip.child(Transform::new(value).child(child));
        let handle: Handle = cx.handle();
        let gestures = GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_scale_start(move |cx, d: &ScaleStartDetails| interaction_start(cx, handle, d))
            .on_scale_update(move |cx, d: &ScaleUpdateDetails| interaction_update(cx, handle, d))
            .on_scale_end(move |cx, d: &ScaleEndDetails| interaction_end(cx, handle, d))
            .child(content);
        Listener::new()
            .on_pointer_signal(move |cx, event| wheel(cx, handle, event))
            .child(gestures)
            .into_widget()
    }
}

impl StateHandle<InteractiveViewerState> {
    /// The controller the viewer uses (its own when none was given).
    pub fn transformation_controller(&self, cx: &impl OwnerContext) -> Option<TransformationController> {
        self.read(cx, |s| s.attached).flatten()
    }
}
