//! [`Scrollable`]: the widget that turns input into a scroll position and
//! the position into a viewport offset, plus [`ScrollController`],
//! [`ScrollableHandle`], [`ScrollConfiguration`] and [`ScrollBehavior`].
//!
//! # Where the state lives
//!
//! The [`ScrollPosition`] (from `molt_scroll`) is a plain field of the
//! scrollable's [`ScrollableState`]. Nothing else owns it: a
//! [`ScrollController`] and a [`ScrollableHandle`] are copyable ids that
//! the [`BuildOwner`] resolves to the attached state when they are used.
//!
//! # What the owner does each frame
//!
//! The widget layer steps from `molt_scroll`'s docs, in this order:
//!
//! 1. Input (drags, wheel, keys, semantics actions, controllers) changes the
//!    position directly, without rebuilding the scrollable. A position that
//!    starts a ballistic or driven motion starts the state's ticker, and
//!    [`State::on_tick`](crate::State::on_tick) calls
//!    [`ScrollPosition::tick`] with the time since the previous tick.
//! 2. At the start of every layout round of [`BuildOwner::pump`], the
//!    position's pixels are copied to the viewport's `offset` with the
//!    viewport's own setter (layout for `RenderViewport` and
//!    `RenderShrinkWrappingViewport`, paint only for
//!    `RenderSingleChildViewport`).
//! 3. After layout, a correction the viewport applied to its offset is fed
//!    back with [`ScrollPosition::correct_by`], then the viewport dimension
//!    and the content extents are applied. When the physics move the
//!    position to fit the new extents, the new pixels go back to the
//!    viewport and the frame lays out again.
//! 4. Queued [`ScrollNotification`]s are drained and bubbled up the element
//!    tree as data (see [`NotificationListener`](crate::NotificationListener))
//!    after every input event, after the frame's ticks and after layout.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use molt_animation::Curve;
use molt_core::{Axis, AxisDirection, Offset, Rect};
use molt_gestures::{
    DragStartBehavior, GestureEvent, HorizontalDragGestureRecognizer, PointerEvent, PointerEventKind,
    VerticalDragGestureRecognizer,
};
use molt_render::{
    RenderId, RenderShrinkWrappingViewport, RenderSingleChildViewport, RenderTree, RenderViewport,
};
use molt_scroll::{
    ClampingScrollPhysics, FixedScrollMetrics, PageScrollPhysics, ScrollMetrics, ScrollPhysics,
    ScrollPosition, ScrollPositionAlignmentPolicy, pixels_after_viewport_resize, pixels_from_page,
    platform_default_physics,
};

use crate::actions::{Actions, ScrollIncrementType, ScrollIntent};
use crate::context::{BuildCx, EventCx, OwnerContext, owner_of, owner_of_mut};
use crate::element::{ElementId, ElementKind};
use crate::gesture_detector::{RawGestureDetector, RecognizerFactory};
use crate::listener::{HitTestBehavior, Listener};
use crate::owner::BuildOwner;
use crate::traversal::TraversalDirection;
use crate::widget::{InheritedWidget, IntoWidget, State, StatefulWidget, Widget};

/// How long keyboard scrolling animates. Flutter's `ScrollAction` uses
/// 100 ms.
pub const SCROLL_ACTION_DURATION: Duration = Duration::from_millis(100);

/// How far a line scroll ([`ScrollIncrementType::Line`]) moves, Flutter's
/// `ScrollAction` value.
pub const SCROLL_LINE_INCREMENT: f64 = 50.0;

/// The share of the viewport a page scroll moves, Flutter's
/// `ScrollAction` and `RenderSemanticsGestureHandler.scrollFactor`.
pub const SCROLL_PAGE_FACTOR: f64 = 0.8;

/// `molt_core`'s axis direction as `molt_scroll`'s, which is the same enum
/// defined twice.
pub fn to_scroll_axis_direction(direction: AxisDirection) -> molt_scroll::AxisDirection {
    match direction {
        AxisDirection::Up => molt_scroll::AxisDirection::Up,
        AxisDirection::Right => molt_scroll::AxisDirection::Right,
        AxisDirection::Down => molt_scroll::AxisDirection::Down,
        AxisDirection::Left => molt_scroll::AxisDirection::Left,
    }
}

// ---------------------------------------------------------------------------
// Scroll behavior.

/// Which default physics scrollables below a [`ScrollConfiguration`] get.
/// Flutter's `ScrollBehavior`, reduced to the physics choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ScrollBehavior {
    /// Bouncing (iOS) physics instead of clamping (Android) physics. Default
    /// false: clamping, as Flutter on Linux, Windows and Android.
    pub bouncing: bool,
}

impl ScrollBehavior {
    /// Clamping physics, the default.
    pub const fn clamping() -> Self {
        Self { bouncing: false }
    }

    /// Bouncing physics.
    pub const fn bouncing() -> Self {
        Self { bouncing: true }
    }

    /// The physics this behavior gives scrollables: clamping or bouncing
    /// over range-maintaining physics, Flutter's `getScrollPhysics`.
    pub fn scroll_physics(&self) -> Box<dyn ScrollPhysics> {
        platform_default_physics(self.bouncing)
    }
}

/// Sets the [`ScrollBehavior`] of the scrollables below it. Flutter's
/// `ScrollConfiguration`.
#[derive(Clone, Debug)]
pub struct ScrollConfiguration {
    /// The behavior.
    pub behavior: ScrollBehavior,
    child: Widget,
}

impl ScrollConfiguration {
    /// `behavior` for the scrollables in `child`.
    pub fn new<M>(behavior: ScrollBehavior, child: impl IntoWidget<M>) -> Self {
        Self {
            behavior,
            child: child.into_widget(),
        }
    }

    /// The behavior in effect at `cx`: the nearest configuration's, or the
    /// default (clamping). Registers a dependency.
    pub fn of(cx: &mut BuildCx<'_>) -> ScrollBehavior {
        cx.depend_on::<Self>().map(|c| c.behavior).unwrap_or_default()
    }
}

impl InheritedWidget for ScrollConfiguration {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.behavior != old.behavior
    }
}

// ---------------------------------------------------------------------------
// Controller and handle.

/// Hands out process-unique controller ids.
fn next_controller_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Controls the scrollables it is given to. Flutter's `ScrollController`.
///
/// A controller is a cheap copyable id, like a
/// [`StateHandle`](crate::StateHandle): give it to a scroll view, keep a
/// copy in your state, and call it with any
/// [`OwnerContext`]. It holds no position itself; every call looks up the
/// attached [`Scrollable`] through the owner. With several scrollables
/// attached, the queries read the first one attached (Flutter asserts there
/// is exactly one) and the commands move all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollController {
    id: u64,
    initial_scroll_offset: f64,
}

impl Default for ScrollController {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollController {
    /// A new controller whose scrollables start at offset 0.
    pub fn new() -> Self {
        Self::with_initial_offset(0.0)
    }

    /// A new controller whose scrollables start at `offset`.
    pub fn with_initial_offset(offset: f64) -> Self {
        Self {
            id: next_controller_id(),
            initial_scroll_offset: if offset.is_finite() { offset } else { 0.0 },
        }
    }

    /// Where attached scrollables start.
    pub fn initial_scroll_offset(&self) -> f64 {
        self.initial_scroll_offset
    }

    /// The scrollables attached to this controller, first attached first.
    pub fn scrollables(&self, cx: &impl OwnerContext) -> Vec<ScrollableHandle> {
        let owner = owner_of(cx);
        owner
            .scroll
            .controllers
            .get(&self.id)
            .map(|list| {
                list.iter()
                    .filter(|&&e| owner.contains(e))
                    .map(|&element| ScrollableHandle { element })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The first attached scrollable.
    pub fn scrollable(&self, cx: &impl OwnerContext) -> Option<ScrollableHandle> {
        self.scrollables(cx).into_iter().next()
    }

    /// Whether any scrollable is attached. Flutter's `hasClients`.
    pub fn has_clients(&self, cx: &impl OwnerContext) -> bool {
        self.scrollable(cx).is_some()
    }

    /// The scroll offset of the first attached scrollable.
    pub fn offset(&self, cx: &impl OwnerContext) -> Option<f64> {
        self.scrollable(cx)?.pixels(cx)
    }

    /// The metrics of the first attached scrollable. Flutter's `position`.
    pub fn position(&self, cx: &impl OwnerContext) -> Option<FixedScrollMetrics> {
        self.scrollable(cx)?.metrics(cx)
    }

    /// Jumps every attached scrollable to `value`. Returns whether one was
    /// attached.
    pub fn jump_to(&self, cx: &mut impl OwnerContext, value: f64) -> bool {
        let targets = self.scrollables(cx);
        for target in &targets {
            target.jump_to(cx, value);
        }
        !targets.is_empty()
    }

    /// Animates every attached scrollable to `to` over `duration` along
    /// `curve`. Returns whether one was attached. The motion runs on the
    /// scrollable's ticker, so frames must be pumped.
    pub fn animate_to<C: Curve + Clone + 'static>(
        &self,
        cx: &mut impl OwnerContext,
        to: f64,
        duration: Duration,
        curve: C,
    ) -> bool {
        let targets = self.scrollables(cx);
        for target in &targets {
            target.animate_to(cx, to, duration, curve.clone());
        }
        !targets.is_empty()
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }
}

/// A copyable handle to one mounted [`Scrollable`], from
/// [`Scrollable::of`], [`ScrollController::scrollable`] or
/// [`ScrollableHandle::new`]. Flutter's `ScrollableState` as seen from
/// outside. Every call resolves the element through the owner; a handle to
/// an unmounted scrollable reads `None` and does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScrollableHandle {
    element: ElementId,
}

impl ScrollableHandle {
    /// The handle of the scrollable at `element`. Not checked until used.
    pub fn new(element: ElementId) -> Self {
        Self { element }
    }

    /// The scrollable's element.
    pub fn element(&self) -> ElementId {
        self.element
    }

    /// Whether the element is a mounted scrollable.
    pub fn is_mounted(&self, cx: &impl OwnerContext) -> bool {
        self.metrics(cx).is_some()
    }

    /// The position's current metrics.
    pub fn metrics(&self, cx: &impl OwnerContext) -> Option<FixedScrollMetrics> {
        owner_of(cx).with_state::<ScrollableState, _>(self.element, |s| s.position.metrics())
    }

    /// The scroll offset.
    pub fn pixels(&self, cx: &impl OwnerContext) -> Option<f64> {
        self.metrics(cx).map(|m| m.pixels)
    }

    /// Whether the position is dragged, held or moving.
    pub fn is_scrolling(&self, cx: &impl OwnerContext) -> Option<bool> {
        owner_of(cx).with_state::<ScrollableState, _>(self.element, |s| s.position.is_scrolling())
    }

    /// Runs `f` on the scroll position, then starts the scrollable's
    /// ticker if the position started a motion. Changes reach the viewport
    /// at the next frame, and notifications go out after the next input
    /// event or frame. Returns `None` if the scrollable is gone.
    pub fn with_position<R>(
        &self,
        cx: &mut impl OwnerContext,
        f: impl FnOnce(&mut ScrollPosition) -> R,
    ) -> Option<R> {
        owner_of_mut(cx).with_scroll_position(self.element, f)
    }

    /// Jumps to `value`. Returns false if the scrollable is gone.
    pub fn jump_to(&self, cx: &mut impl OwnerContext, value: f64) -> bool {
        self.with_position(cx, |p| p.jump_to(value)).is_some()
    }

    /// Animates to `to`. Returns false if the scrollable is gone.
    pub fn animate_to<C: Curve + 'static>(
        &self,
        cx: &mut impl OwnerContext,
        to: f64,
        duration: Duration,
        curve: C,
    ) -> bool {
        self.with_position(cx, |p| p.animate_to(to, duration, curve))
            .is_some()
    }
}

// ---------------------------------------------------------------------------
// The registry in the owner.

/// What the owner knows about scrolling widgets.
#[derive(Default)]
pub(crate) struct ScrollRegistry {
    /// Mounted scrollables.
    pub(crate) scrollables: HashSet<ElementId>,
    /// Mounted lazy slivers (their stateful elements).
    pub(crate) lazy_slivers: HashSet<ElementId>,
    /// Controller id to the scrollables attached to it, in attach order.
    pub(crate) controllers: HashMap<u64, Vec<ElementId>>,
    /// Layout rounds of the last frame.
    pub(crate) last_frame_rounds: usize,
}

/// Paging state of a scrollable driven by a
/// [`PageController`](crate::PageController).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PageConfig {
    /// The share of the viewport each page fills.
    pub(crate) viewport_fraction: f64,
    /// The page to show before the viewport size is known.
    pub(crate) initial_page: f64,
}

/// A viewport render object a scrollable drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewportRef {
    Sliver(RenderId),
    ShrinkWrap(RenderId),
    Single(RenderId),
}

/// What a viewport reports after layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewportDims {
    pub(crate) offset: f64,
    pub(crate) dimension: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) axis_direction: AxisDirection,
}

impl ViewportRef {
    pub(crate) fn classify(tree: &RenderTree, id: RenderId) -> Option<Self> {
        if tree.object::<RenderViewport>(id).is_some() {
            Some(Self::Sliver(id))
        } else if tree.object::<RenderShrinkWrappingViewport>(id).is_some() {
            Some(Self::ShrinkWrap(id))
        } else if tree.object::<RenderSingleChildViewport>(id).is_some() {
            Some(Self::Single(id))
        } else {
            None
        }
    }

    pub(crate) fn id(self) -> RenderId {
        match self {
            Self::Sliver(id) | Self::ShrinkWrap(id) | Self::Single(id) => id,
        }
    }

    pub(crate) fn dims(self, tree: &RenderTree) -> Option<ViewportDims> {
        match self {
            Self::Sliver(id) => tree.object::<RenderViewport>(id).map(|v| ViewportDims {
                offset: v.offset,
                dimension: v.viewport_dimension(),
                min: v.min_scroll_extent(),
                max: v.max_scroll_extent(),
                axis_direction: v.axis_direction,
            }),
            Self::ShrinkWrap(id) => tree
                .object::<RenderShrinkWrappingViewport>(id)
                .map(|v| ViewportDims {
                    offset: v.offset,
                    dimension: v.viewport_dimension(),
                    min: v.min_scroll_extent(),
                    max: v.max_scroll_extent(),
                    axis_direction: v.axis_direction,
                }),
            Self::Single(id) => tree
                .object::<RenderSingleChildViewport>(id)
                .map(|v| ViewportDims {
                    offset: v.offset,
                    dimension: v.viewport_dimension(),
                    min: v.min_scroll_extent(),
                    max: v.max_scroll_extent(),
                    axis_direction: v.axis_direction,
                }),
        }
    }

    pub(crate) fn set_offset(self, tree: &mut RenderTree, pixels: f64) -> bool {
        match self {
            Self::Sliver(id) => RenderViewport::set_offset(tree, id, pixels),
            Self::ShrinkWrap(id) => RenderShrinkWrappingViewport::set_offset(tree, id, pixels),
            Self::Single(id) => RenderSingleChildViewport::set_offset(tree, id, pixels),
        }
    }
}

/// What applying a viewport's layout to a position changed.
struct Applied {
    pixels: f64,
    can_drag_changed: bool,
    animating: bool,
}

// ---------------------------------------------------------------------------
// The widget.

/// Turns drags, wheel scrolls, keyboard and semantics actions into a scroll
/// position and shows it through a viewport. Flutter's `Scrollable`.
///
/// `viewport` must contain, as its first viewport render object, a
/// [`Viewport`](crate::Viewport), [`ShrinkWrappingViewport`](crate::ShrinkWrappingViewport)
/// or [`SingleChildViewport`](crate::SingleChildViewport) scrolling toward
/// `axis_direction`. Flutter takes a `viewportBuilder` that receives the
/// position; here the viewport is a plain widget and the owner copies the
/// position's pixels onto the viewport's render object every frame (see
/// the [module docs](self)), so scrolling rebuilds nothing.
///
/// Input:
///
/// - a vertical or horizontal drag recognizer, configured from the
///   physics' fling limits, only while the physics accept user offsets
///   (Flutter's `setCanDrag`); a pointer down holds a running motion;
/// - wheel scrolls through [`Listener::on_pointer_signal`], with Flutter's
///   pointer signal resolution kept simple: the deepest scrollable that
///   can move in the wheel's direction takes the signal, others ignore it;
/// - an [`Actions`] binding for [`ScrollIntent`] (Page Up/Down and
///   friends), animating by 80% of the viewport or 50 px per line;
/// - semantics scroll actions on the viewport node, through
///   [`BuildOwner::perform_semantics_action`].
#[derive(Clone)]
pub struct Scrollable {
    /// The direction in which the scroll offset increases.
    pub axis_direction: AxisDirection,
    /// The physics, applied on top of the [`ScrollConfiguration`]'s. `None`
    /// uses the configuration's alone.
    pub physics: Option<Rc<dyn ScrollPhysics>>,
    /// The controller to attach to.
    pub controller: Option<ScrollController>,
    /// When drags report their start.
    pub drag_start_behavior: DragStartBehavior,
    /// The viewport (see the type docs).
    pub viewport: Widget,
    pub(crate) page: Option<PageConfig>,
}

impl fmt::Debug for Scrollable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scrollable")
            .field("axis_direction", &self.axis_direction)
            .field("physics", &self.physics)
            .field("controller", &self.controller)
            .field("viewport", &self.viewport)
            .finish_non_exhaustive()
    }
}

impl Scrollable {
    /// A scrollable toward `axis_direction` showing `viewport`.
    pub fn new<M>(axis_direction: AxisDirection, viewport: impl IntoWidget<M>) -> Self {
        Self {
            axis_direction,
            physics: None,
            controller: None,
            drag_start_behavior: DragStartBehavior::Start,
            viewport: viewport.into_widget(),
            page: None,
        }
    }

    /// Sets the physics.
    pub fn physics(mut self, physics: impl ScrollPhysics + 'static) -> Self {
        self.physics = Some(Rc::new(physics));
        self
    }

    /// Sets shared physics.
    pub fn physics_rc(mut self, physics: Option<Rc<dyn ScrollPhysics>>) -> Self {
        self.physics = physics;
        self
    }

    /// Sets the controller.
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets when drags report their start.
    pub fn drag_start_behavior(mut self, behavior: DragStartBehavior) -> Self {
        self.drag_start_behavior = behavior;
        self
    }

    /// The nearest scrollable above the element of `cx` (not counting that
    /// element itself). Flutter's `Scrollable.maybeOf`; no dependency is
    /// registered.
    pub fn of(cx: &BuildCx<'_>) -> Option<ScrollableHandle> {
        Self::of_element(cx, cx.element())
    }

    /// The nearest scrollable strictly above `element`.
    pub fn of_element(cx: &impl OwnerContext, element: ElementId) -> Option<ScrollableHandle> {
        owner_of(cx)
            .enclosing_scrollable(element)
            .map(|element| ScrollableHandle { element })
    }

    /// Scrolls every scrollable around `target` so its render object shows
    /// at `alignment` (0 leading edge, 1 trailing edge, 0.5 centered),
    /// clamped into range, jumping when `duration` is zero and animating
    /// along Flutter's default `ease` curve otherwise. Flutter's
    /// `Scrollable.ensureVisible` with the explicit policy. Returns whether
    /// any scrollable was found.
    pub fn ensure_visible(
        cx: &mut impl OwnerContext,
        target: ElementId,
        alignment: f64,
        duration: Duration,
    ) -> bool {
        Self::ensure_visible_with(
            cx,
            target,
            alignment,
            duration,
            molt_animation::curves::EASE,
            ScrollPositionAlignmentPolicy::Explicit,
        )
    }

    /// [`ensure_visible`](Self::ensure_visible) with a curve and an
    /// alignment policy. The innermost scrollable reveals the target; each
    /// outer one reveals the scrollable inside it, as in Flutter. The
    /// target's rectangle is measured through paint transforms.
    pub fn ensure_visible_with<C: Curve + Clone + 'static>(
        cx: &mut impl OwnerContext,
        target: ElementId,
        alignment: f64,
        duration: Duration,
        curve: C,
        policy: ScrollPositionAlignmentPolicy,
    ) -> bool {
        let owner = owner_of_mut(cx);
        let Some(mut target_render) = owner.render_object_of(target) else {
            return false;
        };
        let mut context = target;
        let mut found = false;
        while let Some(scrollable) = owner.enclosing_scrollable(context) {
            found = true;
            if let Some(viewport) = owner.find_viewport(scrollable)
                && let Some(dims) = viewport.dims(&owner.render)
                && let Some(size) = owner.render.size(viewport.id())
                && let Some(rect) = rect_in_ancestor(&owner.render, target_render, viewport.id())
            {
                let (leading, extent) = match dims.axis_direction {
                    AxisDirection::Down => (rect.top, rect.height()),
                    AxisDirection::Right => (rect.left, rect.width()),
                    AxisDirection::Up => (size.height - rect.bottom, rect.height()),
                    AxisDirection::Left => (size.width - rect.right, rect.width()),
                };
                let curve = curve.clone();
                owner.with_scroll_position(scrollable, |p| {
                    p.ensure_visible(dims.offset + leading, extent, alignment, policy, duration, curve);
                });
            }
            match owner.render_object_of(scrollable) {
                Some(id) => target_render = id,
                None => break,
            }
            context = scrollable;
        }
        found
    }
}

/// The bounding rectangle of `id` in the coordinates of its ancestor
/// `ancestor`, through paint transforms. `None` if `ancestor` is not above
/// `id`.
fn rect_in_ancestor(tree: &RenderTree, id: RenderId, ancestor: RenderId) -> Option<Rect> {
    let size = tree.size(id)?;
    let mut current = id;
    while current != ancestor {
        current = tree.parent(current)?;
    }
    Some(
        tree.transform_to_ancestor(id, Some(ancestor))
            .transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, size)),
    )
}

/// The state of a [`Scrollable`]: its [`ScrollPosition`].
pub struct ScrollableState {
    position: ScrollPosition,
    physics_signature: String,
    controller: Option<ScrollController>,
    last_tick: Duration,
    can_drag: bool,
    page: Option<PageConfig>,
}

impl fmt::Debug for ScrollableState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScrollableState")
            .field("position", &self.position)
            .field("can_drag", &self.can_drag)
            .finish_non_exhaustive()
    }
}

impl ScrollableState {
    /// The scroll position.
    pub fn position(&self) -> &ScrollPosition {
        &self.position
    }

    /// Whether the drag recognizer is installed (the physics accept user
    /// offsets at the current extents).
    pub fn can_drag(&self) -> bool {
        self.can_drag
    }

    /// The physics for `widget` under `behavior`.
    fn resolve_physics(widget: &Scrollable, behavior: ScrollBehavior) -> Box<dyn ScrollPhysics> {
        let base = behavior.scroll_physics();
        match &widget.physics {
            Some(physics) => physics.apply_to(Some(&*base)),
            None => base,
        }
    }

    /// Applies a viewport's layout: Flutter's `applyViewportDimension` and
    /// `applyContentDimensions`, with the viewport's own offset correction
    /// fed back first and page keeping for page views.
    fn apply_dims(&mut self, dims: ViewportDims) -> Applied {
        let position = &mut self.position;
        // The owner copies pixels to the viewport before each layout, so a
        // difference now is the correction the viewport applied.
        let correction = dims.offset - position.pixels();
        if correction != 0.0 && correction.is_finite() {
            position.correct_by(correction);
        }
        if let Some(page) = &mut self.page {
            let old = position
                .has_viewport_dimension()
                .then(|| position.viewport_dimension());
            if old != Some(dims.dimension) {
                let pixels = match old {
                    Some(old) if old > 0.0 => pixels_after_viewport_resize(
                        position.pixels(),
                        old,
                        dims.dimension,
                        page.viewport_fraction,
                        page.initial_page,
                    ),
                    _ => pixels_from_page(page.initial_page, dims.dimension, page.viewport_fraction),
                };
                if dims.dimension > 0.0 {
                    position.correct_pixels(pixels);
                } else if old.is_some_and(|o| o > 0.0) {
                    // Remember the page while the viewport is empty.
                    page.initial_page = molt_scroll::page_from_pixels(
                        position.pixels(),
                        old.unwrap_or(0.0),
                        page.viewport_fraction,
                    );
                }
            }
        }
        position.apply_viewport_dimension(dims.dimension);
        // A refusal means the physics moved the pixels; the owner lays out
        // again with them and comes back here.
        let _accepted = position.apply_content_dimensions(dims.min, dims.max);
        let can_drag = position.can_drag();
        let can_drag_changed = can_drag != self.can_drag;
        self.can_drag = can_drag;
        Applied {
            pixels: position.pixels(),
            can_drag_changed,
            animating: position.is_animating(),
        }
    }
}

impl StatefulWidget for Scrollable {
    type State = ScrollableState;

    fn create_state(&self) -> ScrollableState {
        let initial = match (&self.controller, &self.page) {
            (Some(c), None) => c.initial_scroll_offset(),
            _ => 0.0,
        };
        ScrollableState {
            position: ScrollPosition::new(
                ClampingScrollPhysics::new(),
                initial,
                to_scroll_axis_direction(self.axis_direction),
            ),
            physics_signature: String::new(),
            controller: None,
            last_tick: Duration::ZERO,
            can_drag: false,
            page: self.page,
        }
    }
}

impl State<Scrollable> for ScrollableState {
    fn init_state(&mut self, widget: &Scrollable, cx: &mut BuildCx<'_>) {
        let element = cx.element();
        let owner = owner_of_mut(cx);
        owner.scroll.scrollables.insert(element);
        if let Some(controller) = widget.controller {
            owner.attach_controller(controller, element);
        }
        self.controller = widget.controller;
    }

    fn did_update_widget_with_cx(&mut self, old: &Scrollable, new: &Scrollable, cx: &mut BuildCx<'_>) {
        let element = cx.element();
        if old.controller != new.controller {
            let owner = owner_of_mut(cx);
            if let Some(controller) = old.controller {
                owner.detach_controller(controller, element);
            }
            if let Some(controller) = new.controller {
                owner.attach_controller(controller, element);
            }
            self.controller = new.controller;
        }
        if old.axis_direction != new.axis_direction {
            self.position
                .set_axis_direction(to_scroll_axis_direction(new.axis_direction));
        }
        if let (Some(page), Some(new_page)) = (&mut self.page, new.page) {
            page.viewport_fraction = new_page.viewport_fraction;
        } else {
            self.page = new.page;
        }
    }

    fn on_tick(&mut self, _widget: &Scrollable, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let dt = elapsed.saturating_sub(self.last_tick);
        self.last_tick = elapsed;
        if !self.position.tick(dt) {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &Scrollable, cx: &mut BuildCx<'_>) -> Widget {
        let behavior = ScrollConfiguration::of(cx);
        let physics = Self::resolve_physics(widget, behavior);
        let signature = format!("{physics:?}");
        if signature != self.physics_signature {
            self.physics_signature = signature;
            self.position.set_boxed_physics(physics.clone_box());
            if self.position.is_animating() {
                cx.start_ticker();
            }
        }
        let element = cx.element();
        let axis = widget.axis_direction.axis();
        let actions = Actions::new(widget.viewport.clone())
            .on::<ScrollIntent>(move |cx, intent| scroll_action(cx, element, *intent));
        // As in Flutter, the signal listener sits above the opaque detector,
        // so it is hit wherever the scrollable is.
        let mut detector = RawGestureDetector::new().behavior(HitTestBehavior::Opaque);
        if self.can_drag {
            detector =
                detector.recognizer(drag_factory(axis, &*physics, widget.drag_start_behavior, element));
        }
        Listener::new()
            .on_pointer_signal(move |cx, event| handle_pointer_signal(cx, element, axis, event))
            .child(detector.child(actions))
            .into_widget()
    }
}

/// The drag recognizer of a scrollable on `axis`, configured from
/// `physics`, Flutter's `ScrollableState.setCanDrag`.
fn drag_factory(
    axis: Axis,
    physics: &dyn ScrollPhysics,
    start: DragStartBehavior,
    element: ElementId,
) -> RecognizerFactory {
    let min_distance = physics.min_fling_distance();
    let min_velocity = physics.min_fling_velocity();
    let max_velocity = physics.max_fling_velocity();
    let handler = move |cx: &mut EventCx<'_>, event: &GestureEvent| handle_drag(cx, element, axis, event);
    match axis {
        Axis::Vertical => RecognizerFactory::new(
            VerticalDragGestureRecognizer::new,
            move |r: &mut VerticalDragGestureRecognizer| {
                r.drag_start_behavior = start;
                r.min_fling_distance = Some(min_distance);
                r.min_fling_velocity = Some(min_velocity);
                r.max_fling_velocity = Some(max_velocity);
            },
            handler,
        ),
        Axis::Horizontal => RecognizerFactory::new(
            HorizontalDragGestureRecognizer::new,
            move |r: &mut HorizontalDragGestureRecognizer| {
                r.drag_start_behavior = start;
                r.min_fling_distance = Some(min_distance);
                r.min_fling_velocity = Some(min_velocity);
                r.max_fling_velocity = Some(max_velocity);
            },
            handler,
        ),
    }
}

/// Flutter's `_handleDragDown`, `_handleDragStart`, `_handleDragUpdate`,
/// `_handleDragEnd` and `_handleDragCancel`.
fn handle_drag(cx: &mut EventCx<'_>, element: ElementId, axis: Axis, event: &GestureEvent) -> bool {
    let owner = cx.owner_mut();
    let along = |delta: Offset| match axis {
        Axis::Vertical => delta.dy,
        Axis::Horizontal => delta.dx,
    };
    let ran = match event {
        GestureEvent::DragDown(_) => owner.with_scroll_position(element, ScrollPosition::hold),
        GestureEvent::DragStart(d) => {
            let time = d.source_time_stamp;
            owner.with_scroll_position(element, |p| p.drag_start(time))
        }
        GestureEvent::DragUpdate(d) => {
            let delta = d.primary_delta.unwrap_or_else(|| along(d.delta));
            let time = d.source_time_stamp;
            owner.with_scroll_position(element, |p| p.drag_update(delta, time))
        }
        GestureEvent::DragEnd(d) => {
            let velocity = d.primary_velocity.unwrap_or(0.0);
            owner.with_scroll_position(element, |p| p.drag_end(velocity))
        }
        GestureEvent::DragCancel => owner.with_scroll_position(element, |p| {
            p.cancel_hold();
            p.drag_cancel();
        }),
        _ => None,
    };
    ran.is_some()
}

/// Wheel scrolling with simple pointer signal resolution: the first
/// (deepest) scrollable that can move takes the signal.
fn handle_pointer_signal(cx: &mut EventCx<'_>, element: ElementId, axis: Axis, event: &PointerEvent) {
    let PointerEventKind::Scroll { scroll_delta } = event.kind else {
        return;
    };
    let delta = match axis {
        Axis::Vertical => scroll_delta.dy,
        Axis::Horizontal => scroll_delta.dx,
    };
    let owner = cx.owner_mut();
    let wants = owner
        .with_state::<ScrollableState, _>(element, |s| {
            let p = &s.position;
            if delta == 0.0 || !delta.is_finite() || !p.can_drag() {
                return false;
            }
            let signed = if p.axis_direction().is_reversed() {
                -delta
            } else {
                delta
            };
            let target = (p.pixels() + signed)
                .max(p.min_scroll_extent())
                .min(p.max_scroll_extent());
            target != p.pixels()
        })
        .unwrap_or(false);
    if wants && owner.claim_pointer_signal() {
        owner.with_scroll_position(element, |p| p.pointer_scroll(delta));
    }
}

/// The scroll offset change a [`ScrollIntent`] asks of a scrollable,
/// Flutter's `ScrollAction._getIncrement`.
fn intent_increment(metrics: &FixedScrollMetrics, intent: ScrollIntent) -> f64 {
    use TraversalDirection as D;
    use molt_scroll::AxisDirection as A;
    let increment = match intent.kind {
        ScrollIncrementType::Line => SCROLL_LINE_INCREMENT,
        ScrollIncrementType::Page => SCROLL_PAGE_FACTOR * metrics.viewport_dimension,
    };
    match (metrics.axis_direction, intent.direction) {
        (A::Down, D::Down) | (A::Up, D::Up) | (A::Right, D::Right) | (A::Left, D::Left) => increment,
        (A::Down, D::Up) | (A::Up, D::Down) | (A::Right, D::Left) | (A::Left, D::Right) => -increment,
        _ => 0.0,
    }
}

/// Flutter's `ScrollAction.invoke`: animates by the increment over 100 ms,
/// clamped into range.
pub(crate) fn scroll_action(cx: &mut EventCx<'_>, element: ElementId, intent: ScrollIntent) {
    let owner = cx.owner_mut();
    let Some(metrics) = owner.with_state::<ScrollableState, _>(element, |s| s.position.metrics()) else {
        return;
    };
    let increment = intent_increment(&metrics, intent);
    if increment == 0.0 {
        return;
    }
    let target = (metrics.pixels + increment)
        .max(metrics.min_scroll_extent)
        .min(metrics.max_scroll_extent);
    owner.with_scroll_position(element, |p| {
        p.animate_to(
            target,
            SCROLL_ACTION_DURATION,
            molt_animation::curves::EASE_IN_OUT,
        );
    });
}

// ---------------------------------------------------------------------------
// Owner side.

impl BuildOwner {
    /// Reads the state `S` of `element` without marking anything.
    pub(crate) fn with_state<S: 'static, R>(&self, element: ElementId, f: impl FnOnce(&S) -> R) -> Option<R> {
        let node = self.elements.get(element)?;
        let ElementKind::Stateful {
            state: Some(state), ..
        } = &node.kind
        else {
            return None;
        };
        state.as_any().downcast_ref::<S>().map(f)
    }

    /// Changes the state `S` of `element` without scheduling a rebuild, for
    /// state the framework keeps outside the build output (scroll positions,
    /// lazy list bookkeeping). `None` if the state is missing or in use.
    pub(crate) fn with_state_mut<S: 'static, R>(
        &mut self,
        element: ElementId,
        f: impl FnOnce(&mut S) -> R,
    ) -> Option<R> {
        let node = self.elements.get_mut(element)?;
        let ElementKind::Stateful {
            state: Some(state), ..
        } = &mut node.kind
        else {
            return None;
        };
        state.as_any_mut().downcast_mut::<S>().map(f)
    }

    /// Runs `f` on the position of the scrollable `element`, then starts
    /// its ticker if a motion is running.
    pub(crate) fn with_scroll_position<R>(
        &mut self,
        element: ElementId,
        f: impl FnOnce(&mut ScrollPosition) -> R,
    ) -> Option<R> {
        let (result, animating) = self.with_state_mut::<ScrollableState, _>(element, |s| {
            let result = f(&mut s.position);
            (result, s.position.is_animating())
        })?;
        if animating {
            self.start_ticker(element);
        }
        Some(result)
    }

    /// The nearest scrollable strictly above `element`.
    pub(crate) fn enclosing_scrollable(&self, element: ElementId) -> Option<ElementId> {
        let mut current = self.parent(element);
        while let Some(e) = current {
            if self.widget(e).is_some_and(Widget::is::<Scrollable>) {
                return Some(e);
            }
            current = self.parent(e);
        }
        None
    }

    /// The first viewport render object below the scrollable `element`,
    /// not looking into nested scrollables.
    pub(crate) fn find_viewport(&self, element: ElementId) -> Option<ViewportRef> {
        let mut stack: Vec<ElementId> = self.elements.children(element).collect();
        stack.reverse();
        while let Some(e) = stack.pop() {
            let Some(node) = self.elements.get(e) else {
                continue;
            };
            if node.widget.is::<Scrollable>() {
                continue;
            }
            if let Some(id) = node.kind.render_id()
                && let Some(viewport) = ViewportRef::classify(&self.render, id)
            {
                return Some(viewport);
            }
            let children: Vec<ElementId> = self.elements.children(e).collect();
            stack.extend(children.into_iter().rev());
        }
        None
    }

    /// Mounted scrollables, outermost first.
    pub(crate) fn scrollables_in_order(&self) -> Vec<ElementId> {
        let mut list: Vec<(usize, ElementId)> = self
            .scroll
            .scrollables
            .iter()
            .filter_map(|&e| Some((self.depth(e)?, e)))
            .collect();
        list.sort();
        list.into_iter().map(|(_, e)| e).collect()
    }

    pub(crate) fn attach_controller(&mut self, controller: ScrollController, element: ElementId) {
        let list = self.scroll.controllers.entry(controller.id()).or_default();
        if !list.contains(&element) {
            list.push(element);
        }
    }

    pub(crate) fn detach_controller(&mut self, controller: ScrollController, element: ElementId) {
        if let Some(list) = self.scroll.controllers.get_mut(&controller.id()) {
            list.retain(|&e| e != element);
            if list.is_empty() {
                self.scroll.controllers.remove(&controller.id());
            }
        }
    }

    /// Forgets a scrolling element. Called when it unmounts.
    pub(crate) fn scroll_element_unmounted(&mut self, element: ElementId) {
        if self.scroll.scrollables.remove(&element) {
            self.scroll.controllers.retain(|_, list| {
                list.retain(|&e| e != element);
                !list.is_empty()
            });
        }
        self.scroll.lazy_slivers.remove(&element);
    }

    /// Claims the pointer signal being dispatched. True for the first
    /// caller per signal.
    pub(crate) fn claim_pointer_signal(&mut self) -> bool {
        self.input.claim_pointer_signal()
    }

    /// Step 2 of the module docs: copies every position's pixels to its
    /// viewport.
    pub(crate) fn sync_scroll_offsets(&mut self) {
        for element in self.scrollables_in_order() {
            let Some(viewport) = self.find_viewport(element) else {
                continue;
            };
            let Some(pixels) = self.with_state::<ScrollableState, _>(element, |s| s.position.pixels()) else {
                continue;
            };
            viewport.set_offset(&mut self.render, pixels);
            if let Some(direction) =
                self.with_state::<ScrollableState, _>(element, |s| s.position.user_scroll_direction())
            {
                crate::sliver_header::set_viewport_scroll_direction(
                    &mut self.render,
                    viewport.id(),
                    direction,
                );
            }
        }
    }

    /// Step 3 of the module docs. Returns whether the frame must lay out
    /// or build again.
    pub(crate) fn apply_scroll_dimensions(&mut self) -> bool {
        let mut work = false;
        for element in self.scrollables_in_order() {
            let Some(viewport) = self.find_viewport(element) else {
                continue;
            };
            let id = viewport.id();
            if self.render.needs_layout(id) || self.render.constraints(id).is_none() {
                continue;
            }
            let Some(dims) = viewport.dims(&self.render) else {
                continue;
            };
            let Some(applied) = self.with_state_mut::<ScrollableState, _>(element, |s| s.apply_dims(dims))
            else {
                continue;
            };
            if applied.pixels != dims.offset {
                viewport.set_offset(&mut self.render, applied.pixels);
                work = true;
            }
            if applied.can_drag_changed {
                self.mark_needs_build(element);
                work = true;
            }
            if applied.animating {
                self.start_ticker(element);
            }
        }
        work
    }

    /// Step 4 of the module docs: drains every position's notifications
    /// and bubbles them from their scrollable.
    pub(crate) fn dispatch_scroll_notifications(&mut self) {
        for element in self.scrollables_in_order() {
            let Some(notifications) =
                self.with_state_mut::<ScrollableState, _>(element, |s| s.position.take_notifications())
            else {
                continue;
            };
            for notification in notifications {
                self.dispatch_notification(element, &notification);
            }
        }
    }

    /// A semantics scroll action on the viewport of `element`'s scrollable:
    /// moves by 80% of the viewport toward `toward_end` (larger pixels) or
    /// the start, clamped, like Flutter's semantics drag of
    /// `RenderSemanticsGestureHandler`.
    pub(crate) fn semantics_scroll(&mut self, element: ElementId, toward_end: bool) -> bool {
        let Some(metrics) = self.with_state::<ScrollableState, _>(element, |s| s.position.metrics()) else {
            return false;
        };
        let delta = SCROLL_PAGE_FACTOR * metrics.viewport_dimension;
        let target = if toward_end {
            metrics.pixels + delta
        } else {
            metrics.pixels - delta
        }
        .max(metrics.min_scroll_extent)
        .min(metrics.max_scroll_extent);
        if target == metrics.pixels {
            return false;
        }
        self.with_scroll_position(element, |p| p.jump_to(target))
            .is_some()
    }
}

/// Page snapping physics for a [`PageView`](crate::PageView) with
/// `viewport_fraction`, over `parent` when given.
pub(crate) fn page_physics(
    viewport_fraction: f64,
    parent: Option<&dyn ScrollPhysics>,
) -> Rc<dyn ScrollPhysics> {
    let page = PageScrollPhysics::new().with_viewport_fraction(viewport_fraction);
    match parent {
        Some(parent) => Rc::new(page.with_boxed_parent(parent.clone_box())),
        None => Rc::new(page),
    }
}
