//! Implicit animations: widgets that animate to new values on their own.
//!
//! The core is [`ImplicitlyAnimatedWidget`]: a widget names a target value
//! of a [`Lerp`] type and builds its subtree from the current value. Every
//! implementor is a [`StatefulWidget`] whose
//! [`ImplicitlyAnimatedState`] owns an [`AnimationController`] and a
//! [`Tween`] as plain fields, ticks the controller from
//! [`State::on_tick`] and rebuilds while it runs. When the parent rebuilds
//! with a different target, the tween restarts from the current value, as
//! in Flutter's `ImplicitlyAnimatedWidgetState`.
//!
//! [`TweenAnimationBuilder`] is the closure-based form. The `Animated*`
//! widgets are thin implementors that build the matching basic widget, so
//! an [`AnimatedOpacity`], [`AnimatedScale`], [`AnimatedRotation`] or
//! [`AnimatedSlide`] only repaints while it runs.

use std::f64::consts::TAU;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Animatable, AnimationController, Curve, Lerp, Linear, Tween};
use molt_core::{Affine, Alignment, BoxConstraints, Color, EdgeInsets, Offset};
use molt_paint::{Border, BoxDecoration, BoxShadow};
use molt_render::StackParentData;

use crate::basic::{Align, Container, Opacity, Padding, Positioned, Transform};
use crate::context::{BuildCx, Callback, EventCx, owner_of_mut};
use crate::extra::FractionalTranslation;
use crate::widget::{IntoWidget, State, StatefulWidget, Widget};

/// How an implicit animation runs: its duration, its curve and what to call
/// when it ends.
#[derive(Clone)]
pub struct AnimationSpec {
    /// How long a run to a new target takes.
    pub duration: Duration,
    /// The easing applied to the run.
    pub curve: Rc<dyn Curve>,
    /// Called when a run completes.
    pub on_end: Option<Callback>,
}

impl AnimationSpec {
    /// A linear animation taking `duration`, with no end callback.
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            curve: Rc::new(Linear),
            on_end: None,
        }
    }

    /// Sets the curve.
    pub fn curve(mut self, curve: impl Curve + 'static) -> Self {
        self.curve = Rc::new(curve);
        self
    }

    /// Sets the end callback.
    pub fn on_end(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_end = Some(Rc::new(f));
        self
    }
}

impl fmt::Debug for AnimationSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimationSpec")
            .field("duration", &self.duration)
            .field("curve", &self.curve)
            .field("on_end", &self.on_end.is_some())
            .finish()
    }
}

/// A widget that animates to its target whenever the target changes, like
/// Flutter's `ImplicitlyAnimatedWidget`. Implementing it makes the type a
/// [`StatefulWidget`] with [`ImplicitlyAnimatedState`] as its state.
///
/// On first build the value starts at [`initial`](Self::initial) (the
/// target when `None`) and runs to the target if they differ. When the
/// parent rebuilds with a different target, a new run starts from the
/// current value. [`build_animated`](Self::build_animated) builds the
/// subtree from the current value on every frame of a run.
pub trait ImplicitlyAnimatedWidget: 'static {
    /// The animated value.
    type Value: Lerp + Clone + PartialEq + 'static;

    /// Duration, curve and end callback.
    fn spec(&self) -> &AnimationSpec;

    /// The value to animate to.
    fn target(&self) -> Self::Value;

    /// The value to start from on first build. `None` starts at the target,
    /// so nothing animates until the target changes. The default is `None`.
    fn initial(&self) -> Option<Self::Value> {
        None
    }

    /// Builds the subtree showing `value`.
    fn build_animated(&self, cx: &mut BuildCx<'_>, value: &Self::Value) -> Widget;
}

impl<W: ImplicitlyAnimatedWidget> StatefulWidget for W {
    type State = ImplicitlyAnimatedState<W>;

    fn create_state(&self) -> Self::State {
        let target = self.target();
        ImplicitlyAnimatedState {
            controller: AnimationController::new(self.spec().duration),
            tween: Tween::new(target.clone(), target),
        }
    }
}

/// The state of every [`ImplicitlyAnimatedWidget`]: a controller from 0 to 1
/// and the tween it drives, both owned outright.
pub struct ImplicitlyAnimatedState<W: ImplicitlyAnimatedWidget> {
    controller: AnimationController,
    tween: Tween<W::Value>,
}

impl<W: ImplicitlyAnimatedWidget> ImplicitlyAnimatedState<W> {
    /// The current value for `widget`'s curve.
    pub fn value(&self, widget: &W) -> W::Value {
        let t = widget.spec().curve.transform(self.controller.value());
        self.tween.transform(t)
    }

    /// The controller, for inspection.
    pub fn controller(&self) -> &AnimationController {
        &self.controller
    }

    /// The tween being run.
    pub fn tween(&self) -> &Tween<W::Value> {
        &self.tween
    }

    /// Starts a run from the start of the tween.
    fn run(&mut self, cx: &mut BuildCx<'_>) {
        self.controller.forward(Some(0.0));
        if self.controller.is_animating() {
            cx.start_ticker();
        }
    }
}

impl<W: ImplicitlyAnimatedWidget> fmt::Debug for ImplicitlyAnimatedState<W>
where
    W::Value: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImplicitlyAnimatedState")
            .field("controller", &self.controller)
            .field("tween", &self.tween)
            .finish()
    }
}

impl<W: ImplicitlyAnimatedWidget> State<W> for ImplicitlyAnimatedState<W> {
    fn init_state(&mut self, widget: &W, cx: &mut BuildCx<'_>) {
        let target = widget.target();
        let begin = widget.initial().unwrap_or_else(|| target.clone());
        let animate = begin != target;
        self.tween = Tween::new(begin, target);
        if animate {
            self.run(cx);
        }
    }

    fn did_update_widget_with_cx(&mut self, _old: &W, new: &W, cx: &mut BuildCx<'_>) {
        self.controller.duration = new.spec().duration;
        let target = new.target();
        if target != self.tween.end {
            // Flutter's `_updateTween`: begin at the current value, read
            // with the new curve.
            let current = self.value(new);
            self.tween = Tween::new(current, target);
            self.run(cx);
        }
    }

    fn on_tick(&mut self, widget: &W, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let result = self.controller.tick(elapsed);
        if result.changed {
            cx.mark_needs_build();
        }
        if !result.animating {
            cx.stop_ticker();
            if self.controller.is_completed()
                && let Some(on_end) = &widget.spec().on_end
            {
                on_end(&mut EventCx::new(owner_of_mut(cx)));
            }
        }
    }

    fn build(&mut self, widget: &W, cx: &mut BuildCx<'_>) -> Widget {
        let value = self.value(widget);
        widget.build_animated(cx, &value)
    }

    fn dispose(&mut self) {
        self.controller.stop();
    }
}

/// Adds the spec and child builder methods every implicit widget shares.
macro_rules! animated_common {
    ($ty:ident) => {
        impl $ty {
            /// Sets the curve.
            pub fn curve(mut self, curve: impl Curve + 'static) -> Self {
                self.spec.curve = Rc::new(curve);
                self
            }

            /// Sets the end callback.
            pub fn on_end(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
                self.spec.on_end = Some(Rc::new(f));
                self
            }

            /// Sets the child.
            pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
                self.child = Some(child.into_widget());
                self
            }
        }
    };
}

/// `b` when either side is missing (the value jumps), otherwise the lerp.
fn lerp_option<T: Lerp + Clone>(a: Option<&T>, b: Option<&T>, t: f64) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(T::lerp(a, b, t)),
        (_, b) => b.cloned(),
    }
}

/// `b` when either side is missing, otherwise `f(a, b)`.
fn lerp_option_with<T: Clone>(a: Option<&T>, b: Option<&T>, f: impl FnOnce(&T, &T) -> T) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(f(a, b)),
        (_, b) => b.cloned(),
    }
}

// ---------------------------------------------------------------------------
// TweenAnimationBuilder.

/// The builder closure of a [`TweenAnimationBuilder`]: context, current
/// value and the builder's `child`.
pub type TweenBuilderFn<T> = dyn Fn(&mut BuildCx<'_>, &T, Option<&Widget>) -> Widget;

/// Animates a value of any [`Lerp`] type to `end` and builds from it.
/// Flutter's `TweenAnimationBuilder`.
///
/// Starts at `begin` (or at `end` when `None`, so nothing animates at
/// first). When the parent rebuilds with a different `end`, the value runs
/// from where it is to the new end. `child` is handed to the builder
/// unchanged, for subtrees that do not depend on the value.
pub struct TweenAnimationBuilder<T> {
    /// Where the first run starts. `None` starts at `end`.
    pub begin: Option<T>,
    /// The target.
    pub end: T,
    /// Duration, curve and end callback.
    pub spec: AnimationSpec,
    /// Builds from the current value.
    pub builder: Rc<TweenBuilderFn<T>>,
    /// Passed to the builder.
    pub child: Option<Widget>,
}

impl<T: Lerp + Clone + PartialEq + 'static> TweenAnimationBuilder<T> {
    /// Animates to `end` over `duration`, linearly, building with `builder`.
    pub fn new(
        end: T,
        duration: Duration,
        builder: impl Fn(&mut BuildCx<'_>, &T, Option<&Widget>) -> Widget + 'static,
    ) -> Self {
        Self {
            begin: None,
            end,
            spec: AnimationSpec::new(duration),
            builder: Rc::new(builder),
            child: None,
        }
    }

    /// Sets where the first run starts.
    pub fn begin(mut self, begin: T) -> Self {
        self.begin = Some(begin);
        self
    }

    /// Sets the curve.
    pub fn curve(mut self, curve: impl Curve + 'static) -> Self {
        self.spec.curve = Rc::new(curve);
        self
    }

    /// Sets the end callback.
    pub fn on_end(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.spec.on_end = Some(Rc::new(f));
        self
    }

    /// Sets the child passed to the builder.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl<T: Clone> Clone for TweenAnimationBuilder<T> {
    fn clone(&self) -> Self {
        Self {
            begin: self.begin.clone(),
            end: self.end.clone(),
            spec: self.spec.clone(),
            builder: Rc::clone(&self.builder),
            child: self.child.clone(),
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for TweenAnimationBuilder<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TweenAnimationBuilder")
            .field("begin", &self.begin)
            .field("end", &self.end)
            .field("spec", &self.spec)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl<T: Lerp + Clone + PartialEq + 'static> ImplicitlyAnimatedWidget for TweenAnimationBuilder<T> {
    type Value = T;

    fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    fn target(&self) -> T {
        self.end.clone()
    }

    fn initial(&self) -> Option<T> {
        self.begin.clone()
    }

    fn build_animated(&self, cx: &mut BuildCx<'_>, value: &T) -> Widget {
        (self.builder)(cx, value, self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// Implicit widgets.

/// Defines an implicit widget with one animated field of a [`Lerp`] type.
macro_rules! simple_animated {
    (
        $(#[$meta:meta])*
        $name:ident { $field:ident : $ty:ty }, |$this:ident, $value:ident, $child:ident| $build:expr
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug)]
        pub struct $name {
            /// The target.
            pub $field: $ty,
            /// Duration, curve and end callback.
            pub spec: AnimationSpec,
            /// The child.
            pub child: Option<Widget>,
        }

        impl $name {
            /// Animates to the given target over `duration`, linearly.
            pub fn new($field: $ty, duration: Duration) -> Self {
                Self {
                    $field,
                    spec: AnimationSpec::new(duration),
                    child: None,
                }
            }
        }

        animated_common!($name);

        impl ImplicitlyAnimatedWidget for $name {
            type Value = $ty;

            fn spec(&self) -> &AnimationSpec {
                &self.spec
            }

            fn target(&self) -> $ty {
                self.$field.clone()
            }

            fn build_animated(&self, _cx: &mut BuildCx<'_>, $value: &$ty) -> Widget {
                let $this = self;
                let $child = $this.child.clone();
                $build
            }
        }
    };
}

simple_animated! {
    /// Animates the opacity of its child. Flutter's `AnimatedOpacity`. Each
    /// frame only repaints: [`Opacity`] changes are paint-only.
    AnimatedOpacity { opacity: f64 }, |_this, value, child| {
        let mut w = Opacity::new(*value);
        w.child = child;
        w.into_widget()
    }
}

simple_animated! {
    /// Animates the padding around its child. Flutter's `AnimatedPadding`.
    AnimatedPadding { padding: EdgeInsets }, |_this, value, child| {
        let mut w = Padding::new(*value);
        w.child = child;
        w.into_widget()
    }
}

simple_animated! {
    /// Animates the slide of its child, as a fraction of its size. Flutter's
    /// `AnimatedSlide`, built on [`FractionalTranslation`]. Paint-only.
    AnimatedSlide { offset: Offset }, |_this, value, child| {
        let mut w = FractionalTranslation::new(*value);
        w.child = child;
        w.into_widget()
    }
}

/// Animates the scale of its child about `alignment`. Flutter's
/// `AnimatedScale`, built on [`Transform`]. Paint-only.
#[derive(Clone, Debug)]
pub struct AnimatedScale {
    /// The target scale factor.
    pub scale: f64,
    /// The pivot, relative to the child's size.
    pub alignment: Alignment,
    /// Duration, curve and end callback.
    pub spec: AnimationSpec,
    /// The child.
    pub child: Option<Widget>,
}

impl AnimatedScale {
    /// Animates to `scale` over `duration`, about the center.
    pub fn new(scale: f64, duration: Duration) -> Self {
        Self {
            scale,
            alignment: Alignment::CENTER,
            spec: AnimationSpec::new(duration),
            child: None,
        }
    }

    /// Sets the pivot.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }
}

animated_common!(AnimatedScale);

impl ImplicitlyAnimatedWidget for AnimatedScale {
    type Value = f64;

    fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    fn target(&self) -> f64 {
        self.scale
    }

    fn build_animated(&self, _cx: &mut BuildCx<'_>, value: &f64) -> Widget {
        let mut t = Transform::new(Affine::scale(*value, *value)).alignment(self.alignment);
        t.child.clone_from(&self.child);
        t.into_widget()
    }
}

/// Animates the rotation of its child about `alignment`, in full turns.
/// Flutter's `AnimatedRotation`, built on [`Transform`]. Paint-only.
#[derive(Clone, Debug)]
pub struct AnimatedRotation {
    /// The target rotation in turns (1.0 is 360 degrees clockwise).
    pub turns: f64,
    /// The pivot, relative to the child's size.
    pub alignment: Alignment,
    /// Duration, curve and end callback.
    pub spec: AnimationSpec,
    /// The child.
    pub child: Option<Widget>,
}

impl AnimatedRotation {
    /// Animates to `turns` over `duration`, about the center.
    pub fn new(turns: f64, duration: Duration) -> Self {
        Self {
            turns,
            alignment: Alignment::CENTER,
            spec: AnimationSpec::new(duration),
            child: None,
        }
    }

    /// Sets the pivot.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }
}

animated_common!(AnimatedRotation);

impl ImplicitlyAnimatedWidget for AnimatedRotation {
    type Value = f64;

    fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    fn target(&self) -> f64 {
        self.turns
    }

    fn build_animated(&self, _cx: &mut BuildCx<'_>, value: &f64) -> Widget {
        let mut t = Transform::new(Affine::rotate(*value * TAU)).alignment(self.alignment);
        t.child.clone_from(&self.child);
        t.into_widget()
    }
}

/// The animated values of an [`AnimatedAlign`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlignValues {
    /// Where the child goes.
    pub alignment: Alignment,
    /// Own width as a multiple of the child's, or `None` to expand.
    pub width_factor: Option<f64>,
    /// Own height as a multiple of the child's, or `None` to expand.
    pub height_factor: Option<f64>,
}

impl Lerp for AlignValues {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Self {
            alignment: Alignment::lerp(a.alignment, b.alignment, t),
            width_factor: lerp_option(a.width_factor.as_ref(), b.width_factor.as_ref(), t),
            height_factor: lerp_option(a.height_factor.as_ref(), b.height_factor.as_ref(), t),
        }
    }
}

/// Animates the alignment (and size factors) of its child. Flutter's
/// `AnimatedAlign`.
#[derive(Clone, Debug)]
pub struct AnimatedAlign {
    /// The target alignment and factors.
    pub values: AlignValues,
    /// Duration, curve and end callback.
    pub spec: AnimationSpec,
    /// The child.
    pub child: Option<Widget>,
}

impl AnimatedAlign {
    /// Animates to `alignment` over `duration`, linearly, with no factors.
    pub fn new(alignment: Alignment, duration: Duration) -> Self {
        Self {
            values: AlignValues {
                alignment,
                width_factor: None,
                height_factor: None,
            },
            spec: AnimationSpec::new(duration),
            child: None,
        }
    }

    /// Sets the size factors.
    pub fn factors(mut self, width_factor: Option<f64>, height_factor: Option<f64>) -> Self {
        self.values.width_factor = width_factor;
        self.values.height_factor = height_factor;
        self
    }
}

animated_common!(AnimatedAlign);

impl ImplicitlyAnimatedWidget for AnimatedAlign {
    type Value = AlignValues;

    fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    fn target(&self) -> AlignValues {
        self.values
    }

    fn build_animated(&self, _cx: &mut BuildCx<'_>, value: &AlignValues) -> Widget {
        let mut align = Align::new(value.alignment).factors(value.width_factor, value.height_factor);
        align.child.clone_from(&self.child);
        align.into_widget()
    }
}

/// The animated edges and size of an [`AnimatedPositioned`]. An edge that
/// is set on only one side of a run jumps to its new state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PositionValues(pub StackParentData);

impl Lerp for PositionValues {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let (a, b) = (&a.0, &b.0);
        let f = |a: Option<f64>, b: Option<f64>| lerp_option(a.as_ref(), b.as_ref(), t);
        Self(StackParentData {
            left: f(a.left, b.left),
            top: f(a.top, b.top),
            right: f(a.right, b.right),
            bottom: f(a.bottom, b.bottom),
            width: f(a.width, b.width),
            height: f(a.height, b.height),
        })
    }
}

/// Animates the position of a child of a [`Stack`](crate::Stack). Flutter's
/// `AnimatedPositioned`. Builds a [`Positioned`].
#[derive(Clone, Debug)]
pub struct AnimatedPositioned {
    /// The target edges and size.
    pub values: PositionValues,
    /// Duration, curve and end callback.
    pub spec: AnimationSpec,
    /// The child.
    pub child: Widget,
}

impl AnimatedPositioned {
    /// An animated positioned child with nothing set yet.
    pub fn new<M>(child: impl IntoWidget<M>, duration: Duration) -> Self {
        Self {
            values: PositionValues::default(),
            spec: AnimationSpec::new(duration),
            child: child.into_widget(),
        }
    }

    /// Sets the left edge.
    pub fn left(mut self, value: f64) -> Self {
        self.values.0.left = Some(value);
        self
    }

    /// Sets the top edge.
    pub fn top(mut self, value: f64) -> Self {
        self.values.0.top = Some(value);
        self
    }

    /// Sets the right edge.
    pub fn right(mut self, value: f64) -> Self {
        self.values.0.right = Some(value);
        self
    }

    /// Sets the bottom edge.
    pub fn bottom(mut self, value: f64) -> Self {
        self.values.0.bottom = Some(value);
        self
    }

    /// Sets the width.
    pub fn width(mut self, value: f64) -> Self {
        self.values.0.width = Some(value);
        self
    }

    /// Sets the height.
    pub fn height(mut self, value: f64) -> Self {
        self.values.0.height = Some(value);
        self
    }

    /// Sets the curve.
    pub fn curve(mut self, curve: impl Curve + 'static) -> Self {
        self.spec.curve = Rc::new(curve);
        self
    }

    /// Sets the end callback.
    pub fn on_end(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.spec.on_end = Some(Rc::new(f));
        self
    }
}

impl ImplicitlyAnimatedWidget for AnimatedPositioned {
    type Value = PositionValues;

    fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    fn target(&self) -> PositionValues {
        self.values
    }

    fn build_animated(&self, _cx: &mut BuildCx<'_>, value: &PositionValues) -> Widget {
        Positioned {
            data: value.0,
            child: self.child.clone(),
        }
        .into_widget()
    }
}

/// The animated properties of an [`AnimatedContainer`]. A property set on
/// only one side of a run jumps to its new state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContainerValues {
    /// Aligns the child inside the container.
    pub alignment: Option<Alignment>,
    /// Space inside the decoration, around the child.
    pub padding: Option<EdgeInsets>,
    /// Background color.
    pub color: Option<Color>,
    /// Painted behind the child. Color, border, border radius and (equally
    /// long) shadow lists animate; gradient, blend mode and shape switch to
    /// the target at once.
    pub decoration: Option<BoxDecoration>,
    /// Fixed width.
    pub width: Option<f64>,
    /// Fixed height.
    pub height: Option<f64>,
    /// Extra constraints.
    pub constraints: Option<BoxConstraints>,
    /// Space outside the decoration.
    pub margin: Option<EdgeInsets>,
    /// Transform, animated coefficient by coefficient.
    pub transform: Option<Affine>,
}

fn lerp_affine(a: &Affine, b: &Affine, t: f64) -> Affine {
    let (a, b) = (a.coeffs(), b.coeffs());
    let mut out = [0.0; 6];
    for (i, v) in out.iter_mut().enumerate() {
        *v = f64::lerp(&a[i], &b[i], t);
    }
    Affine::new(out)
}

fn lerp_decoration(a: &BoxDecoration, b: &BoxDecoration, t: f64) -> BoxDecoration {
    let box_shadow = if a.box_shadow.len() == b.box_shadow.len() {
        a.box_shadow
            .iter()
            .zip(&b.box_shadow)
            .map(|(a, b)| BoxShadow::lerp(a, b, t))
            .collect()
    } else {
        b.box_shadow.clone()
    };
    BoxDecoration {
        color: lerp_option(a.color.as_ref(), b.color.as_ref(), t),
        border: lerp_option_with(a.border.as_ref(), b.border.as_ref(), |a, b| Border::lerp(a, b, t)),
        border_radius: lerp_option(a.border_radius.as_ref(), b.border_radius.as_ref(), t),
        box_shadow,
        ..b.clone()
    }
}

impl Lerp for ContainerValues {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Self {
            alignment: lerp_option(a.alignment.as_ref(), b.alignment.as_ref(), t),
            padding: lerp_option(a.padding.as_ref(), b.padding.as_ref(), t),
            color: lerp_option(a.color.as_ref(), b.color.as_ref(), t),
            decoration: lerp_option_with(a.decoration.as_ref(), b.decoration.as_ref(), |a, b| {
                lerp_decoration(a, b, t)
            }),
            width: lerp_option(a.width.as_ref(), b.width.as_ref(), t),
            height: lerp_option(a.height.as_ref(), b.height.as_ref(), t),
            constraints: lerp_option(a.constraints.as_ref(), b.constraints.as_ref(), t),
            margin: lerp_option(a.margin.as_ref(), b.margin.as_ref(), t),
            transform: lerp_option_with(a.transform.as_ref(), b.transform.as_ref(), |a, b| {
                lerp_affine(a, b, t)
            }),
        }
    }
}

/// A [`Container`] that animates its properties. Flutter's
/// `AnimatedContainer`.
#[derive(Clone, Debug)]
pub struct AnimatedContainer {
    /// The target properties.
    pub values: ContainerValues,
    /// Duration, curve and end callback.
    pub spec: AnimationSpec,
    /// The child.
    pub child: Option<Widget>,
}

impl AnimatedContainer {
    /// An empty animated container taking `duration` per run.
    pub fn new(duration: Duration) -> Self {
        Self {
            values: ContainerValues::default(),
            spec: AnimationSpec::new(duration),
            child: None,
        }
    }

    /// Sets the alignment.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.values.alignment = Some(alignment);
        self
    }

    /// Sets the padding.
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.values.padding = Some(padding);
        self
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.values.color = Some(color);
        self
    }

    /// Sets the decoration.
    pub fn decoration(mut self, decoration: BoxDecoration) -> Self {
        self.values.decoration = Some(decoration);
        self
    }

    /// Sets the width.
    pub fn width(mut self, width: f64) -> Self {
        self.values.width = Some(width);
        self
    }

    /// Sets the height.
    pub fn height(mut self, height: f64) -> Self {
        self.values.height = Some(height);
        self
    }

    /// Sets the constraints.
    pub fn constraints(mut self, constraints: BoxConstraints) -> Self {
        self.values.constraints = Some(constraints);
        self
    }

    /// Sets the margin.
    pub fn margin(mut self, margin: EdgeInsets) -> Self {
        self.values.margin = Some(margin);
        self
    }

    /// Sets the transform.
    pub fn transform(mut self, transform: Affine) -> Self {
        self.values.transform = Some(transform);
        self
    }
}

animated_common!(AnimatedContainer);

impl ImplicitlyAnimatedWidget for AnimatedContainer {
    type Value = ContainerValues;

    fn spec(&self) -> &AnimationSpec {
        &self.spec
    }

    fn target(&self) -> ContainerValues {
        self.values.clone()
    }

    fn build_animated(&self, _cx: &mut BuildCx<'_>, value: &ContainerValues) -> Widget {
        Container {
            alignment: value.alignment,
            padding: value.padding,
            color: value.color,
            decoration: value.decoration.clone(),
            width: value.width,
            height: value.height,
            constraints: value.constraints,
            margin: value.margin,
            transform: value.transform,
            child: self.child.clone(),
            ..Container::default()
        }
        .into_widget()
    }
}
