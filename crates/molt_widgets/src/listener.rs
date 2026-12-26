//! Pointer targets in the render tree and the widgets that make them:
//! [`Listener`] (raw pointer events) and [`MouseRegion`] (hover, enter,
//! exit, cursor), with [`RenderPointerListener`], [`RenderMouseRegion`]
//! and [`HitTestBehavior`].
//!
//! The render objects only take part in hit testing and remember which
//! element they belong to. The callbacks and recognizers live in the
//! [`BuildOwner`](crate::BuildOwner), keyed by that element, so replacing a
//! callback on rebuild touches neither layout nor paint. The owner's
//! pointer dispatch ([`BuildOwner::handle_pointer_event`](crate::BuildOwner::handle_pointer_event))
//! finds the targets along the hit test path and calls them.

use std::fmt;
use std::rc::Rc;

use molt_core::{BoxConstraints, Offset, Size};
use molt_gestures::PointerEvent;
use molt_render::{BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, RenderObject, TextBaseline};
use molt_semantics::{SemanticsActions, SemanticsConfiguration};

use crate::context::{BuildCx, EventCx, owner_of_mut};
use crate::element::ElementId;
use crate::input::{ListenerCallbacks, MouseRegionData};
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};

/// How a pointer target takes part in hit testing, like Flutter's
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

/// The mouse cursor a [`MouseRegion`] asks for. Flutter's
/// `SystemMouseCursors` plus `MouseCursor.defer`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MouseCursor {
    /// No preference: the next region below decides. The default.
    #[default]
    Defer,
    /// The platform's default arrow.
    Basic,
    /// A clickable element, usually a hand.
    Click,
    /// Selectable text, usually an I-beam.
    Text,
    /// An action that is not allowed.
    Forbidden,
    /// Busy, nothing can be done.
    Wait,
    /// Busy in the background, but usable.
    Progress,
    /// A crosshair for precise selection.
    Precise,
    /// Something can be moved.
    Move,
    /// Something can be grabbed.
    Grab,
    /// Something is being grabbed.
    Grabbing,
    /// Resizing horizontally.
    ResizeLeftRight,
    /// Resizing vertically.
    ResizeUpDown,
    /// Resizing a column.
    ResizeColumn,
    /// Resizing a row.
    ResizeRow,
    /// Hide the cursor.
    None,
}

/// Hit testing shared by the pointer targets: Flutter's
/// `RenderProxyBoxWithHitTestBehavior.hitTest`.
fn behavior_hit_test(ctx: &mut HitTestCtx<'_>, position: Offset, behavior: HitTestBehavior) -> bool {
    if !ctx.size().contains(position) {
        return false;
    }
    let hit = ctx.hit_test_children(position) || behavior == HitTestBehavior::Opaque;
    if hit || behavior == HitTestBehavior::Translucent {
        ctx.add_self(position);
    }
    hit
}

/// The proxy box protocol (layout, intrinsics, dry layout, baseline) of a
/// single-child pass-through render object.
macro_rules! proxy_box {
    () => {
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
    };
}

/// A pass-through box that is a pointer target: Flutter's
/// `RenderPointerListener`, used by [`Listener`] and by the gesture
/// detectors. Sized by its child, or the smallest allowed size without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderPointerListener {
    /// The element whose callbacks and recognizers this target stands for.
    pub element: ElementId,
    /// How hit testing treats this box.
    pub behavior: HitTestBehavior,
    /// The semantics actions this target handles (a
    /// [`GestureDetector`](crate::GestureDetector)'s tap and long press),
    /// added to the semantics of the enclosing node. Empty by default.
    pub semantics_actions: SemanticsActions,
}

impl RenderPointerListener {
    /// A target for `element`.
    pub fn new(element: ElementId, behavior: HitTestBehavior) -> Self {
        Self {
            element,
            behavior,
            semantics_actions: SemanticsActions::EMPTY,
        }
    }
}

impl RenderObject for RenderPointerListener {
    proxy_box!();

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        for action in self.semantics_actions.iter() {
            config.actions.insert(action);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        behavior_hit_test(ctx, position, self.behavior)
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        self.behavior == HitTestBehavior::Opaque
    }
}

/// A pass-through box that tracks the mouse: Flutter's
/// `RenderMouseRegion`. It always adds itself to the hit test result
/// inside its bounds (with the default opaque behavior), and with `opaque`
/// it also hides what is behind it from the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderMouseRegion {
    /// The element whose callbacks this region stands for.
    pub element: ElementId,
    /// How hit testing treats this box.
    pub behavior: HitTestBehavior,
    /// Whether regions and targets behind this one are hidden from hit
    /// testing where this one is hit.
    pub opaque: bool,
}

impl RenderObject for RenderMouseRegion {
    proxy_box!();

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        behavior_hit_test(ctx, position, self.behavior) && self.opaque
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        self.behavior == HitTestBehavior::Opaque
    }
}

/// Adds a builder method for an optional pointer event callback.
macro_rules! pointer_callbacks {
    ($ty:ident { $($field:ident: $doc:literal,)* }) => {
        impl $ty {
            $(
                #[doc = $doc]
                pub fn $field(mut self, f: impl Fn(&mut EventCx<'_>, &PointerEvent) + 'static) -> Self {
                    self.callbacks.$field = Some(Rc::new(f));
                    self
                }
            )*
        }
    };
}

/// Calls callbacks for raw pointer events on its child. Flutter's
/// `Listener`.
///
/// Down, move, up and cancel go to the targets hit when the pointer went
/// down, even when the pointer has left them since. Hover and signal
/// (scroll) events go to whatever is under the pointer. Every event arrives
/// in this widget's local coordinates (`local_position`, `local_delta`).
#[derive(Clone, Default)]
pub struct Listener {
    pub(crate) callbacks: ListenerCallbacks,
    /// How hit testing treats this widget. Default
    /// [`HitTestBehavior::DeferToChild`].
    pub behavior: HitTestBehavior,
    /// The child.
    pub child: Option<Widget>,
}

impl Listener {
    /// A listener with no callbacks and no child.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the hit test behavior.
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }
}

pointer_callbacks!(Listener {
    on_pointer_down: "Called when a pointer goes down on this widget.",
    on_pointer_move: "Called when a pointer that went down on this widget moves.",
    on_pointer_up: "Called when a pointer that went down on this widget comes up.",
    on_pointer_cancel: "Called when a pointer that went down on this widget is cancelled.",
    on_pointer_hover: "Called when a pointer that is not down moves over this widget.",
    on_pointer_signal: "Called for a scroll signal over this widget.",
    on_pointer_pan_zoom_start: "Called when a trackpad pan/zoom starts over this widget.",
    on_pointer_pan_zoom_update: "Called when a trackpad pan/zoom that started here changes.",
    on_pointer_pan_zoom_end: "Called when a trackpad pan/zoom that started here ends.",
});

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listener")
            .field("behavior", &self.behavior)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl RenderObjectWidget for Listener {
    type Render = RenderPointerListener;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderPointerListener {
        let element = cx.element();
        owner_of_mut(cx).set_listener(element, self.callbacks.clone());
        RenderPointerListener::new(element, self.behavior)
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPointerListener>) {
        let element = cx.element();
        owner_of_mut(cx).set_listener(element, self.callbacks.clone());
        render.paint_if(|r| r.behavior != self.behavior, |r| r.behavior = self.behavior);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Tracks the mouse over its child: enter, exit and hover callbacks and a
/// cursor. Flutter's `MouseRegion`.
///
/// Enter and exit are reported by the owner's mouse tracker, which
/// compares the regions under the mouse after every pointer event and after
/// every frame, so a region that moves under a still mouse gets them too.
/// Exits are reported deepest region first, enters outermost first, and
/// both before the hover event that caused them. A region that is removed
/// from the tree gets no exit, as in Flutter.
#[derive(Clone)]
pub struct MouseRegion {
    pub(crate) data: MouseRegionData,
    /// Whether this region hides regions and targets behind it from the
    /// mouse. Default true, as in Flutter.
    pub opaque: bool,
    /// How hit testing treats this widget. Default
    /// [`HitTestBehavior::Opaque`].
    pub behavior: HitTestBehavior,
    /// The child.
    pub child: Option<Widget>,
}

impl Default for MouseRegion {
    fn default() -> Self {
        Self {
            data: MouseRegionData::default(),
            opaque: true,
            behavior: HitTestBehavior::Opaque,
            child: None,
        }
    }
}

impl MouseRegion {
    /// A region with no callbacks, the deferring cursor and no child.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Called when the mouse enters the region.
    pub fn on_enter(mut self, f: impl Fn(&mut EventCx<'_>, &PointerEvent) + 'static) -> Self {
        self.data.on_enter = Some(Rc::new(f));
        self
    }

    /// Called when the mouse leaves the region.
    pub fn on_exit(mut self, f: impl Fn(&mut EventCx<'_>, &PointerEvent) + 'static) -> Self {
        self.data.on_exit = Some(Rc::new(f));
        self
    }

    /// Called when the mouse moves over the region without a button down.
    pub fn on_hover(mut self, f: impl Fn(&mut EventCx<'_>, &PointerEvent) + 'static) -> Self {
        self.data.on_hover = Some(Rc::new(f));
        self
    }

    /// Sets the cursor shown over the region.
    pub fn cursor(mut self, cursor: MouseCursor) -> Self {
        self.data.cursor = cursor;
        self
    }

    /// Sets whether the region hides what is behind it.
    pub fn opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    /// Sets the hit test behavior.
    pub fn behavior(mut self, behavior: HitTestBehavior) -> Self {
        self.behavior = behavior;
        self
    }
}

impl fmt::Debug for MouseRegion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MouseRegion")
            .field("cursor", &self.data.cursor)
            .field("opaque", &self.opaque)
            .field("behavior", &self.behavior)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl RenderObjectWidget for MouseRegion {
    type Render = RenderMouseRegion;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderMouseRegion {
        let element = cx.element();
        owner_of_mut(cx).set_mouse_region(element, self.data.clone());
        RenderMouseRegion {
            element,
            behavior: self.behavior,
            opaque: self.opaque,
        }
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderMouseRegion>) {
        let element = cx.element();
        owner_of_mut(cx).set_mouse_region(element, self.data.clone());
        render.paint_if(
            |r| r.behavior != self.behavior || r.opaque != self.opaque,
            |r| {
                r.behavior = self.behavior;
                r.opaque = self.opaque;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
