//! A minimal pointer listener, enough to drive state changes from taps in
//! tests. A full gesture system with an arena comes in a later crate.

use std::fmt;
use std::rc::Rc;

use molt_core::{BoxConstraints, Offset, Size};
use molt_render::{BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, RenderObject, TextBaseline};

use crate::context::{BuildCx, Callback, EventCx};
use crate::widget::{Children, RenderMut, RenderObjectWidget, Widget};

/// How a pointer listener takes part in hit testing, like Flutter's
/// `HitTestBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HitTestBehavior {
    /// Hit only when a child is hit.
    #[default]
    DeferToChild,
    /// Hit anywhere inside its bounds, and hides what is behind it.
    Opaque,
    /// Receives events anywhere inside its bounds when a child is hit or
    /// not, but lets targets behind it be hit too.
    Translucent,
}

/// A pass-through box that reports taps, like a minimal Flutter
/// `RenderPointerListener`. Sized by its child, or the smallest allowed size
/// without one.
#[derive(Clone, Default)]
pub struct RenderPointerListener {
    /// Called when a tap lands on this box (or a child, depending on
    /// `behavior`).
    pub on_tap: Option<Callback>,
    /// How hit testing treats this box.
    pub behavior: HitTestBehavior,
}

impl RenderPointerListener {
    /// Creates a listener.
    pub fn new(on_tap: Option<Callback>, behavior: HitTestBehavior) -> Self {
        Self { on_tap, behavior }
    }
}

impl fmt::Debug for RenderPointerListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderPointerListener")
            .field("on_tap", &self.on_tap.is_some())
            .field("behavior", &self.behavior)
            .finish()
    }
}

impl RenderObject for RenderPointerListener {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => {
                let size = ctx.layout_child(child, constraints);
                ctx.position_child(child, Offset::ZERO);
                size
            }
            None => constraints.smallest(),
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let hit = ctx.hit_test_children(position) || self.hit_test_self(position);
        if hit || self.behavior == HitTestBehavior::Translucent {
            ctx.add_self(position);
        }
        hit
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        self.behavior == HitTestBehavior::Opaque
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_width(c, height))
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_width(c, height))
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_min_intrinsic_height(c, width))
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.child()
            .map_or(0.0, |c| ctx.child_max_intrinsic_height(c, width))
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => ctx.child_dry_layout(child, constraints),
            None => constraints.smallest(),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        ctx.child_baseline(ctx.child()?, baseline)
    }
}

/// Reports taps on its child, like a minimal Flutter `GestureDetector` with
/// only `onTap`. Delivered by
/// [`BuildOwner::dispatch_tap`](crate::BuildOwner::dispatch_tap).
#[derive(Clone, Default)]
pub struct GestureDetector {
    /// Called on tap.
    pub on_tap: Option<Callback>,
    /// How hit testing treats this widget. `None` picks Flutter's default:
    /// `DeferToChild` with a child, `Translucent` without one.
    pub behavior: Option<HitTestBehavior>,
    /// The child.
    pub child: Option<Widget>,
}

impl GestureDetector {
    /// A detector with no child (hit anywhere inside its bounds).
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the tap callback.
    pub fn on_tap(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_tap = Some(Rc::new(f));
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl crate::IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the hit test behavior.
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = Some(behavior);
        self
    }

    /// The behavior in effect.
    pub fn effective_behavior(&self) -> HitTestBehavior {
        self.behavior.unwrap_or(if self.child.is_some() {
            HitTestBehavior::DeferToChild
        } else {
            HitTestBehavior::Translucent
        })
    }
}

impl fmt::Debug for GestureDetector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GestureDetector")
            .field("on_tap", &self.on_tap.is_some())
            .field("behavior", &self.behavior)
            .field("child", &self.child)
            .finish()
    }
}

fn same_callback(a: Option<&Callback>, b: Option<&Callback>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

impl RenderObjectWidget for GestureDetector {
    type Render = RenderPointerListener;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderPointerListener {
        RenderPointerListener::new(self.on_tap.clone(), self.effective_behavior())
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPointerListener>) {
        // A new callback changes nothing visible, but the render tree only
        // offers marking updates, so a changed callback costs a repaint.
        let behavior = self.effective_behavior();
        render.paint_if(
            |r| !same_callback(r.on_tap.as_ref(), self.on_tap.as_ref()) || r.behavior != behavior,
            |r| {
                r.on_tap.clone_from(&self.on_tap);
                r.behavior = behavior;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
