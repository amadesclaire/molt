//! [`Overlay`], [`OverlayEntry`], the [`OverlayHandle`] that edits an
//! overlay's entries, and [`OverlayPortal`].
//!
//! Flutter's `Overlay` is a stack of entries that can be inserted, removed
//! and rearranged at any time by code holding an `OverlayState`. Here the
//! state lives in the overlay's element, and code edits it through a copyable
//! [`OverlayHandle`] found with [`Overlay::of`], from builds and from event
//! callbacks alike.
//!
//! As in Flutter's `_Theater`, the entries from the topmost opaque entry up
//! are onstage: built, laid out, painted and hit tested. Entries below it
//! are built only when they [maintain state](OverlayEntry::maintain_state),
//! and then they are offstage: laid out (unlike Flutter, which skips their
//! layout) but neither painted, hit tested nor seen by semantics.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use molt_core::{BoxConstraints, Offset, Size};
use molt_render::{HitTestCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, SemanticsCtx, StackParentData};

use crate::basic::SizedBox;
use crate::context::{BuildCx, OwnerContext, owner_of, owner_of_mut};
use crate::element::ElementId;
use crate::hooks::post_build;
use crate::key::Key;
use crate::owner::BuildOwner;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget};

static NEXT_ENTRY_ID: AtomicU64 = AtomicU64::new(1);

/// Identifies an [`OverlayEntry`] in its overlay. Every entry gets a fresh
/// id when it is created; clones of an entry share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OverlayEntryId(u64);

impl OverlayEntryId {
    fn next() -> Self {
        Self(NEXT_ENTRY_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// The builder of an [`OverlayEntry`].
pub type OverlayEntryBuilder = Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>;

/// One layer of an [`Overlay`]. Flutter's `OverlayEntry`.
///
/// The builder runs in the context of the entry inside the overlay, so
/// [`Overlay::of`] finds that overlay. It runs again when the overlay is
/// told to [rebuild the entry](OverlayHandle::mark_needs_build) or when an
/// inherited widget it depends on changes, not when the overlay rebuilds.
#[derive(Clone)]
pub struct OverlayEntry {
    id: OverlayEntryId,
    builder: OverlayEntryBuilder,
    opaque: bool,
    maintain_state: bool,
}

impl OverlayEntry {
    /// An entry built by `builder`, neither opaque nor maintaining state.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self {
            id: OverlayEntryId::next(),
            builder: Rc::new(builder),
            opaque: false,
            maintain_state: false,
        }
    }

    /// Sets whether the entry covers the whole overlay, so entries below it
    /// need not be painted (or built, unless they maintain state).
    #[must_use]
    pub fn opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    /// Sets whether the entry stays built (offstage) while an opaque entry
    /// above it hides it.
    #[must_use]
    pub fn maintain_state(mut self, maintain_state: bool) -> Self {
        self.maintain_state = maintain_state;
        self
    }

    /// The entry's id.
    pub fn id(&self) -> OverlayEntryId {
        self.id
    }

    /// Whether the entry is opaque.
    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Whether the entry maintains state.
    pub fn maintains_state(&self) -> bool {
        self.maintain_state
    }
}

impl fmt::Debug for OverlayEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayEntry")
            .field("id", &self.id)
            .field("opaque", &self.opaque)
            .field("maintain_state", &self.maintain_state)
            .finish_non_exhaustive()
    }
}

/// A stack of [`OverlayEntry`]s that can be edited at run time. Flutter's
/// `Overlay`.
///
/// The initial entries are read once, when the overlay is mounted; later
/// changes go through the [`OverlayHandle`].
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    /// The entries the overlay starts with, bottom first.
    pub initial_entries: Vec<OverlayEntry>,
}

impl Overlay {
    /// An overlay starting with `initial_entries`, bottom first.
    pub fn new(initial_entries: Vec<OverlayEntry>) -> Self {
        Self { initial_entries }
    }

    /// The handle of the nearest overlay above the element being built.
    /// Flutter's `Overlay.maybeOf(context)`.
    pub fn of(cx: &BuildCx<'_>) -> Option<OverlayHandle> {
        Self::of_element(cx, cx.element())
    }

    /// The handle of the nearest overlay above `element` (or `element`
    /// itself if it is an overlay), for event callbacks.
    pub fn of_element(cx: &impl OwnerContext, element: ElementId) -> Option<OverlayHandle> {
        let owner = owner_of(cx);
        let mut current = Some(element);
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<Overlay>) {
                return Some(OverlayHandle { element: e });
            }
            current = owner.parent(e);
        }
        None
    }
}

/// One entry of a mounted overlay, with its cached widget.
struct Slot {
    entry: OverlayEntry,
    widget: Widget,
}

impl Slot {
    fn new(entry: OverlayEntry) -> Self {
        let widget = EntryWidget {
            id: entry.id,
            builder: Rc::clone(&entry.builder),
        }
        .with_key(Key::value(entry.id));
        Self { entry, widget }
    }
}

/// The state of an [`Overlay`]: its entries, bottom first.
pub struct OverlayState {
    slots: Vec<Slot>,
}

impl fmt::Debug for OverlayState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayState")
            .field(
                "entries",
                &self.slots.iter().map(|s| &s.entry).collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl OverlayState {
    fn index_of(&self, id: OverlayEntryId) -> Option<usize> {
        self.slots.iter().position(|s| s.entry.id == id)
    }

    fn insert_at(&mut self, index: usize, entry: OverlayEntry) {
        if self.index_of(entry.id).is_none() {
            let index = index.min(self.slots.len());
            self.slots.insert(index, Slot::new(entry));
        }
    }

    /// The entry ids, bottom first.
    pub fn entries(&self) -> Vec<OverlayEntryId> {
        self.slots.iter().map(|s| s.entry.id).collect()
    }
}

impl StatefulWidget for Overlay {
    type State = OverlayState;

    fn create_state(&self) -> OverlayState {
        let mut state = OverlayState { slots: Vec::new() };
        for entry in &self.initial_entries {
            state.insert_at(usize::MAX, entry.clone());
        }
        state
    }
}

impl State<Overlay> for OverlayState {
    fn build(&mut self, _widget: &Overlay, _cx: &mut BuildCx<'_>) -> Widget {
        // The lowest onstage entry: the topmost opaque one, or the bottom.
        let mut first_onstage = 0;
        for (i, slot) in self.slots.iter().enumerate().rev() {
            if slot.entry.opaque {
                first_onstage = i;
                break;
            }
        }
        let mut children: Vec<Widget> = self.slots[..first_onstage]
            .iter()
            .filter(|s| s.entry.maintain_state)
            .map(|s| s.widget.clone())
            .collect();
        let skip_count = children.len();
        children.extend(self.slots[first_onstage..].iter().map(|s| s.widget.clone()));
        Theater { skip_count, children }.into_widget()
    }
}

/// A copyable handle to a mounted [`Overlay`], Flutter's `OverlayState`
/// API. Get one with [`Overlay::of`].
///
/// Edits take effect at the next build. When the overlay is gone the
/// methods do nothing (and report failure where they return a value).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayHandle {
    element: ElementId,
}

impl OverlayHandle {
    /// The overlay's element.
    pub fn element(&self) -> ElementId {
        self.element
    }

    fn update<R>(self, cx: &mut impl OwnerContext, f: impl FnOnce(&mut OverlayState) -> R) -> Option<R> {
        let owner = owner_of_mut(cx);
        let result = owner.with_state_mut::<OverlayState, _>(self.element, f)?;
        owner.mark_needs_build(self.element);
        Some(result)
    }

    /// Inserts `entry` on top. Returns its id. Inserting an entry that is
    /// already in the overlay does nothing.
    pub fn insert(&self, cx: &mut impl OwnerContext, entry: OverlayEntry) -> OverlayEntryId {
        let id = entry.id;
        self.update(cx, |s| s.insert_at(usize::MAX, entry));
        id
    }

    /// Inserts `entry` just above the entry `above`, or on top when `above`
    /// is not in the overlay.
    pub fn insert_above(
        &self,
        cx: &mut impl OwnerContext,
        entry: OverlayEntry,
        above: OverlayEntryId,
    ) -> OverlayEntryId {
        let id = entry.id;
        self.update(cx, |s| {
            let index = s.index_of(above).map_or(usize::MAX, |i| i + 1);
            s.insert_at(index, entry);
        });
        id
    }

    /// Inserts `entry` just below the entry `below`, or on top when `below`
    /// is not in the overlay.
    pub fn insert_below(
        &self,
        cx: &mut impl OwnerContext,
        entry: OverlayEntry,
        below: OverlayEntryId,
    ) -> OverlayEntryId {
        let id = entry.id;
        self.update(cx, |s| {
            let index = s.index_of(below).unwrap_or(usize::MAX);
            s.insert_at(index, entry);
        });
        id
    }

    /// Inserts `entries` on top, in order (the last ends up topmost).
    pub fn insert_all(&self, cx: &mut impl OwnerContext, entries: Vec<OverlayEntry>) {
        self.update(cx, |s| {
            for entry in entries {
                s.insert_at(usize::MAX, entry);
            }
        });
    }

    /// Removes the entry `id`. Returns whether it was there. Flutter's
    /// `OverlayEntry.remove`.
    pub fn remove(&self, cx: &mut impl OwnerContext, id: OverlayEntryId) -> bool {
        self.update(cx, |s| match s.index_of(id) {
            Some(index) => {
                s.slots.remove(index);
                true
            }
            None => false,
        })
        .unwrap_or(false)
    }

    /// Rebuilds only the entry `id` at the next build. Flutter's
    /// `OverlayEntry.markNeedsBuild`. Returns whether the entry is built.
    pub fn mark_needs_build(&self, cx: &mut impl OwnerContext, id: OverlayEntryId) -> bool {
        let owner = owner_of_mut(cx);
        match entry_element(owner, self.element, id) {
            Some(element) => {
                owner.mark_needs_build(element);
                true
            }
            None => false,
        }
    }

    /// Moves the entries listed in `order` on top of the others, in that
    /// order (the last ends up topmost). Ids not in the overlay are
    /// skipped; entries not listed keep their order below. Flutter's
    /// `OverlayState.rearrange` with neither `above` nor `below`.
    pub fn rearrange(&self, cx: &mut impl OwnerContext, order: &[OverlayEntryId]) {
        self.update(cx, |s| {
            let mut moved = Vec::new();
            for id in order {
                if let Some(index) = s.index_of(*id) {
                    moved.push(s.slots.remove(index));
                }
            }
            s.slots.extend(moved);
        });
    }

    /// Changes whether the entry `id` is opaque.
    pub fn set_opaque(&self, cx: &mut impl OwnerContext, id: OverlayEntryId, opaque: bool) {
        let owner = owner_of_mut(cx);
        let changed = owner
            .with_state_mut::<OverlayState, _>(self.element, |s| {
                let slot = s.slots.iter_mut().find(|s| s.entry.id == id)?;
                let changed = slot.entry.opaque != opaque;
                slot.entry.opaque = opaque;
                Some(changed)
            })
            .flatten()
            .unwrap_or(false);
        if changed {
            owner.mark_needs_build(self.element);
        }
    }

    /// Changes whether the entry `id` maintains state.
    pub fn set_maintain_state(&self, cx: &mut impl OwnerContext, id: OverlayEntryId, maintain: bool) {
        let owner = owner_of_mut(cx);
        let changed = owner
            .with_state_mut::<OverlayState, _>(self.element, |s| {
                let slot = s.slots.iter_mut().find(|s| s.entry.id == id)?;
                let changed = slot.entry.maintain_state != maintain;
                slot.entry.maintain_state = maintain;
                Some(changed)
            })
            .flatten()
            .unwrap_or(false);
        if changed {
            owner.mark_needs_build(self.element);
        }
    }

    /// The entry ids, bottom first. Empty when the overlay is gone.
    pub fn entries(&self, cx: &impl OwnerContext) -> Vec<OverlayEntryId> {
        owner_of(cx)
            .with_state::<OverlayState, _>(self.element, OverlayState::entries)
            .unwrap_or_default()
    }

    /// Whether the entry `id` is in the overlay.
    pub fn contains(&self, cx: &impl OwnerContext, id: OverlayEntryId) -> bool {
        self.entries(cx).contains(&id)
    }

    /// Whether the overlay is still mounted.
    pub fn is_mounted(&self, cx: &impl OwnerContext) -> bool {
        owner_of(cx)
            .with_state::<OverlayState, _>(self.element, |_| ())
            .is_some()
    }
}

/// The element of entry `id` in the overlay `overlay`, if it is built.
pub(crate) fn entry_element(owner: &BuildOwner, overlay: ElementId, id: OverlayEntryId) -> Option<ElementId> {
    let theater = owner.children(overlay).into_iter().next()?;
    owner.children(theater).into_iter().find(|&e| {
        owner
            .widget(e)
            .and_then(Widget::downcast_ref::<EntryWidget>)
            .is_some_and(|w| w.id == id)
    })
}

// ---------------------------------------------------------------------------
// The entry widget.

/// The widget an overlay builds for each entry: a stateful boundary so the
/// entry rebuilds on its own.
#[derive(Clone)]
struct EntryWidget {
    id: OverlayEntryId,
    builder: OverlayEntryBuilder,
}

impl fmt::Debug for EntryWidget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EntryWidget")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct EntryState;

impl StatefulWidget for EntryWidget {
    type State = EntryState;

    fn create_state(&self) -> EntryState {
        EntryState
    }
}

impl State<EntryWidget> for EntryState {
    fn build(&mut self, widget: &EntryWidget, cx: &mut BuildCx<'_>) -> Widget {
        (widget.builder)(cx)
    }
}

// ---------------------------------------------------------------------------
// The theater.

/// Lays out the entries of an overlay. The first `skip_count` children are
/// offstage.
#[derive(Debug)]
struct Theater {
    skip_count: usize,
    children: Vec<Widget>,
}

impl RenderObjectWidget for Theater {
    type Render = RenderTheater;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderTheater {
        RenderTheater {
            skip_count: self.skip_count,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderTheater>) {
        render.layout_if(
            |r| r.skip_count != self.skip_count,
            |r| r.skip_count = self.skip_count,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

/// The render object of an overlay, Flutter's `_RenderTheater`.
///
/// It takes the biggest size its constraints allow. Children that are not
/// [`Positioned`](crate::Positioned) fill it; positioned ones are placed
/// as in a top-left aligned stack. The first `skip_count` children are
/// laid out but not painted, hit tested or visited for semantics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderTheater {
    /// How many children, from the first, are offstage.
    pub skip_count: usize,
}

impl RenderObject for RenderTheater {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let biggest = constraints.biggest();
        let size = if biggest.width.is_finite() && biggest.height.is_finite() {
            biggest
        } else {
            constraints.smallest()
        };
        for child in ctx.children() {
            let data = ctx
                .child_parent_data::<StackParentData>(child)
                .filter(|d| d.is_positioned())
                .copied();
            match data {
                None => {
                    ctx.layout_child(child, BoxConstraints::tight(size));
                    ctx.position_child(child, Offset::ZERO);
                }
                Some(data) => {
                    let child_size = ctx.layout_child(child, data.positioned_child_constraints(size));
                    let x = match (data.left, data.right) {
                        (Some(left), _) => left,
                        (None, Some(right)) => size.width - right - child_size.width,
                        (None, None) => 0.0,
                    };
                    let y = match (data.top, data.bottom) {
                        (Some(top), _) => top,
                        (None, Some(bottom)) => size.height - bottom - child_size.height,
                        (None, None) => 0.0,
                    };
                    ctx.position_child(child, Offset::new(x, y));
                }
            }
        }
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let children: Vec<RenderId> = ctx.children().skip(self.skip_count).collect();
        for child in children {
            let child_offset = ctx.child_offset(child);
            ctx.paint_child(child, offset + child_offset);
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let children: Vec<RenderId> = ctx.children().skip(self.skip_count).collect();
        for child in children.into_iter().rev() {
            let child_offset = ctx.child_offset(child);
            if ctx.hit_test_child(child, position - child_offset) {
                ctx.add_self(position);
                return true;
            }
        }
        false
    }

    fn visit_children_for_semantics(&self, ctx: &SemanticsCtx<'_>, visit: &mut dyn FnMut(RenderId)) {
        for child in ctx.children().skip(self.skip_count) {
            visit(child);
        }
    }

    fn debug_name(&self) -> &'static str {
        "RenderTheater"
    }
}

// ---------------------------------------------------------------------------
// OverlayPortal.

static NEXT_PORTAL_ID: AtomicU64 = AtomicU64::new(1);

/// Shows and hides the overlay child of an [`OverlayPortal`]. Flutter's
/// `OverlayPortalController`, as a copyable id. Create one, keep it (in a
/// state, say) and pass it to the portal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayPortalController(u64);

impl OverlayPortalController {
    /// A new controller, hidden.
    pub fn new() -> Self {
        Self(NEXT_PORTAL_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// Shows the overlay child.
    pub fn show(&self, cx: &mut impl OwnerContext) {
        self.set(cx, true);
    }

    /// Hides the overlay child.
    pub fn hide(&self, cx: &mut impl OwnerContext) {
        self.set(cx, false);
    }

    /// Shows the overlay child if hidden, hides it otherwise.
    pub fn toggle(&self, cx: &mut impl OwnerContext) {
        let showing = self.is_showing(cx);
        self.set(cx, !showing);
    }

    /// Whether the overlay child is shown (or will be at the next build).
    pub fn is_showing(&self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).hooks.portals.get(&self.0).is_some_and(|p| p.showing)
    }

    fn set(self, cx: &mut impl OwnerContext, showing: bool) {
        let owner = owner_of_mut(cx);
        let portal = owner.hooks.portals.entry(self.0).or_default();
        if portal.showing == showing {
            return;
        }
        portal.showing = showing;
        if let Some(element) = portal.element {
            owner.mark_needs_build(element);
        }
    }
}

impl Default for OverlayPortalController {
    fn default() -> Self {
        Self::new()
    }
}

/// What the owner keeps per [`OverlayPortalController`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PortalRecord {
    showing: bool,
    element: Option<ElementId>,
    entry: Option<(OverlayHandle, OverlayEntryId)>,
}

/// The per-controller records, kept in the owner's frame hooks.
pub(crate) type PortalRecords = HashMap<u64, PortalRecord>;

/// Removes the entries of portals that were unmounted while showing.
/// Returns whether any was removed.
pub(crate) fn sweep_portals(owner: &mut BuildOwner) -> bool {
    let stale: Vec<(u64, OverlayHandle, OverlayEntryId)> = owner
        .hooks
        .portals
        .iter()
        .filter_map(|(&key, r)| {
            let (overlay, id) = r.entry?;
            let alive = r.element.is_some_and(|e| owner.contains(e));
            (!alive).then_some((key, overlay, id))
        })
        .collect();
    let mut work = false;
    for (key, overlay, id) in stale {
        if let Some(record) = owner.hooks.portals.get_mut(&key) {
            record.entry = None;
        }
        work |= overlay.remove(owner, id);
    }
    work
}

/// The builder of an [`OverlayPortal`]'s overlay child.
pub type OverlayChildBuilder = Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>;

/// Builds `child` in place and, while its controller shows it, the overlay
/// child in an entry on top of the nearest [`Overlay`]. Flutter's
/// `OverlayPortal`.
///
/// The overlay child is built in the overlay (inherited widgets come from
/// there, unlike Flutter, which uses the portal's context). It rebuilds
/// whenever the portal rebuilds. Anchor it to the child with a
/// [`CompositedTransformTarget`](crate::CompositedTransformTarget) and a
/// [`CompositedTransformFollower`](crate::CompositedTransformFollower).
#[derive(Clone)]
pub struct OverlayPortal {
    controller: OverlayPortalController,
    overlay_child_builder: OverlayChildBuilder,
    child: Widget,
}

impl OverlayPortal {
    /// A portal showing `overlay_child_builder` when `controller` says so.
    pub fn new<M>(
        controller: OverlayPortalController,
        overlay_child_builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static,
        child: impl IntoWidget<M>,
    ) -> Self {
        Self {
            controller,
            overlay_child_builder: Rc::new(overlay_child_builder),
            child: child.into_widget(),
        }
    }
}

impl fmt::Debug for OverlayPortal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayPortal")
            .field("controller", &self.controller)
            .finish_non_exhaustive()
    }
}

/// The state of an [`OverlayPortal`].
#[derive(Debug, Default)]
pub struct OverlayPortalState {
    entry: Option<(OverlayHandle, OverlayEntryId)>,
}

impl StatefulWidget for OverlayPortal {
    type State = OverlayPortalState;

    fn create_state(&self) -> OverlayPortalState {
        OverlayPortalState::default()
    }
}

impl State<OverlayPortal> for OverlayPortalState {
    fn build(&mut self, widget: &OverlayPortal, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        let key = widget.controller.0;
        let showing = {
            let owner = owner_of_mut(cx);
            let record = owner.hooks.portals.entry(key).or_default();
            record.element = Some(element);
            record.showing
        };
        match (showing, self.entry) {
            (true, None) => {
                if let Some(overlay) = Overlay::of(cx) {
                    let entry = OverlayEntry::new(move |cx| portal_child(cx, element));
                    self.entry = Some((overlay, entry.id()));
                    set_portal_entry(cx, key, self.entry);
                    post_build(cx, move |cx| {
                        overlay.insert(cx, entry);
                    });
                }
            }
            (true, Some((overlay, id))) => post_build(cx, move |cx| {
                overlay.mark_needs_build(cx, id);
            }),
            (false, Some((overlay, id))) => {
                self.entry = None;
                set_portal_entry(cx, key, None);
                post_build(cx, move |cx| {
                    overlay.remove(cx, id);
                });
            }
            (false, None) => {}
        }
        widget.child.clone()
    }
}

fn set_portal_entry(cx: &mut BuildCx<'_>, key: u64, entry: Option<(OverlayHandle, OverlayEntryId)>) {
    if let Some(record) = owner_of_mut(cx).hooks.portals.get_mut(&key) {
        record.entry = entry;
    }
}

/// Builds the overlay child of the portal `portal`, or removes its own
/// entry when the portal is gone.
fn portal_child(cx: &mut BuildCx<'_>, portal: ElementId) -> Widget {
    let builder = owner_of(cx)
        .widget(portal)
        .and_then(Widget::downcast_ref::<OverlayPortal>)
        .map(|p| Rc::clone(&p.overlay_child_builder));
    let entry_owned = owner_of(cx)
        .with_state::<OverlayPortalState, _>(portal, |s| s.entry.is_some())
        .unwrap_or(false);
    if let Some(builder) = builder
        && entry_owned
    {
        return builder(cx);
    }
    // The portal was unmounted while showing: take the entry away.
    let me = owner_of(cx)
        .widget(cx.element())
        .and_then(Widget::downcast_ref::<EntryWidget>)
        .map(|w| w.id);
    if let (Some(overlay), Some(id)) = (Overlay::of(cx), me) {
        post_build(cx, move |cx| {
            overlay.remove(cx, id);
        });
    }
    SizedBox::shrink().into_widget()
}
