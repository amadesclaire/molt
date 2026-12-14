//! [`SliverAnimatedList`] and [`AnimatedList`]: Flutter's
//! `animated_scroll_view.dart` lists.
//!
//! The list starts with `initial_item_count` items. Tell it about changes
//! to the data through its state handle ([`SliverAnimatedList::of`] from a
//! descendant, or [`AnimatedList::handle_of`] / a [`GlobalKey`] on the
//! sliver): [`insert_item`](StateHandle::insert_item) builds the new item
//! with an animation value running from 0 to 1;
//! [`remove_item`](StateHandle::remove_item) takes a builder for the
//! departing item, which keeps its place while its value runs back to 0,
//! then leaves. Indices passed in and given to the item builder count only
//! the items still in the data, as in Flutter.
//!
//! Differences from Flutter: builders get the animation's current value
//! (they rebuild every frame of it) instead of an `Animation` object.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::AnimationController;
use molt_core::{Axis, EdgeInsets};
use molt_gestures::DragStartBehavior;
use molt_scroll::ScrollPhysics;

use crate::context::{BuildCx, OwnerContext, StateHandle, owner_of};
use crate::element::ElementId;
use crate::key::{GlobalKey, Key};
use crate::scroll_view::ScrollView;
use crate::scrollable::ScrollController;
use crate::sliver::{SliverChildBuilderDelegate, SliverList};
use crate::widget::{IntoWidget, State, StatefulWidget, StatelessWidget, Widget};

/// Flutter's `_kDuration` for animated list changes.
pub const ANIMATED_LIST_DURATION: Duration = Duration::from_millis(300);

/// Builds the item at an index with its animation value (1 when settled).
pub type AnimatedItemBuilder = Rc<dyn Fn(&mut BuildCx<'_>, usize, f64) -> Widget>;

/// Builds a removed item with its animation value (falling to 0).
pub type AnimatedRemovedItemBuilder = Rc<dyn Fn(&mut BuildCx<'_>, f64) -> Widget>;

/// A sliver whose items animate in and out. Flutter's
/// `SliverAnimatedList`. See the [module docs](crate::animated_list).
#[derive(Clone)]
pub struct SliverAnimatedList {
    item_builder: AnimatedItemBuilder,
    initial_item_count: usize,
}

impl fmt::Debug for SliverAnimatedList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliverAnimatedList")
            .field("initial_item_count", &self.initial_item_count)
            .finish_non_exhaustive()
    }
}

impl SliverAnimatedList {
    /// `initial_item_count` items from `item_builder`.
    pub fn new(
        initial_item_count: usize,
        item_builder: impl Fn(&mut BuildCx<'_>, usize, f64) -> Widget + 'static,
    ) -> Self {
        Self {
            item_builder: Rc::new(item_builder),
            initial_item_count,
        }
    }

    /// The nearest animated list sliver above the element being built.
    /// Flutter's `SliverAnimatedList.maybeOf`.
    pub fn of(cx: &BuildCx<'_>) -> Option<StateHandle<SliverAnimatedListState>> {
        let owner = owner_of(cx);
        let mut current = Some(cx.element());
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<SliverAnimatedList>) {
                return Some(StateHandle::new(e));
            }
            current = owner.parent(e);
        }
        None
    }
}

/// One entry of the list: an item in the data, or a removed one leaving.
struct Slot {
    id: u64,
    /// Running while it enters or leaves; `None` once settled in.
    controller: Option<AnimationController>,
    /// Set for a removed item.
    removed: Option<AnimatedRemovedItemBuilder>,
}

impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slot")
            .field("id", &self.id)
            .field("value", &self.value())
            .field("removed", &self.removed.is_some())
            .finish_non_exhaustive()
    }
}

impl Slot {
    fn value(&self) -> f64 {
        self.controller.as_ref().map_or(1.0, AnimationController::value)
    }
}

/// The state of a [`SliverAnimatedList`]. Change it through
/// `StateHandle<SliverAnimatedListState>`.
#[derive(Debug, Default)]
pub struct SliverAnimatedListState {
    slots: Vec<Slot>,
    next_id: u64,
}

impl SliverAnimatedListState {
    /// The number of items in the data (removed ones still leaving are not
    /// counted).
    pub fn item_count(&self) -> usize {
        self.slots.iter().filter(|s| s.removed.is_none()).count()
    }

    /// The number of built entries, removed ones still leaving included.
    pub fn entry_count(&self) -> usize {
        self.slots.len()
    }

    /// The position in `slots` of the item at `index`; the end for
    /// `index == item_count`.
    fn slot_of(&self, index: usize) -> Option<usize> {
        let mut live = 0;
        for (position, slot) in self.slots.iter().enumerate() {
            if slot.removed.is_none() {
                if live == index {
                    return Some(position);
                }
                live += 1;
            }
        }
        (live == index).then_some(self.slots.len())
    }

    fn new_slot(&mut self, controller: Option<AnimationController>) -> Slot {
        let id = self.next_id;
        self.next_id += 1;
        Slot {
            id,
            controller,
            removed: None,
        }
    }

    fn insert(&mut self, index: usize, count: usize, duration: Duration) -> bool {
        let Some(position) = self.slot_of(index) else {
            return false;
        };
        for offset in 0..count {
            let mut controller = AnimationController::new(duration);
            controller.forward(Some(0.0));
            let slot = self.new_slot(Some(controller));
            self.slots.insert(position + offset, slot);
        }
        true
    }

    fn remove(&mut self, index: usize, builder: &AnimatedRemovedItemBuilder, duration: Duration) -> bool {
        let Some(position) = self.slot_of(index).filter(|&p| p < self.slots.len()) else {
            return false;
        };
        let slot = &mut self.slots[position];
        let controller = slot
            .controller
            .get_or_insert_with(|| AnimationController::new(duration).with_value(1.0));
        controller.reverse(None);
        slot.removed = Some(builder.clone());
        true
    }
}

impl StatefulWidget for SliverAnimatedList {
    type State = SliverAnimatedListState;

    fn create_state(&self) -> SliverAnimatedListState {
        let mut state = SliverAnimatedListState::default();
        for _ in 0..self.initial_item_count {
            let slot = state.new_slot(None);
            state.slots.push(slot);
        }
        state
    }
}

/// What the item builder needs of one slot, captured at build.
#[derive(Clone)]
enum Entry {
    Item {
        index: usize,
        value: f64,
    },
    Removed {
        builder: AnimatedRemovedItemBuilder,
        value: f64,
    },
}

/// The key that keeps an entry's element (and state) as entries come and
/// go around it.
fn entry_key(id: u64) -> Key {
    Key::value(("molt_animated_list_entry", id))
}

/// Passes its child through, so the entry key does not replace a key the
/// item builder set.
#[derive(Clone, Debug)]
struct AnimatedListEntry(Widget);

impl StatelessWidget for AnimatedListEntry {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.0.clone()
    }
}

impl State<SliverAnimatedList> for SliverAnimatedListState {
    fn on_tick(&mut self, _widget: &SliverAnimatedList, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let mut animating = false;
        for slot in &mut self.slots {
            if let Some(controller) = &mut slot.controller {
                controller.tick(elapsed);
                animating |= controller.is_animating();
            }
        }
        self.slots.retain(|s| {
            !(s.removed.is_some()
                && s.controller
                    .as_ref()
                    .is_some_and(AnimationController::is_dismissed))
        });
        for slot in &mut self.slots {
            if slot.removed.is_none()
                && slot
                    .controller
                    .as_ref()
                    .is_some_and(AnimationController::is_completed)
            {
                slot.controller = None;
            }
        }
        cx.mark_needs_build();
        if !animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &SliverAnimatedList, _cx: &mut BuildCx<'_>) -> Widget {
        let mut index = 0;
        let entries: Rc<Vec<(u64, Entry)>> = Rc::new(
            self.slots
                .iter()
                .map(|slot| {
                    let entry = if let Some(builder) = &slot.removed {
                        Entry::Removed {
                            builder: builder.clone(),
                            value: slot.value(),
                        }
                    } else {
                        index += 1;
                        Entry::Item {
                            index: index - 1,
                            value: slot.value(),
                        }
                    };
                    (slot.id, entry)
                })
                .collect(),
        );
        let ids: Rc<Vec<Key>> = Rc::new(entries.iter().map(|(id, _)| entry_key(*id)).collect());
        let builder = widget.item_builder.clone();
        let build_entries = entries.clone();
        let delegate = SliverChildBuilderDelegate::new(Some(entries.len()), move |cx, position| {
            let (id, entry) = build_entries.get(position)?;
            let child = match entry {
                Entry::Item { index, value } => builder(cx, *index, *value),
                Entry::Removed { builder, value } => builder(cx, *value),
            };
            Some(AnimatedListEntry(child).into_widget().with_key(entry_key(*id)))
        })
        .find_child_index(move |key| ids.iter().position(|k| k == key));
        SliverList::new(delegate).into_widget()
    }
}

impl StateHandle<SliverAnimatedListState> {
    /// Inserts an item at `index` (counting items in the data), animating
    /// in over `duration` (`None`: 300 ms). Flutter's `insertItem`. Returns
    /// false for an index past the end.
    pub fn insert_item(&self, cx: &mut impl OwnerContext, index: usize, duration: Option<Duration>) -> bool {
        self.insert_all_items(cx, index, 1, duration)
    }

    /// Inserts `count` items starting at `index`. Flutter's
    /// `insertAllItems`.
    pub fn insert_all_items(
        &self,
        cx: &mut impl OwnerContext,
        index: usize,
        count: usize,
        duration: Option<Duration>,
    ) -> bool {
        let duration = duration.unwrap_or(ANIMATED_LIST_DURATION);
        let mut done = false;
        self.set_state(cx, |s| done = s.insert(index, count, duration));
        if done {
            self.start_ticker(cx);
        }
        done
    }

    /// Removes the item at `index`: `builder` builds it while it animates
    /// out over `duration` (`None`: 300 ms), then it is gone. Flutter's
    /// `removeItem`. Returns false for an index past the end.
    pub fn remove_item(
        &self,
        cx: &mut impl OwnerContext,
        index: usize,
        builder: impl Fn(&mut BuildCx<'_>, f64) -> Widget + 'static,
        duration: Option<Duration>,
    ) -> bool {
        let duration = duration.unwrap_or(ANIMATED_LIST_DURATION);
        let builder: AnimatedRemovedItemBuilder = Rc::new(builder);
        let mut done = false;
        self.set_state(cx, |s| done = s.remove(index, &builder, duration));
        if done {
            self.start_ticker(cx);
        }
        done
    }

    /// Removes every item, each built by `builder` as it leaves. Flutter's
    /// `removeAllItems`.
    pub fn remove_all_items(
        &self,
        cx: &mut impl OwnerContext,
        builder: impl Fn(&mut BuildCx<'_>, f64) -> Widget + 'static,
        duration: Option<Duration>,
    ) {
        let duration = duration.unwrap_or(ANIMATED_LIST_DURATION);
        let builder: AnimatedRemovedItemBuilder = Rc::new(builder);
        let mut any = false;
        self.set_state(cx, |s| {
            while s.item_count() > 0 {
                any |= s.remove(0, &builder, duration);
            }
        });
        if any {
            self.start_ticker(cx);
        }
    }

    /// The number of items in the data.
    pub fn item_count(&self, cx: &impl OwnerContext) -> Option<usize> {
        self.read(cx, SliverAnimatedListState::item_count)
    }

    /// The number of built entries, removed ones still leaving included.
    pub fn entry_count(&self, cx: &impl OwnerContext) -> Option<usize> {
        self.read(cx, SliverAnimatedListState::entry_count)
    }
}

impl SliverAnimatedListState {
    /// The handle of the sliver keyed `key`.
    pub fn handle_of(cx: &impl OwnerContext, key: &GlobalKey) -> Option<StateHandle<Self>> {
        let owner = owner_of(cx);
        let element = owner.element_for(key)?;
        let handle = StateHandle::<Self>::new(element);
        handle.is_mounted(cx).then_some(handle)
    }
}

/// A scrolling list whose items animate in and out. Flutter's
/// `AnimatedList`: a [`SliverAnimatedList`] in a scroll view.
#[derive(Clone, Debug)]
pub struct AnimatedList {
    /// The shared scroll view settings.
    pub view: ScrollView,
    /// The list.
    pub sliver: SliverAnimatedList,
}

impl AnimatedList {
    /// `initial_item_count` items from `item_builder`.
    pub fn new(
        initial_item_count: usize,
        item_builder: impl Fn(&mut BuildCx<'_>, usize, f64) -> Widget + 'static,
    ) -> Self {
        Self {
            view: ScrollView::default(),
            sliver: SliverAnimatedList::new(initial_item_count, item_builder),
        }
    }

    /// The list state above the element being built. Flutter's
    /// `AnimatedList.maybeOf`.
    pub fn of(cx: &BuildCx<'_>) -> Option<StateHandle<SliverAnimatedListState>> {
        SliverAnimatedList::of(cx)
    }

    /// The list state of the animated list keyed `key`.
    pub fn handle_of(
        cx: &impl OwnerContext,
        key: &GlobalKey,
    ) -> Option<StateHandle<SliverAnimatedListState>> {
        let owner = owner_of(cx);
        let root = owner.element_for(key)?;
        let found = find_sliver(owner, root, 32)?;
        Some(StateHandle::new(found))
    }
}

/// The first [`SliverAnimatedList`] at or below `element`, depth first.
fn find_sliver(owner: &crate::owner::BuildOwner, element: ElementId, depth: usize) -> Option<ElementId> {
    if owner
        .widget(element)
        .is_some_and(Widget::is::<SliverAnimatedList>)
    {
        return Some(element);
    }
    if depth == 0 {
        return None;
    }
    owner
        .children(element)
        .into_iter()
        .find_map(|child| find_sliver(owner, child, depth - 1))
}

crate::scroll_view::scroll_view_setters!(AnimatedList);

impl StatelessWidget for AnimatedList {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.view.build_slivers(vec![self.sliver.clone().into_widget()])
    }
}
