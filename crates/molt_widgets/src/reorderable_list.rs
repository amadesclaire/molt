//! [`SliverReorderableList`], [`ReorderableList`] and
//! [`ReorderableListView`]: Flutter's `reorderable_list.dart` (and the
//! widgets-level core of Material's `ReorderableListView`).
//!
//! Items are dragged with a [`ReorderableDragStartListener`] (starts on
//! movement, for drag handles) or a [`ReorderableDelayedDragStartListener`]
//! (starts on a long press, for whole items) placed inside them. While an
//! item is dragged:
//!
//! - a proxy of the item follows the pointer along the scroll axis in the
//!   nearest [`Overlay`], decorated by `proxy_decorator` with a value that
//!   runs from 0 to 1 when the drag starts and back to 0 when it is dropped;
//! - the dragged item keeps its slot but is not painted, and the items
//!   between the slot and the insertion point slide by its extent, so the
//!   gap moves to the insertion point, animating over
//!   [`REORDER_ITEM_DURATION`] with an ease in out curve;
//! - near the edges of the enclosing scrollable the list scrolls, Flutter's
//!   `EdgeDraggingAutoScroller` (at most 20 px per `1000 /
//!   auto_scroller_velocity_scalar` ms);
//! - when the pointer comes up, the proxy glides into the gap, then
//!   `on_reorder(old_index, new_index)` runs. As in Flutter, `new_index`
//!   counts positions in the list *before* the move, so moving an item
//!   down gives an index one past where it ends up (`if old < new { new -=
//!   1 }` before inserting). A drop that leaves the item where it was
//!   calls nothing.
//!
//! State follows the house pattern: the drag lives in the list's state,
//! each item's slide animation in the item's own state (driven by its own
//! ticker, like Flutter's per-item `AnimationController`), and the drag
//! listeners and the overlay entry reach them through [`StateHandle`]s.
//!
//! Differences from Flutter: reversed lists are not supported (`reverse`
//! on the scroll view gives wrong gaps); the proxy is not wrapped in the
//! inherited themes captured at the item (Flutter's `InheritedTheme.capture`),
//! so the overlay should sit inside the app's text style and direction;
//! [`ReorderableListView`]'s default drag handles are long press listeners
//! on every platform (Flutter shows a drag handle icon on desktop, which
//! needs an icon set this crate does not have); one drag at a time. The
//! gesture recognizer belongs to the listener inside the dragged item (in
//! Flutter the list takes it over), so the hidden item stays mounted, and
//! kept alive, while its proxy shows a second copy: a `GlobalKey` inside an
//! item would be duplicated during a drag.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{Axis, EdgeInsets, Offset, Size};
use molt_gestures::DragStartBehavior;
use molt_scroll::ScrollPhysics;

use crate::context::{BuildCx, EventCx, StateHandle, ValueCallback, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::extra::IgnorePointer;
use crate::gesture_detector::GestureDetector;
use crate::key::Key;
use crate::overlay::{Overlay, OverlayEntry, OverlayEntryId, OverlayHandle};
use crate::scroll_view::ScrollView;
use crate::scrollable::{ScrollController, Scrollable, ScrollableHandle};
use crate::sliver::{SliverChildBuilderDelegate, SliverFixedExtentList, SliverList, SliverToBoxAdapter};
use crate::widget::{IntoWidget, State, StatefulWidget, StatelessWidget, Widget};
use crate::{Positioned, SizedBox, Transform, Visibility};

/// How long an item takes to slide out of the way, and the proxy to lift
/// and drop. The duration of Flutter's
/// `_ReorderableItemState` and `_DragInfo` animation controllers.
pub const REORDER_ITEM_DURATION: Duration = Duration::from_millis(250);

/// Flutter's `_kDefaultAutoScrollVelocityScalar`.
pub const DEFAULT_AUTO_SCROLL_VELOCITY_SCALAR: f64 = 50.0;

/// The largest auto-scroll step, Flutter's `overDragMax`.
const OVER_DRAG_MAX: f64 = 20.0;

/// Builds the item at an index. The widget must have a key.
pub type IndexedWidgetBuilder = Rc<dyn Fn(&mut BuildCx<'_>, usize) -> Widget>;

/// Called with the old and new index when an item is dropped somewhere
/// else. Flutter's `ReorderCallback`.
pub type ReorderCallback = Rc<dyn Fn(&mut EventCx<'_>, usize, usize)>;

/// Decorates the dragged proxy: the item's child, its index and the lift
/// animation's value (0 to 1). Flutter's `ReorderItemProxyDecorator`.
pub type ReorderItemProxyDecorator = Rc<dyn Fn(&mut BuildCx<'_>, Widget, usize, f64) -> Widget>;

fn axis_offset(axis: Axis, value: f64) -> Offset {
    match axis {
        Axis::Horizontal => Offset::new(value, 0.0),
        Axis::Vertical => Offset::new(0.0, value),
    }
}

fn offset_along(axis: Axis, offset: Offset) -> f64 {
    match axis {
        Axis::Horizontal => offset.dx,
        Axis::Vertical => offset.dy,
    }
}

fn restrict(axis: Axis, delta: Offset) -> Offset {
    axis_offset(axis, offset_along(axis, delta))
}

// ---------------------------------------------------------------------------
// SliverReorderableList.

/// A lazy sliver list whose items the user can reorder by dragging.
/// Flutter's `SliverReorderableList`. See the [module docs](self).
#[derive(Clone)]
pub struct SliverReorderableList {
    /// The number of items.
    pub item_count: usize,
    /// Builds each item; every item needs a key.
    pub item_builder: IndexedWidgetBuilder,
    /// Called when an item was moved.
    pub on_reorder: ReorderCallback,
    /// Called with the index of an item when its drag starts.
    pub on_reorder_start: Option<ValueCallback<usize>>,
    /// Called with the insertion index when a dragged item is dropped,
    /// before the drop animation.
    pub on_reorder_end: Option<ValueCallback<usize>>,
    /// Decorates the dragged proxy. `None` shows the item as it is.
    pub proxy_decorator: Option<ReorderItemProxyDecorator>,
    /// A fixed extent for every item, as `SliverFixedExtentList`.
    pub item_extent: Option<f64>,
    /// How fast the list scrolls when the proxy nears an edge.
    pub auto_scroller_velocity_scalar: f64,
}

impl fmt::Debug for SliverReorderableList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliverReorderableList")
            .field("item_count", &self.item_count)
            .field("item_extent", &self.item_extent)
            .finish_non_exhaustive()
    }
}

impl SliverReorderableList {
    /// `item_count` items from `item_builder`, reported to `on_reorder`.
    pub fn new(
        item_count: usize,
        item_builder: impl Fn(&mut BuildCx<'_>, usize) -> Widget + 'static,
        on_reorder: impl Fn(&mut EventCx<'_>, usize, usize) + 'static,
    ) -> Self {
        Self {
            item_count,
            item_builder: Rc::new(item_builder),
            on_reorder: Rc::new(on_reorder),
            on_reorder_start: None,
            on_reorder_end: None,
            proxy_decorator: None,
            item_extent: None,
            auto_scroller_velocity_scalar: DEFAULT_AUTO_SCROLL_VELOCITY_SCALAR,
        }
    }

    /// Sets [`on_reorder_start`](Self::on_reorder_start).
    #[must_use]
    pub fn on_reorder_start(mut self, f: impl Fn(&mut EventCx<'_>, usize) + 'static) -> Self {
        self.on_reorder_start = Some(Rc::new(f));
        self
    }

    /// Sets [`on_reorder_end`](Self::on_reorder_end).
    #[must_use]
    pub fn on_reorder_end(mut self, f: impl Fn(&mut EventCx<'_>, usize) + 'static) -> Self {
        self.on_reorder_end = Some(Rc::new(f));
        self
    }

    /// Sets [`proxy_decorator`](Self::proxy_decorator).
    #[must_use]
    pub fn proxy_decorator(
        mut self,
        f: impl Fn(&mut BuildCx<'_>, Widget, usize, f64) -> Widget + 'static,
    ) -> Self {
        self.proxy_decorator = Some(Rc::new(f));
        self
    }

    /// Sets [`item_extent`](Self::item_extent).
    #[must_use]
    pub fn item_extent(mut self, extent: f64) -> Self {
        self.item_extent = Some(extent);
        self
    }

    /// Sets [`auto_scroller_velocity_scalar`](Self::auto_scroller_velocity_scalar).
    #[must_use]
    pub fn auto_scroller_velocity_scalar(mut self, scalar: f64) -> Self {
        self.auto_scroller_velocity_scalar = scalar;
        self
    }

    /// The nearest reorderable list above `element`, for starting drags by
    /// hand. Flutter's `SliverReorderableList.maybeOf`.
    pub fn maybe_of_element(
        cx: &impl crate::OwnerContext,
        element: ElementId,
    ) -> Option<StateHandle<SliverReorderableListState>> {
        let owner = owner_of(cx);
        let mut current = owner.parent(element);
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<Self>) {
                return Some(StateHandle::new(e));
            }
            current = owner.parent(e);
        }
        None
    }

    /// [`maybe_of_element`](Self::maybe_of_element) from a build.
    pub fn maybe_of(cx: &BuildCx<'_>) -> Option<StateHandle<SliverReorderableListState>> {
        Self::maybe_of_element(cx, cx.element())
    }
}

/// The running drag of a [`SliverReorderableList`]. Flutter's `_DragInfo`.
struct ListDrag {
    index: usize,
    insert_index: usize,
    /// The pointer when the drag started, global.
    start: Offset,
    /// The pointer, restricted to the scroll axis, global.
    pointer: Offset,
    /// Pointer minus the item's top left corner at the start.
    drag_offset: Offset,
    item_size: Size,
    extent: f64,
    child: Widget,
    overlay: Option<(OverlayHandle, OverlayEntryId)>,
    /// Where the proxy glides to after the drop, global.
    final_drop: Option<Offset>,
}

impl ListDrag {
    fn proxy_origin(&self) -> Offset {
        self.pointer - self.drag_offset
    }
}

/// The state of a [`SliverReorderableList`].
pub struct SliverReorderableListState {
    widget: Option<SliverReorderableList>,
    items: HashMap<usize, ElementId>,
    drag: Option<ListDrag>,
    proxy: AnimationController,
    axis: Axis,
    scrollable: Option<ScrollableHandle>,
    last_tick: Option<Duration>,
}

impl fmt::Debug for SliverReorderableListState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliverReorderableListState")
            .field("dragging", &self.drag.as_ref().map(|d| d.index))
            .field("insert_index", &self.drag.as_ref().map(|d| d.insert_index))
            .finish_non_exhaustive()
    }
}

impl SliverReorderableListState {
    /// The index of the dragged item while a drag (or its drop animation)
    /// runs.
    pub fn drag_index(&self) -> Option<usize> {
        self.drag.as_ref().map(|d| d.index)
    }

    /// Where the dragged item would go if dropped now.
    pub fn insert_index(&self) -> Option<usize> {
        self.drag.as_ref().map(|d| d.insert_index)
    }

    /// The global top left corner of the proxy while a drag runs.
    pub fn proxy_offset(&self) -> Option<Offset> {
        self.drag.as_ref().map(|d| self.proxy_position(d))
    }

    fn proxy_position(&self, drag: &ListDrag) -> Offset {
        let origin = drag.proxy_origin();
        match drag.final_drop {
            Some(drop) => Offset::lerp(drop, origin, curves::EASE_OUT.transform(self.proxy.value())),
            None => origin,
        }
    }
}

impl StatefulWidget for SliverReorderableList {
    type State = SliverReorderableListState;

    fn create_state(&self) -> SliverReorderableListState {
        SliverReorderableListState {
            widget: None,
            items: HashMap::new(),
            drag: None,
            proxy: AnimationController::new(REORDER_ITEM_DURATION),
            axis: Axis::Vertical,
            scrollable: None,
            last_tick: None,
        }
    }
}

impl State<SliverReorderableList> for SliverReorderableListState {
    fn on_tick(&mut self, _widget: &SliverReorderableList, cx: &mut BuildCx<'_>, elapsed: Duration) {
        self.proxy.tick(elapsed);
        let dt = self
            .last_tick
            .map_or(Duration::ZERO, |last| elapsed.saturating_sub(last));
        self.last_tick = Some(elapsed);
        let handle: StateHandle<Self> = cx.handle();
        cx.run_after_ticks(move |cx| tick_drag(cx, handle, dt));
    }

    fn build(&mut self, widget: &SliverReorderableList, cx: &mut BuildCx<'_>) -> Widget {
        self.widget = Some(widget.clone());
        self.scrollable = Scrollable::of(cx);
        if let Some(scrollable) = self.scrollable
            && let Some(s) = cx
                .owner()
                .widget(scrollable.element())
                .and_then(|w| w.downcast_ref::<Scrollable>())
        {
            self.axis = s.axis_direction.axis();
        }
        let handle: StateHandle<Self> = cx.handle();
        let builder = Rc::clone(&widget.item_builder);
        let delegate = SliverChildBuilderDelegate::new(Some(widget.item_count), move |cx, index| {
            let child = builder(cx, index);
            let key = child.key().cloned();
            let item = ReorderableItem {
                list: handle,
                index,
                child,
            }
            .into_widget();
            Some(match key {
                Some(key) => item.with_key(key),
                None => item,
            })
        });
        match widget.item_extent {
            Some(extent) => SliverFixedExtentList::new(extent, delegate).into_widget(),
            None => SliverList::new(delegate).into_widget(),
        }
    }
}

// ---------------------------------------------------------------------------
// Items.

/// One item of a [`SliverReorderableList`], Flutter's `_ReorderableItem`.
#[derive(Clone)]
struct ReorderableItem {
    list: StateHandle<SliverReorderableListState>,
    index: usize,
    child: Widget,
}

struct ReorderableItemState {
    /// The slide when the current animation started, and its target.
    from: Offset,
    target: Offset,
    controller: Option<AnimationController>,
    /// Whether this is the dragged item, as of the last build.
    dragging: bool,
}

impl ReorderableItemState {
    fn offset(&self) -> Offset {
        match &self.controller {
            Some(c) => Offset::lerp(self.from, self.target, curves::EASE_IN_OUT.transform(c.value())),
            None => self.target,
        }
    }
}

impl StatefulWidget for ReorderableItem {
    type State = ReorderableItemState;

    fn create_state(&self) -> ReorderableItemState {
        ReorderableItemState {
            from: Offset::ZERO,
            target: Offset::ZERO,
            controller: None,
            dragging: false,
        }
    }
}

impl State<ReorderableItem> for ReorderableItemState {
    fn init_state(&mut self, widget: &ReorderableItem, cx: &mut BuildCx<'_>) {
        // An item built during a drag takes its place in the gap at once,
        // as Flutter's `_registerItem` does.
        let gap = widget
            .list
            .read(cx, |s| {
                s.drag
                    .as_ref()
                    .map(|d| (d.index, d.insert_index, d.extent, s.axis))
            })
            .flatten();
        if let Some((dragged, insert, extent, axis)) = gap
            && dragged != widget.index
        {
            self.target = gap_target(widget.index, dragged, insert, extent, axis);
            self.from = self.target;
        }
    }

    fn on_tick(&mut self, _widget: &ReorderableItem, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let done = self.controller.as_mut().is_none_or(|c| {
            c.tick(elapsed);
            !c.is_animating()
        });
        cx.mark_needs_build();
        if done {
            self.controller = None;
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &ReorderableItem, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        let index = widget.index;
        self.dragging = owner_of_mut(cx)
            .with_state_mut::<SliverReorderableListState, _>(widget.list.element(), |s| {
                s.items.insert(index, element);
                s.drag.as_ref().is_some_and(|d| d.index == index)
            })
            .unwrap_or(false);
        // The child stays mounted while it is hidden: it holds the gesture
        // recognizer of the drag.
        Transform::new(molt_core::Affine::translate(self.offset()))
            .child(Visibility::new(!self.dragging, widget.child.clone()).maintain_size(true))
            .into_widget()
    }

    /// The dragged item must survive scrolling out of the cache area.
    fn wants_keep_alive(&self) -> bool {
        self.dragging
    }
}

/// How far the item at `index` slides while the item at `drag_index` is
/// dragged to `gap_index`: only the items between the two move.
fn gap_target(index: usize, drag_index: usize, gap_index: usize, extent: f64, axis: Axis) -> Offset {
    if gap_index < drag_index && (gap_index..drag_index).contains(&index) {
        axis_offset(axis, extent)
    } else if gap_index > drag_index && (drag_index + 1..gap_index).contains(&index) {
        axis_offset(axis, -extent)
    } else {
        Offset::ZERO
    }
}

/// Flutter's `_ReorderableItemState.updateForGap`.
fn slide_to(cx: &mut EventCx<'_>, item: ElementId, target: Offset, animate: bool) {
    let owner = cx.owner_mut();
    let start = owner
        .with_state_mut::<ReorderableItemState, _>(item, |s| {
            if s.target == target {
                return None;
            }
            if animate {
                s.from = s.offset();
                s.target = target;
                let mut controller = AnimationController::new(REORDER_ITEM_DURATION);
                controller.forward(Some(0.0));
                s.controller = Some(controller);
                Some(true)
            } else {
                s.from = target;
                s.target = target;
                s.controller = None;
                Some(false)
            }
        })
        .flatten();
    let Some(animating) = start else {
        return;
    };
    owner.stop_ticker(item);
    if animating {
        owner.start_ticker(item);
    }
    owner.mark_needs_build(item);
}

// ---------------------------------------------------------------------------
// The drag.

/// The registered items that are still mounted with their recorded index.
fn live_items(cx: &EventCx<'_>, list: StateHandle<SliverReorderableListState>) -> Vec<(usize, ElementId)> {
    let owner = cx.owner();
    let items = list.read(cx, |s| s.items.clone()).unwrap_or_default();
    let mut live: Vec<(usize, ElementId)> = items
        .into_iter()
        .filter(|&(index, e)| {
            owner
                .widget(e)
                .and_then(|w| w.downcast_ref::<ReorderableItem>())
                .is_some_and(|w| w.index == index && w.list == list)
        })
        .collect();
    live.sort_by_key(|&(index, _)| index);
    live
}

/// An item's layout rect (without its slide), global.
fn item_rect(cx: &EventCx<'_>, item: ElementId) -> Option<molt_core::Rect> {
    let owner = cx.owner();
    owner
        .render_object_of(item)
        .and_then(|id| owner.render_tree().global_rect(id))
}

fn item_target_offset(cx: &EventCx<'_>, item: ElementId) -> Offset {
    StateHandle::<ReorderableItemState>::new(item)
        .read(cx, |s| s.target)
        .unwrap_or(Offset::ZERO)
}

/// Starts dragging the item at `index` of `list` from the global pointer
/// position `global`. Flutter's `startItemDragReorder`. Does nothing when
/// a drag already runs or the item is not built.
pub fn start_item_drag(
    cx: &mut EventCx<'_>,
    list: StateHandle<SliverReorderableListState>,
    index: usize,
    global: Offset,
) -> bool {
    let busy = list.read(cx, |s| s.drag.is_some()).unwrap_or(true);
    if busy {
        return false;
    }
    let Some(&(_, item)) = live_items(cx, list).iter().find(|(i, _)| *i == index) else {
        return false;
    };
    let Some(rect) = item_rect(cx, item) else {
        return false;
    };
    let Some(child) = cx
        .owner()
        .widget(item)
        .and_then(|w| w.downcast_ref::<ReorderableItem>())
        .map(|w| w.child.clone())
    else {
        return false;
    };
    let axis = list.read(cx, |s| s.axis).unwrap_or(Axis::Vertical);
    let extent = rect.size().along(axis);
    let overlay = Overlay::of_element(cx, list.element()).map(|overlay| {
        let entry = OverlayEntry::new(move |cx| proxy_entry(cx, list, overlay));
        (overlay, overlay.insert(cx, entry))
    });
    list.set_state(cx, |s| {
        s.drag = Some(ListDrag {
            index,
            insert_index: index,
            start: global,
            pointer: global,
            drag_offset: global - rect.top_left(),
            item_size: rect.size(),
            extent,
            child,
            overlay,
            final_drop: None,
        });
        s.proxy.forward(Some(0.0));
        s.last_tick = None;
    });
    list.start_ticker(cx);
    cx.owner_mut().mark_needs_build(item);
    let callback = list
        .read(cx, |s| s.widget.as_ref().and_then(|w| w.on_reorder_start.clone()))
        .flatten();
    if let Some(f) = callback {
        f(cx, index);
    }
    true
}

/// Moves the dragged item's pointer by `delta` (restricted to the scroll
/// axis). Flutter's `_dragUpdate`.
pub fn update_item_drag(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>, delta: Offset) {
    let overlay = owner_of_mut(cx)
        .with_state_mut::<SliverReorderableListState, _>(list.element(), |s| {
            let axis = s.axis;
            let drag = s.drag.as_mut().filter(|d| d.final_drop.is_none())?;
            drag.pointer += restrict(axis, delta);
            Some(drag.overlay)
        })
        .flatten();
    let Some(overlay) = overlay else {
        return;
    };
    if let Some((overlay, entry)) = overlay {
        overlay.mark_needs_build(cx, entry);
    }
    drag_update_items(cx, list);
}

/// Moves the dragged item's pointer to `start + total`, for gestures that
/// report their total movement (a long press).
fn update_item_drag_total(
    cx: &mut EventCx<'_>,
    list: StateHandle<SliverReorderableListState>,
    total: Offset,
) {
    let delta = list
        .read(cx, |s| {
            s.drag
                .as_ref()
                .map(|d| restrict(s.axis, total) - (d.pointer - d.start))
        })
        .flatten();
    if let Some(delta) = delta {
        update_item_drag(cx, list, delta);
    }
}

/// Flutter's `_dragUpdateItems`: finds the insertion index from the
/// proxy's position and slides the items to open the gap there.
fn drag_update_items(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>) {
    let Some((axis, extent, proxy_start, mut new_index, drag_index)) = list
        .read(cx, |s| {
            s.drag.as_ref().map(|d| {
                (
                    s.axis,
                    d.extent,
                    offset_along(s.axis, d.proxy_origin()),
                    d.insert_index,
                    d.index,
                )
            })
        })
        .flatten()
    else {
        return;
    };
    let proxy_end = proxy_start + extent;
    let items = live_items(cx, list);
    for &(index, item) in &items {
        let Some(rect) = item_rect(cx, item) else {
            continue;
        };
        let item_start = offset_along(axis, rect.top_left() + item_target_offset(cx, item));
        let item_extent = rect.size().along(axis);
        let item_end = item_start + item_extent;
        let item_middle = item_start + item_extent / 2.0;
        if item_start <= proxy_start && proxy_start <= item_middle {
            // The proxy starts in the item's first half: the gap goes here.
            new_index = index;
            break;
        } else if item_middle <= proxy_end && proxy_end <= item_end {
            // The proxy ends in the item's second half: after it.
            new_index = index + 1;
            break;
        } else if item_end < proxy_start && new_index < index + 1 {
            new_index = index + 1;
        } else if proxy_end < item_start && new_index > index {
            new_index = index;
        }
    }
    let changed = owner_of_mut(cx)
        .with_state_mut::<SliverReorderableListState, _>(list.element(), |s| match &mut s.drag {
            Some(d) if d.insert_index != new_index => {
                d.insert_index = new_index;
                true
            }
            _ => false,
        })
        .unwrap_or(false);
    if changed {
        for (index, item) in items {
            slide_to(
                cx,
                item,
                gap_target(index, drag_index, new_index, extent, axis),
                true,
            );
        }
    }
}

/// Drops the dragged item: the proxy glides to the gap, then
/// `on_reorder` runs. Flutter's `_dragEnd`.
pub fn end_item_drag(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>) {
    let Some((index, insert, extent, axis, origin)) = owner_of_mut(cx)
        .with_state_mut::<SliverReorderableListState, _>(list.element(), |s| {
            let axis = s.axis;
            let d = s.drag.as_mut().filter(|d| d.final_drop.is_none())?;
            // The gap just after the item's own slot is its own slot.
            if d.insert_index == d.index + 1 {
                d.insert_index = d.index;
            }
            Some((d.index, d.insert_index, d.extent, axis, d.proxy_origin()))
        })
        .flatten()
    else {
        return;
    };
    let items = live_items(cx, list);
    let rect_at = |i: usize| {
        let &(_, item) = items.iter().find(|(index, _)| *index == i)?;
        item_rect(cx, item)
    };
    let drop = if insert > index {
        // Against the far edge of the last item that moved up.
        rect_at(insert - 1).map(|r| r.top_left() + axis_offset(axis, r.size().along(axis) - extent))
    } else {
        rect_at(insert).map(molt_core::Rect::top_left)
    };
    let drop = drop.unwrap_or(origin);
    list.set_state(cx, |s| {
        if let Some(d) = &mut s.drag {
            d.final_drop = Some(drop);
        }
        s.proxy.reverse(None);
    });
    list.start_ticker(cx);
    let callback = list
        .read(cx, |s| s.widget.as_ref().and_then(|w| w.on_reorder_end.clone()))
        .flatten();
    if let Some(f) = callback {
        f(cx, insert);
    }
}

/// Cancels a drag without reordering. Flutter's `cancelReorder`.
pub fn cancel_item_drag(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>) {
    reset_drag(cx, list);
}

fn reset_drag(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>) {
    let drag = owner_of_mut(cx)
        .with_state_mut::<SliverReorderableListState, _>(list.element(), |s| {
            s.proxy.stop();
            s.drag.take()
        })
        .flatten();
    let Some(drag) = drag else {
        return;
    };
    list.set_state(cx, |_| {});
    list.stop_ticker(cx);
    let dragged = live_items(cx, list)
        .into_iter()
        .find(|&(i, _)| i == drag.index)
        .map(|(_, item)| item);
    if let Some((overlay, entry)) = drag.overlay {
        overlay.remove(cx, entry);
    }
    for (_, item) in live_items(cx, list) {
        slide_to(cx, item, Offset::ZERO, false);
    }
    if let Some(item) = dragged {
        cx.owner_mut().mark_needs_build(item);
    }
}

/// One frame of a running drag: the proxy moves, the list auto-scrolls,
/// and a finished drop reorders.
fn tick_drag(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>, dt: Duration) {
    let Some((overlay, dropping, dismissed)) = list
        .read(cx, |s| {
            s.drag
                .as_ref()
                .map(|d| (d.overlay, d.final_drop.is_some(), s.proxy.is_dismissed()))
        })
        .flatten()
    else {
        list.stop_ticker(cx);
        return;
    };
    if let Some((overlay, entry)) = overlay {
        overlay.mark_needs_build(cx, entry);
    }
    if dropping {
        if dismissed {
            drop_completed(cx, list);
        }
        return;
    }
    auto_scroll(cx, list, dt);
    drag_update_items(cx, list);
}

/// Flutter's `_dropCompleted`.
fn drop_completed(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>) {
    let info = list
        .read(cx, |s| {
            let d = s.drag.as_ref()?;
            Some((d.index, d.insert_index, s.widget.as_ref()?.on_reorder.clone()))
        })
        .flatten();
    reset_drag(cx, list);
    if let Some((from, to, on_reorder)) = info
        && from != to
    {
        on_reorder(cx, from, to);
    }
}

/// Flutter's `EdgeDraggingAutoScroller._scroll`, one frame at a time.
fn auto_scroll(cx: &mut EventCx<'_>, list: StateHandle<SliverReorderableListState>, dt: Duration) {
    let Some((scrollable, axis, proxy_start, extent, scalar)) = list
        .read(cx, |s| {
            let d = s.drag.as_ref()?;
            let scalar = s
                .widget
                .as_ref()
                .map_or(DEFAULT_AUTO_SCROLL_VELOCITY_SCALAR, |w| {
                    w.auto_scroller_velocity_scalar
                });
            Some((
                s.scrollable?,
                s.axis,
                offset_along(s.axis, d.proxy_origin()),
                d.extent,
                scalar,
            ))
        })
        .flatten()
    else {
        return;
    };
    let Some(metrics) = scrollable.metrics(cx) else {
        return;
    };
    let owner = cx.owner();
    let Some(viewport) = owner
        .render_object_of(scrollable.element())
        .and_then(|id| owner.render_tree().global_rect(id))
    else {
        return;
    };
    let viewport_start = offset_along(axis, viewport.top_left());
    let viewport_end = viewport_start + viewport.size().along(axis);
    let proxy_end = proxy_start + extent;
    let pixels = metrics.pixels;
    let over_drag = if proxy_start < viewport_start && pixels > metrics.min_scroll_extent {
        -(viewport_start - proxy_start).min(OVER_DRAG_MAX)
    } else if proxy_end > viewport_end && pixels < metrics.max_scroll_extent {
        (proxy_end - viewport_end).min(OVER_DRAG_MAX)
    } else {
        return;
    };
    // `over_drag` pixels per `1000 / scalar` milliseconds.
    let period = 1.0 / scalar.max(f64::EPSILON);
    let step = over_drag * dt.as_secs_f64() / period;
    let target = (pixels + step).clamp(metrics.min_scroll_extent, metrics.max_scroll_extent);
    if (target - pixels).abs() > f64::EPSILON {
        scrollable.jump_to(cx, target);
    }
}

/// The overlay entry showing the dragged proxy. Flutter's `_DragItemProxy`.
fn proxy_entry(
    cx: &mut BuildCx<'_>,
    list: StateHandle<SliverReorderableListState>,
    overlay: OverlayHandle,
) -> Widget {
    let info = list
        .read(cx, |s| {
            let d = s.drag.as_ref()?;
            Some((
                d.child.clone(),
                d.item_size,
                s.proxy_position(d),
                d.index,
                s.proxy.value(),
                s.widget.as_ref().and_then(|w| w.proxy_decorator.clone()),
            ))
        })
        .flatten();
    let Some((child, size, global, index, value, decorator)) = info else {
        return SizedBox::shrink().into_widget();
    };
    let owner = owner_of(cx);
    let local = owner
        .render_object_of(overlay.element())
        .and_then(|id| owner.render_tree().global_to_local(id, global))
        .unwrap_or(global);
    let child = match decorator {
        Some(decorate) => decorate(cx, child, index, value),
        None => child,
    };
    Positioned::new(IgnorePointer::new().child(child))
        .left(local.dx)
        .top(local.dy)
        .width(size.width)
        .height(size.height)
        .into_widget()
}

// ---------------------------------------------------------------------------
// Drag start listeners.

/// Starts dragging the item at `index` of the enclosing reorderable list
/// as soon as the pointer moves along the scroll axis. Put it around a drag
/// handle. Flutter's `ReorderableDragStartListener`.
#[derive(Clone, Debug)]
pub struct ReorderableDragStartListener {
    /// The item's index in the list.
    pub index: usize,
    /// Whether dragging is enabled. Default true.
    pub enabled: bool,
    /// The child.
    pub child: Widget,
}

impl ReorderableDragStartListener {
    /// A listener for the item at `index` around `child`.
    pub fn new<M>(index: usize, child: impl IntoWidget<M>) -> Self {
        Self {
            index,
            enabled: true,
            child: child.into_widget(),
        }
    }

    /// Sets [`enabled`](Self::enabled).
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Whether the running drag of `list` is that of the item at `index`, so
/// a second pointer on another item does not drive or end it.
fn is_dragging_item(cx: &EventCx<'_>, list: StateHandle<SliverReorderableListState>, index: usize) -> bool {
    list.read(cx, SliverReorderableListState::drag_index).flatten() == Some(index)
}

fn list_axis(cx: &BuildCx<'_>, list: StateHandle<SliverReorderableListState>) -> Axis {
    let owner = cx.owner();
    Scrollable::of_element(cx, list.element())
        .and_then(|s| owner.widget(s.element()))
        .and_then(|w| w.downcast_ref::<Scrollable>())
        .map_or(Axis::Vertical, |s| s.axis_direction.axis())
}

impl StatelessWidget for ReorderableDragStartListener {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let Some(list) = SliverReorderableList::maybe_of(cx).filter(|_| self.enabled) else {
            return self.child.clone();
        };
        let index = self.index;
        let update = move |cx: &mut EventCx<'_>, delta: Offset| {
            if is_dragging_item(cx, list, index) {
                update_item_drag(cx, list, delta);
            }
        };
        let end = move |cx: &mut EventCx<'_>| {
            if is_dragging_item(cx, list, index) {
                end_item_drag(cx, list);
            }
        };
        let cancel = move |cx: &mut EventCx<'_>| {
            if is_dragging_item(cx, list, index) {
                cancel_item_drag(cx, list);
            }
        };
        let detector = GestureDetector::new().drag_start_behavior(DragStartBehavior::Down);
        let detector = match list_axis(cx, list) {
            Axis::Vertical => detector
                .on_vertical_drag_start(move |cx, d| {
                    start_item_drag(cx, list, index, d.global_position);
                })
                .on_vertical_drag_update(move |cx, d| update(cx, d.delta))
                .on_vertical_drag_end(move |cx, _| end(cx))
                .on_vertical_drag_cancel(cancel),
            Axis::Horizontal => detector
                .on_horizontal_drag_start(move |cx, d| {
                    start_item_drag(cx, list, index, d.global_position);
                })
                .on_horizontal_drag_update(move |cx, d| update(cx, d.delta))
                .on_horizontal_drag_end(move |cx, _| end(cx))
                .on_horizontal_drag_cancel(cancel),
        };
        detector.child(self.child.clone()).into_widget()
    }
}

/// Starts dragging the item at `index` of the enclosing reorderable list
/// after a long press, so the list still scrolls under quick drags.
/// Flutter's `ReorderableDelayedDragStartListener`.
#[derive(Clone, Debug)]
pub struct ReorderableDelayedDragStartListener {
    /// The item's index in the list.
    pub index: usize,
    /// Whether dragging is enabled. Default true.
    pub enabled: bool,
    /// The child.
    pub child: Widget,
}

impl ReorderableDelayedDragStartListener {
    /// A listener for the item at `index` around `child`.
    pub fn new<M>(index: usize, child: impl IntoWidget<M>) -> Self {
        Self {
            index,
            enabled: true,
            child: child.into_widget(),
        }
    }

    /// Sets [`enabled`](Self::enabled).
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl StatelessWidget for ReorderableDelayedDragStartListener {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let Some(list) = SliverReorderableList::maybe_of(cx).filter(|_| self.enabled) else {
            return self.child.clone();
        };
        let index = self.index;
        let end = move |cx: &mut EventCx<'_>| {
            if is_dragging_item(cx, list, index) {
                end_item_drag(cx, list);
            }
        };
        let cancel = move |cx: &mut EventCx<'_>| {
            if is_dragging_item(cx, list, index) {
                cancel_item_drag(cx, list);
            }
        };
        GestureDetector::new()
            .on_long_press_start(move |cx, d| {
                start_item_drag(cx, list, index, d.global_position);
            })
            .on_long_press_move_update(move |cx, d| {
                if is_dragging_item(cx, list, index) {
                    update_item_drag_total(cx, list, d.offset_from_origin);
                }
            })
            .on_long_press_end(move |cx, _| end(cx))
            .on_long_press_cancel(cancel)
            .child(self.child.clone())
            .into_widget()
    }
}

// ---------------------------------------------------------------------------
// Scroll views.

/// A scrollable list of reorderable items: a [`SliverReorderableList`] in
/// a scroll view. Flutter's `ReorderableList`. Items need their own drag
/// start listeners.
#[derive(Clone, Debug)]
pub struct ReorderableList {
    /// The scroll view settings.
    pub view: ScrollView,
    /// The sliver.
    pub sliver: SliverReorderableList,
}

impl ReorderableList {
    /// A list of `item_count` items from `item_builder`.
    pub fn new(
        item_count: usize,
        item_builder: impl Fn(&mut BuildCx<'_>, usize) -> Widget + 'static,
        on_reorder: impl Fn(&mut EventCx<'_>, usize, usize) + 'static,
    ) -> Self {
        Self {
            view: ScrollView::default(),
            sliver: SliverReorderableList::new(item_count, item_builder, on_reorder),
        }
    }

    /// Changes the sliver with its builder methods.
    #[must_use]
    pub fn map_sliver(mut self, f: impl FnOnce(SliverReorderableList) -> SliverReorderableList) -> Self {
        self.sliver = f(self.sliver);
        self
    }
}

crate::scroll_view::scroll_view_setters!(ReorderableList);

impl StatelessWidget for ReorderableList {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.view.build_slivers(vec![self.sliver.clone().into_widget()])
    }
}

/// A reorderable list with default drag handles, an optional header and
/// footer. The widgets-level core of Material's `ReorderableListView`
/// (see the [module docs](self) for how the default handles differ).
#[derive(Clone, Debug)]
pub struct ReorderableListView {
    /// The scroll view settings.
    pub view: ScrollView,
    /// The sliver.
    pub sliver: SliverReorderableList,
    /// Wrap every item in a [`ReorderableDelayedDragStartListener`].
    /// Default true.
    pub build_default_drag_handles: bool,
    /// A widget before the items, not reorderable.
    pub header: Option<Widget>,
    /// A widget after the items, not reorderable.
    pub footer: Option<Widget>,
}

impl ReorderableListView {
    /// A list of `item_count` items from `item_builder`.
    pub fn builder(
        item_count: usize,
        item_builder: impl Fn(&mut BuildCx<'_>, usize) -> Widget + 'static,
        on_reorder: impl Fn(&mut EventCx<'_>, usize, usize) + 'static,
    ) -> Self {
        Self {
            view: ScrollView::default(),
            sliver: SliverReorderableList::new(item_count, item_builder, on_reorder),
            build_default_drag_handles: true,
            header: None,
            footer: None,
        }
    }

    /// A list of keyed `children`.
    pub fn new(children: Vec<Widget>, on_reorder: impl Fn(&mut EventCx<'_>, usize, usize) + 'static) -> Self {
        let count = children.len();
        let children = Rc::new(children);
        Self::builder(
            count,
            move |_cx, index| {
                children
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| SizedBox::shrink().into_widget())
            },
            on_reorder,
        )
    }

    /// Changes the sliver with its builder methods.
    #[must_use]
    pub fn map_sliver(mut self, f: impl FnOnce(SliverReorderableList) -> SliverReorderableList) -> Self {
        self.sliver = f(self.sliver);
        self
    }

    /// Sets [`build_default_drag_handles`](Self::build_default_drag_handles).
    #[must_use]
    pub fn build_default_drag_handles(mut self, build: bool) -> Self {
        self.build_default_drag_handles = build;
        self
    }

    /// Sets [`header`](Self::header).
    #[must_use]
    pub fn header<M>(mut self, header: impl IntoWidget<M>) -> Self {
        self.header = Some(header.into_widget());
        self
    }

    /// Sets [`footer`](Self::footer).
    #[must_use]
    pub fn footer<M>(mut self, footer: impl IntoWidget<M>) -> Self {
        self.footer = Some(footer.into_widget());
        self
    }
}

crate::scroll_view::scroll_view_setters!(ReorderableListView);

impl StatelessWidget for ReorderableListView {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut sliver = self.sliver.clone();
        if self.build_default_drag_handles {
            let inner = Rc::clone(&sliver.item_builder);
            sliver.item_builder = Rc::new(move |cx, index| {
                let item = inner(cx, index);
                let key: Option<Key> = item.key().cloned();
                let wrapped = ReorderableDelayedDragStartListener::new(index, item).into_widget();
                match key {
                    Some(key) => wrapped.with_key(key),
                    None => wrapped,
                }
            });
        }
        let mut slivers = Vec::new();
        if let Some(header) = &self.header {
            slivers.push(SliverToBoxAdapter::new(header.clone()).into_widget());
        }
        slivers.push(sliver.into_widget());
        if let Some(footer) = &self.footer {
            slivers.push(SliverToBoxAdapter::new(footer.clone()).into_widget());
        }
        self.view.build_slivers(slivers)
    }
}
