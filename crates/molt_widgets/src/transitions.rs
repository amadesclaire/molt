//! Explicit transitions: widgets that show an animation value their parent
//! passes in.
//!
//! Flutter's transitions listen to an `Animation`. molt has no listenables:
//! the parent [`State`](crate::State) owns its `AnimationController`, ticks
//! it in [`on_tick`](crate::State::on_tick), rebuilds, and passes the
//! controller's current value (a plain `f64` or `Offset`) to the transition
//! during `build`.
//!
//! [`FadeTransition`], [`ScaleTransition`], [`RotationTransition`] and
//! [`SlideTransition`] are render-object widgets whose updates only mark
//! paint, so running them never lays anything out.
//! [`FractionalTranslation`](crate::FractionalTranslation) is the
//! translation they build on.

use std::f64::consts::TAU;

use molt_core::{Affine, Alignment, Axis, Offset};
use molt_render::{RenderFractionalTranslation, RenderOpacity, RenderTransform};

use crate::basic::{Align, ClipRect};
use crate::context::BuildCx;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, StatelessWidget, Widget};

/// Paints its child with the opacity its parent passes in. Flutter's
/// `FadeTransition`. Paint-only.
#[derive(Clone, Debug)]
pub struct FadeTransition {
    /// From 0 (invisible) to 1 (opaque).
    pub opacity: f64,
    /// The child.
    pub child: Option<Widget>,
}

impl FadeTransition {
    /// A fade at `opacity` with no child yet.
    pub fn new(opacity: f64) -> Self {
        Self { opacity, child: None }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl RenderObjectWidget for FadeTransition {
    type Render = RenderOpacity;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderOpacity {
        RenderOpacity::new(self.opacity)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderOpacity>) {
        render.paint_if(|r| r.opacity != self.opacity, |r| r.opacity = self.opacity);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Updates a [`RenderTransform`] to `transform` about `alignment`, marking
/// paint only.
fn update_transform(render: &mut RenderMut<'_, RenderTransform>, transform: Affine, alignment: Alignment) {
    render.paint_if(
        |r| r.transform != transform || r.alignment != Some(alignment) || r.origin.is_some(),
        |r| {
            r.transform = transform;
            r.alignment = Some(alignment);
            r.origin = None;
        },
    );
}

fn transform_render(transform: Affine, alignment: Alignment) -> RenderTransform {
    RenderTransform {
        transform,
        origin: None,
        alignment: Some(alignment),
        transform_hit_tests: true,
    }
}

/// Scales its child by the factor its parent passes in, about `alignment`.
/// Flutter's `ScaleTransition`. Paint-only.
#[derive(Clone, Debug)]
pub struct ScaleTransition {
    /// The scale factor.
    pub scale: f64,
    /// The pivot, relative to the child's size.
    pub alignment: Alignment,
    /// The child.
    pub child: Option<Widget>,
}

impl ScaleTransition {
    /// A centered scale with no child yet.
    pub fn new(scale: f64) -> Self {
        Self {
            scale,
            alignment: Alignment::CENTER,
            child: None,
        }
    }

    /// Sets the pivot.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    fn transform(&self) -> Affine {
        Affine::scale(self.scale, self.scale)
    }
}

impl RenderObjectWidget for ScaleTransition {
    type Render = RenderTransform;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderTransform {
        transform_render(self.transform(), self.alignment)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderTransform>) {
        update_transform(render, self.transform(), self.alignment);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Rotates its child by the number of turns its parent passes in, about
/// `alignment`. Flutter's `RotationTransition`. Paint-only.
#[derive(Clone, Debug)]
pub struct RotationTransition {
    /// The rotation in turns (1.0 is 360 degrees clockwise).
    pub turns: f64,
    /// The pivot, relative to the child's size.
    pub alignment: Alignment,
    /// The child.
    pub child: Option<Widget>,
}

impl RotationTransition {
    /// A centered rotation with no child yet.
    pub fn new(turns: f64) -> Self {
        Self {
            turns,
            alignment: Alignment::CENTER,
            child: None,
        }
    }

    /// Sets the pivot.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    fn transform(&self) -> Affine {
        Affine::rotate(self.turns * TAU)
    }
}

impl RenderObjectWidget for RotationTransition {
    type Render = RenderTransform;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderTransform {
        transform_render(self.transform(), self.alignment)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderTransform>) {
        update_transform(render, self.transform(), self.alignment);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Translates its child by the fraction of its size its parent passes in.
/// Flutter's `SlideTransition`, on
/// [`RenderFractionalTranslation`]. Paint-only.
#[derive(Clone, Debug)]
pub struct SlideTransition {
    /// The translation as a fraction of the child's size.
    pub position: Offset,
    /// Whether hit tests are translated too.
    pub transform_hit_tests: bool,
    /// The child.
    pub child: Option<Widget>,
}

impl SlideTransition {
    /// A slide to `position` with no child yet.
    pub fn new(position: Offset) -> Self {
        Self {
            position,
            transform_hit_tests: true,
            child: None,
        }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl RenderObjectWidget for SlideTransition {
    type Render = RenderFractionalTranslation;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderFractionalTranslation {
        RenderFractionalTranslation {
            translation: self.position,
            transform_hit_tests: self.transform_hit_tests,
        }
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderFractionalTranslation>,
    ) {
        render.paint_if(
            |r| r.translation != self.position || r.transform_hit_tests != self.transform_hit_tests,
            |r| {
                r.translation = self.position;
                r.transform_hit_tests = self.transform_hit_tests;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Clips its child to a fraction of its size along one axis, and takes
/// that much space. Flutter's `SizeTransition`, composed of [`ClipRect`]
/// and [`Align`] the same way. Unlike the other transitions it changes
/// layout.
#[derive(Clone, Debug)]
pub struct SizeTransition {
    /// The axis that shrinks.
    pub axis: Axis,
    /// The fraction of the child's extent along `axis` that is shown.
    /// Negative values count as zero.
    pub size_factor: f64,
    /// Where the child sits along `axis` while clipped: -1 at the start, 1
    /// at the end.
    pub axis_alignment: f64,
    /// The child.
    pub child: Option<Widget>,
}

impl SizeTransition {
    /// A vertical size transition showing `size_factor` of the child, with
    /// the child centered.
    pub fn new(size_factor: f64) -> Self {
        Self {
            axis: Axis::Vertical,
            size_factor,
            axis_alignment: 0.0,
            child: None,
        }
    }

    /// Sets the axis.
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    /// Sets the alignment along the axis.
    pub fn axis_alignment(mut self, axis_alignment: f64) -> Self {
        self.axis_alignment = axis_alignment;
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl StatelessWidget for SizeTransition {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let factor = self.size_factor.max(0.0);
        let (alignment, width_factor, height_factor) = match self.axis {
            Axis::Vertical => (Alignment::new(-1.0, self.axis_alignment), None, Some(factor)),
            Axis::Horizontal => (Alignment::new(self.axis_alignment, -1.0), Some(factor), None),
        };
        let mut align = Align::new(alignment).factors(width_factor, height_factor);
        align.child.clone_from(&self.child);
        let mut clip = ClipRect::new();
        clip.child = Some(align.into_widget());
        clip.into_widget()
    }
}
