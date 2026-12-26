//! [`BuildOwner`]: the element tree, the render tree, and the build and
//! frame pipeline that connects them.
//!
//! This is a port of Flutter's `BuildOwner` plus the reconciliation logic of
//! `Element` in `framework.dart`:
//!
//! - `update_child` and the keyed `update_children` list diff,
//! - `inflate` with global key reparenting (`_retakeInactiveElement`),
//! - `deactivate_child`, and unmounting at the end of the build scope with
//!   children unmounted before their parent,
//! - inherited widget dependencies,
//! - render object attachment: each render-object element puts its render
//!   object under the render object of its nearest render-object ancestor,
//!   right after the render object of the previous sibling. Component
//!   elements in between are transparent.
//!
//! Borrowing: user code runs with a [`BuildCx`] holding `&mut BuildOwner`.
//! Before a call, the widget handle (a cheap `Rc` clone) and, for stateful
//! elements, the state box are taken out of the node; they are put back
//! after. For `update_render_object`, the render tree is moved out of the
//! owner for the duration of the call.

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use molt_core::tree::Tree;
use molt_core::{BoxConstraints, Offset, Size};
use molt_paint::DisplayList;
use molt_render::{HitTestResult, RenderId, RenderTree};

use crate::context::{BuildCx, inherited_of};
use crate::element::{ElementId, ElementKind, ElementNode, InheritedMap, Lifecycle};
use crate::error::{BuildError, FrameError};
use crate::input::InputState;
use crate::key::{GlobalKey, Key};
use crate::widget::{Children, Erased, InheritedWidget, IntoWidget, Widget};

/// The output of one [`BuildOwner::pump`].
#[derive(Clone, Debug, PartialEq)]
pub struct FrameOutput {
    /// The display list of the root render object. Pointer-equal to the
    /// previous frame's list when nothing needed painting.
    pub display_list: Arc<DisplayList>,
    /// The size of the root render object.
    pub size: Size,
}

/// Owns the element tree and the render tree, and runs builds and frames.
///
/// Flutter splits this between `BuildOwner`, `PipelineOwner` and the
/// binding. Here one object holds everything a frame needs.
pub struct BuildOwner {
    pub(crate) elements: Tree<ElementId, ElementNode>,
    pub(crate) render: RenderTree,
    dirty: Vec<ElementId>,
    dirty_needs_resort: bool,
    inactive: Vec<ElementId>,
    global_keys: HashMap<GlobalKey, ElementId>,
    /// Global keys placed during the current build scope, for duplicate
    /// detection.
    claimed: HashMap<GlobalKey, ElementId>,
    root: Option<ElementId>,
    errors: Vec<BuildError>,
    build_count: u64,
    /// The root render object and constraints of the last layout.
    last_layout: Option<(RenderId, BoxConstraints)>,
    /// States with an active ticker, with the frame timestamp of their
    /// first tick and the deadline they asked for after their last tick.
    pub(crate) tickers: HashMap<ElementId, crate::ticker::TickerEntry>,
    /// Pointer input: gestures, listeners, the mouse tracker.
    pub(crate) input: InputState,
    /// Keyboard focus and held keys.
    pub(crate) focus: crate::focus::FocusManager,
    /// Mounted scrollables, lazy slivers and controllers.
    pub(crate) scroll: crate::scrollable::ScrollRegistry,
    /// Semantics action callbacks by element.
    pub(crate) semantics_handlers: HashMap<ElementId, crate::semantics::SemanticsHandlers>,
    /// Post-build callbacks and after-layout hooks.
    pub(crate) hooks: crate::hooks::FrameHooks,
    /// Transient, persistent, and post-frame callback registries.
    pub(crate) scheduler: crate::scheduler::FrameScheduler,
    /// Jobs on the worker thread and their completions.
    pub(crate) async_work: crate::async_work::AsyncWork,
    /// Hero transitions waiting for layout and heroes in flight.
    pub(crate) heroes: crate::heroes::HeroRegistry,
}

/// How many build and layout rounds one [`BuildOwner::pump`] runs at most
/// before it paints what it has and reports
/// [`FrameError::LayoutDidNotSettle`].
pub const MAX_LAYOUT_ROUNDS: usize = 16;

impl Default for BuildOwner {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for BuildOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuildOwner")
            .field("elements", &self.elements.len())
            .field("render_nodes", &self.render.len())
            .field("root", &self.root)
            .field("dirty", &self.dirty.len())
            .finish_non_exhaustive()
    }
}

impl BuildOwner {
    /// Creates an owner with empty trees.
    pub fn new() -> Self {
        let mut render = RenderTree::new();
        render.insert_service(molt_render::SliverChildRequests::new());
        render.insert_service(crate::layout_builder::LayoutBuilderRequests::new());
        Self {
            elements: Tree::new(),
            render,
            dirty: Vec::new(),
            dirty_needs_resort: false,
            inactive: Vec::new(),
            global_keys: HashMap::new(),
            claimed: HashMap::new(),
            root: None,
            errors: Vec::new(),
            build_count: 0,
            last_layout: None,
            tickers: HashMap::new(),
            input: InputState::default(),
            focus: crate::focus::FocusManager::default(),
            scroll: crate::scrollable::ScrollRegistry::default(),
            semantics_handlers: HashMap::new(),
            hooks: crate::hooks::FrameHooks::default(),
            scheduler: crate::scheduler::FrameScheduler::default(),
            async_work: crate::async_work::AsyncWork::default(),
            heroes: crate::heroes::HeroRegistry::default(),
        }
    }

    // -----------------------------------------------------------------------
    // Public queries.

    /// The root element.
    pub fn root(&self) -> Option<ElementId> {
        self.root
    }

    /// The render tree.
    pub fn render_tree(&self) -> &RenderTree {
        &self.render
    }

    /// The render tree, mutably. Changing render objects that elements own
    /// behind the framework's back is allowed, but the next update of their
    /// widget may overwrite the change.
    pub fn render_tree_mut(&mut self) -> &mut RenderTree {
        &mut self.render
    }

    /// Number of elements, including inactive ones not yet unmounted.
    pub fn elements_len(&self) -> usize {
        self.elements.len()
    }

    /// Whether `element` is mounted.
    pub fn contains(&self, element: ElementId) -> bool {
        self.elements.contains(element)
    }

    /// The widget configuring `element`.
    pub fn widget(&self, element: ElementId) -> Option<&Widget> {
        self.elements.get(element).map(|n| &n.widget)
    }

    /// The parent of `element`.
    pub fn parent(&self, element: ElementId) -> Option<ElementId> {
        self.elements.parent(element)
    }

    /// The children of `element`, in order. A component element has at
    /// most one.
    pub fn children(&self, element: ElementId) -> Vec<ElementId> {
        self.elements.children(element).collect()
    }

    /// Number of ancestors of `element`.
    pub fn depth(&self, element: ElementId) -> Option<usize> {
        self.elements.get(element).map(|n| n.depth)
    }

    /// Whether `element` is waiting to be rebuilt.
    pub fn is_dirty(&self, element: ElementId) -> bool {
        self.elements.get(element).is_some_and(|n| n.dirty)
    }

    /// `element` and everything below it, in depth-first pre-order.
    pub fn descendants(&self, element: ElementId) -> Vec<ElementId> {
        self.elements.descendants(element).collect()
    }

    /// The render object of `element`: its own for a render-object element,
    /// otherwise that of the nearest render-object element below it, like
    /// Flutter's `Element.renderObject`.
    pub fn render_object_of(&self, element: ElementId) -> Option<RenderId> {
        let top = self.top_render_element(element)?;
        let id = self.elements.get(top)?.kind.render_id()?;
        self.render.contains(id).then_some(id)
    }

    /// The element registered for `key`.
    pub fn element_for(&self, key: &GlobalKey) -> Option<ElementId> {
        self.global_keys
            .get(key)
            .copied()
            .filter(|&e| self.elements.contains(e))
    }

    /// The render object of the element registered for `key`.
    pub fn render_object_for(&self, key: &GlobalKey) -> Option<RenderId> {
        self.render_object_of(self.element_for(key)?)
    }

    /// Total number of `build` calls of stateless and stateful elements so
    /// far. Useful to assert that nothing was rebuilt.
    pub fn build_count(&self) -> u64 {
        self.build_count
    }

    /// Stores a service on the render tree, replacing and returning any
    /// earlier value of the same type. Render objects read services during
    /// layout; [`RenderParagraph`](molt_text::RenderParagraph) needs a
    /// [`FontCollection`](molt_text::FontCollection). Insert services before
    /// the first frame: render objects that already laid out without one
    /// only see it after their next layout.
    pub fn insert_service<T: std::any::Any>(&mut self, value: T) -> Option<T> {
        self.render.insert_service(value)
    }

    /// The service of type `T` on the render tree, if any.
    pub fn service<T: std::any::Any>(&self) -> Option<&T> {
        self.render.service()
    }

    /// The service of type `T` on the render tree, mutably, if any.
    pub fn service_mut<T: std::any::Any>(&mut self) -> Option<&mut T> {
        self.render.service_mut()
    }

    /// Whether any element is waiting to be rebuilt.
    pub fn needs_build(&self) -> bool {
        self.dirty.iter().any(|&e| self.is_dirty(e))
    }

    // -----------------------------------------------------------------------
    // Building.

    /// Mounts `widget` as the root, or updates the root element with it if
    /// [`Widget::can_update`] allows, otherwise replaces the root. Then
    /// rebuilds whatever is dirty and unmounts what was removed.
    ///
    /// # Errors
    ///
    /// The first [`BuildError`] of the build. The tree is consistent either
    /// way.
    pub fn set_root<M>(&mut self, widget: impl IntoWidget<M>) -> Result<(), BuildError> {
        let widget = widget.into_widget();
        self.run_scope(|owner| {
            let root = owner.root;
            owner.root = owner.update_child(None, root, Some(&widget), None);
        })
    }

    /// Removes the root and unmounts the whole tree.
    ///
    /// # Errors
    ///
    /// The first [`BuildError`] of the build.
    pub fn clear_root(&mut self) -> Result<(), BuildError> {
        self.run_scope(|owner| {
            let root = owner.root;
            owner.root = owner.update_child(None, root, None, None);
        })
    }

    /// Rebuilds every dirty element, shallowest first, then unmounts the
    /// elements removed during the build. Flutter's `buildScope` followed by
    /// `finalizeTree`.
    ///
    /// # Errors
    ///
    /// The first [`BuildError`] recorded since the previous build scope. The
    /// tree is consistent either way.
    pub fn build_scope(&mut self) -> Result<(), BuildError> {
        self.run_scope(|_| {})
    }

    /// Runs one frame: build, layout and paint, with a loop between build
    /// and layout for the work layout discovers.
    ///
    /// 1. Completions of finished [`spawn_async`](Self::spawn_async) jobs
    ///    run; scroll notifications queued since the last event are
    ///    delivered.
    /// 2. Each round: [`build_scope`](Self::build_scope); every
    ///    scrollable's pixels are copied to its viewport; layout of the
    ///    root render object with `constraints`; then the owner takes the
    ///    work layout left behind: scroll positions take the new viewport
    ///    and content extents (a corrected position goes back to the
    ///    viewport), lazy slivers get the children they asked for through
    ///    [`SliverChildRequests`](molt_render::SliverChildRequests), layout
    ///    builders get their new constraints, and scroll notifications are
    ///    delivered. If any of that dirtied an element or a render object,
    ///    another round runs.
    /// 3. After at most [`MAX_LAYOUT_ROUNDS`] rounds the frame paints. A
    ///    frame cut off this way reports
    ///    [`FrameError::LayoutDidNotSettle`], and the next frame carries on.
    ///
    /// A frame where nothing asks for more work runs one round, as before.
    /// Lazy lists and layout builders whose constraints changed add a
    /// round each time they need new children or a rebuild.
    /// [`last_frame_layout_rounds`](Self::last_frame_layout_rounds) tells
    /// how many rounds the last frame took.
    ///
    /// All phases run even if an earlier one reports an error, so the trees
    /// stay usable.
    ///
    /// # Errors
    ///
    /// The first error of the frame, build errors first.
    pub fn pump(&mut self, constraints: BoxConstraints) -> Result<FrameOutput, FrameError> {
        self.set_scheduler_phase(crate::scheduler::SchedulerPhase::PersistentCallbacks);
        self.poll_async(None);
        self.dispatch_scroll_notifications();
        let mut build_error: Option<BuildError> = None;
        let mut layout_error = None;
        let mut rounds = 0;
        let mut settled = true;
        loop {
            rounds += 1;
            if let Err(e) = self.build_scope() {
                build_error.get_or_insert(e);
            }
            let Some(root) = self.render.root() else {
                self.last_layout = None;
                self.scroll.last_frame_rounds = rounds;
                self.finish_frame_callbacks();
                return match build_error {
                    Some(e) => Err(e.into()),
                    None => Ok(FrameOutput {
                        display_list: Arc::new(DisplayList::default()),
                        size: Size::ZERO,
                    }),
                };
            };
            self.sync_scroll_offsets();
            let layout = if self.last_layout == Some((root, constraints)) {
                self.render.flush_layout()
            } else {
                self.render.layout(root, constraints).map(|_| ())
            };
            self.last_layout = Some((root, constraints));
            if let Err(e) = layout {
                layout_error.get_or_insert(e);
            }
            let mut work = self.apply_scroll_dimensions();
            work |= self.fulfil_sliver_requests();
            work |= self.fulfil_layout_builder_requests();
            work |= self.text_after_layout();
            work |= self.run_after_layout_hooks();
            work |= self.heroes_after_layout();
            self.dispatch_scroll_notifications();
            work |= self.needs_build();
            if !work {
                break;
            }
            if rounds >= MAX_LAYOUT_ROUNDS {
                settled = false;
                // Lay out what the last round changed, so paint sees a
                // laid out tree.
                if let Err(e) = self.render.flush_layout() {
                    layout_error.get_or_insert(e);
                }
                break;
            }
        }
        self.scroll.last_frame_rounds = rounds;
        let Some(root) = self.render.root() else {
            self.finish_frame_callbacks();
            return Ok(FrameOutput {
                display_list: Arc::new(DisplayList::default()),
                size: Size::ZERO,
            });
        };
        let paint = self.render.flush_paint(root);
        self.post_frame_mouse_check();
        self.finish_frame_callbacks();
        if let Some(e) = build_error {
            return Err(e.into());
        }
        if let Some(e) = layout_error {
            return Err(e.into());
        }
        let display_list = paint?;
        if !settled {
            return Err(FrameError::LayoutDidNotSettle { rounds });
        }
        Ok(FrameOutput {
            display_list,
            size: self.render.size(root).unwrap_or(Size::ZERO),
        })
    }

    /// How many build and layout rounds the last [`pump`](Self::pump)
    /// ran (see there). 1 when layout asked for nothing.
    pub fn last_frame_layout_rounds(&self) -> usize {
        self.scroll.last_frame_rounds
    }

    /// Hit tests the render tree from its root at `position`.
    pub fn hit_test(&self, position: Offset) -> HitTestResult {
        match self.render.root() {
            Some(root) => self.render.hit_test(root, position),
            None => HitTestResult::new(),
        }
    }

    /// Takes every error recorded since the last build scope.
    pub fn take_errors(&mut self) -> Vec<BuildError> {
        std::mem::take(&mut self.errors)
    }

    /// Work that follows every input event: applies pending focus changes.
    pub(crate) fn after_input(&mut self) {
        self.apply_focus_changes();
        self.dispatch_scroll_notifications();
    }

    pub(crate) fn record(&mut self, error: BuildError) {
        self.errors.push(error);
    }

    fn run_scope(&mut self, f: impl FnOnce(&mut Self)) -> Result<(), BuildError> {
        self.claimed.clear();
        f(self);
        self.flush_dirty();
        self.finalize_tree();
        self.claimed.clear();
        self.flush_pending_gestures();
        // Focus changes made during the build (attachments, autofocus,
        // removals) notify their widgets, which may need another pass.
        for _ in 0..4 {
            self.run_post_build_callbacks();
            self.apply_focus_changes();
            if !self.needs_build() {
                break;
            }
            self.flush_dirty();
            self.finalize_tree();
            self.claimed.clear();
            self.flush_pending_gestures();
        }
        let errors = std::mem::take(&mut self.errors);
        match errors.into_iter().next() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// Flutter's `buildScope` loop: rebuild in depth order, re-sorting when
    /// elements are scheduled during the pass.
    fn flush_dirty(&mut self) {
        self.sort_dirty();
        let mut index = 0;
        let mut count = self.dirty.len();
        while index < count {
            let element = self.dirty[index];
            self.rebuild(element, false);
            index += 1;
            if count < self.dirty.len() || self.dirty_needs_resort {
                self.sort_dirty();
                count = self.dirty.len();
                // Elements that were dirty but inactive may have moved right
                // of the index. Step back to just after the last clean one.
                while index > 0 && self.is_dirty(self.dirty[index - 1]) {
                    index -= 1;
                }
            }
        }
        for element in std::mem::take(&mut self.dirty) {
            if let Some(node) = self.elements.get_mut(element) {
                node.in_dirty_list = false;
            }
        }
        self.dirty_needs_resort = false;
    }

    fn sort_dirty(&mut self) {
        let elements = &self.elements;
        // Shallowest first; among equals, clean ones first, as in Flutter's
        // `Element._sort`. `flush_dirty` steps back over dirty entries after
        // a resort, so every dirty element must sit after the clean ones of
        // its depth or it would be skipped. Dead ids last.
        self.dirty
            .sort_by_key(|&e| elements.get(e).map_or((usize::MAX, true), |n| (n.depth, n.dirty)));
        self.dirty_needs_resort = false;
    }

    /// Marks `element` as needing a rebuild, like Flutter's
    /// `markNeedsBuild`. Ignored for inactive or already dirty elements.
    pub(crate) fn mark_needs_build(&mut self, element: ElementId) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        if !node.is_active() || node.dirty {
            return;
        }
        node.dirty = true;
        self.schedule_build(element);
    }

    fn schedule_build(&mut self, element: ElementId) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        if node.in_dirty_list {
            self.dirty_needs_resort = true;
            return;
        }
        node.in_dirty_list = true;
        self.dirty.push(element);
    }

    /// Unmounts every inactive element, deepest first. Flutter's
    /// `finalizeTree`.
    fn finalize_tree(&mut self) {
        let mut inactive = std::mem::take(&mut self.inactive);
        let elements = &self.elements;
        inactive.sort_by_key(|&e| elements.get(e).map_or(0, |n| n.depth));
        for element in inactive.into_iter().rev() {
            let unmount = self
                .elements
                .get(element)
                .is_some_and(|n| n.lifecycle == Lifecycle::Inactive)
                && self.elements.parent(element).is_none();
            if unmount {
                self.unmount(element);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Reconciliation.

    /// Flutter's `Element.updateChild`. `slot` is the previous sibling of
    /// the child among `parent`'s children (`None` for the first). Returns
    /// the element now standing for `new`.
    pub(crate) fn update_child(
        &mut self,
        parent: Option<ElementId>,
        child: Option<ElementId>,
        new: Option<&Widget>,
        slot: Option<ElementId>,
    ) -> Option<ElementId> {
        let Some(new) = new else {
            if let Some(child) = child {
                self.deactivate_child(child);
            }
            return None;
        };
        if let Some(child) = child
            && let Some(node) = self.elements.get(child)
        {
            if Widget::ptr_eq(&node.widget, new) {
                self.update_slot(child, slot);
                let _ = self.claim(new, child);
                return Some(child);
            }
            if Widget::can_update(&node.widget, new) {
                self.update_slot(child, slot);
                let _ = self.claim(new, child);
                self.update(child, new);
                return Some(child);
            }
            self.deactivate_child(child);
        }
        self.inflate(parent, new, slot)
    }

    /// Moves `child` to sit right after `slot` among its siblings, and its
    /// render object with it. Flutter's `updateSlotForChild`.
    fn update_slot(&mut self, child: ElementId, slot: Option<ElementId>) {
        if self.elements.prev_sibling(child) == slot || self.elements.parent(child).is_none() {
            return;
        }
        if let Err(e) = self.elements.move_child_after(child, slot) {
            self.record(BuildError::ElementTree(e));
            return;
        }
        self.place_render(child);
    }

    /// Records that `element` holds the global key of `widget` in this
    /// build. A second element claiming the same key is a duplicate.
    /// Returns false, recording the error, for a duplicate.
    fn claim(&mut self, widget: &Widget, element: ElementId) -> bool {
        let Some(key) = widget.key().and_then(Key::as_global) else {
            return true;
        };
        match self.claimed.get(&key) {
            Some(&other) if other != element => {
                self.record(BuildError::DuplicateGlobalKey(key));
                false
            }
            _ => {
                self.claimed.insert(key, element);
                true
            }
        }
    }

    /// Flutter's `Element.update` for each element kind.
    fn update(&mut self, element: ElementId, new: &Widget) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        let old = std::mem::replace(&mut node.widget, new.clone());
        let new = new.clone();
        match &mut node.kind {
            ElementKind::Stateless => self.rebuild(element, true),
            ElementKind::Stateful { state, .. } => {
                if let Some(mut taken) = state.take() {
                    taken.did_update_widget(old.as_any(), new.as_any(), &mut BuildCx::new(self, element));
                    self.put_state(element, taken);
                }
                self.rebuild(element, true);
            }
            ElementKind::Inherited { dependents } => {
                let notify = match new.erased() {
                    Erased::Inherited(inherited) => inherited.update_should_notify(old.as_any()),
                    _ => false,
                };
                if notify {
                    let dependents: Vec<ElementId> = dependents.iter().copied().collect();
                    for dependent in dependents {
                        self.did_change_dependencies(dependent);
                    }
                }
                self.rebuild(element, true);
            }
            ElementKind::ParentData => {
                if let Some(top) = self.top_render_element(element) {
                    self.apply_parent_data(top);
                }
                self.rebuild(element, true);
            }
            ElementKind::Render { .. } => {
                self.update_render_object(element, &new);
                if let Some(node) = self.elements.get_mut(element) {
                    node.dirty = false;
                }
                if let Erased::Render(render) = new.erased() {
                    self.update_render_children(element, render.children());
                }
            }
        }
    }

    /// An inherited element this one depends on changed. Flutter's
    /// `Element.didChangeDependencies` (and the `StatefulElement` override).
    fn did_change_dependencies(&mut self, element: ElementId) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        if let ElementKind::Stateful {
            did_change_dependencies,
            ..
        } = &mut node.kind
        {
            *did_change_dependencies = true;
        }
        self.mark_needs_build(element);
    }

    /// Flutter's `Element.rebuild`.
    fn rebuild(&mut self, element: ElementId, force: bool) {
        let Some(node) = self.elements.get(element) else {
            return;
        };
        if !node.is_active() || (!node.dirty && !force) {
            return;
        }
        self.perform_rebuild(element);
    }

    /// Flutter's `performRebuild`: build, then update the child with the
    /// result. Render-object elements only update their render object.
    fn perform_rebuild(&mut self, element: ElementId) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        let widget = node.widget.clone();
        let built = match &mut node.kind {
            ElementKind::Render { .. } => {
                self.update_render_object(element, &widget);
                if let Some(node) = self.elements.get_mut(element) {
                    node.dirty = false;
                }
                return;
            }
            ElementKind::Stateless => {
                let Erased::Stateless(stateless) = widget.erased() else {
                    return;
                };
                self.build_count += 1;
                Some(stateless.build(&mut BuildCx::new(self, element)))
            }
            ElementKind::Stateful {
                state,
                did_change_dependencies,
            } => {
                let changed = std::mem::take(did_change_dependencies);
                let Some(mut taken) = state.take() else {
                    return;
                };
                let mut cx = BuildCx::new(self, element);
                if changed {
                    taken.did_change_dependencies(&mut cx);
                }
                let built = taken.build(widget.as_any(), &mut cx);
                self.build_count += 1;
                let keep_alive = taken.wants_keep_alive();
                self.put_state(element, taken);
                self.note_keep_alive(element, keep_alive);
                built
            }
            ElementKind::Inherited { .. } => match widget.erased() {
                Erased::Inherited(inherited) => Some(inherited.child().clone()),
                _ => None,
            },
            ElementKind::ParentData => match widget.erased() {
                Erased::ParentData(parent_data) => Some(parent_data.child().clone()),
                _ => None,
            },
        };
        // Cleared after build, so set_state on this element during its own
        // build cannot schedule it again (Flutter ignores such calls).
        if let Some(node) = self.elements.get_mut(element) {
            node.dirty = false;
        }
        let Some(built) = built else {
            return;
        };
        let child = self.elements.first_child(element);
        self.update_child(Some(element), child, Some(&built), None);
    }

    pub(crate) fn put_state(&mut self, element: ElementId, taken: Box<dyn crate::widget::AnyState>) {
        if let Some(node) = self.elements.get_mut(element)
            && let ElementKind::Stateful { state, .. } = &mut node.kind
        {
            *state = Some(taken);
        }
    }

    fn update_render_object(&mut self, element: ElementId, widget: &Widget) {
        let Erased::Render(render) = widget.erased() else {
            return;
        };
        let Some(id) = self.elements.get(element).and_then(|n| n.kind.render_id()) else {
            return;
        };
        let mut tree = std::mem::take(&mut self.render);
        render.update_render_object(&mut BuildCx::new(self, element), &mut tree, id);
        self.render = tree;
    }

    /// Flutter's `RenderObjectElement.updateChildren`: the keyed list diff.
    ///
    /// 1. Walk both lists from the top while the widgets can update the old
    ///    elements in place.
    /// 2. Scan from the bottom the same way, without updating yet.
    /// 3. In the middle, map the remaining old elements by key (unkeyed ones
    ///    are deactivated), then match each new widget by key or inflate it.
    /// 4. Update the bottom part.
    /// 5. Deactivate the old keyed elements that found no match.
    ///
    /// Each child is placed right after the previous new child, so element
    /// order, and with it render order, follows the widget order.
    fn update_children(&mut self, parent: ElementId, new_widgets: &[Widget]) {
        self.check_duplicate_keys(new_widgets);
        let old: Vec<ElementId> = self.elements.children(parent).collect();
        // A child stolen by a global key elsewhere during this update is no
        // longer ours (Flutter's forgotten children).
        let ours = |owner: &Self, e: ElementId| (owner.elements.parent(e) == Some(parent)).then_some(e);

        let (mut new_top, mut old_top) = (0, 0);
        let (mut new_end, mut old_end) = (new_widgets.len(), old.len());
        let mut previous: Option<ElementId> = None;

        // 1. Top.
        while old_top < old_end && new_top < new_end {
            let Some(old_child) = ours(self, old[old_top]) else {
                break;
            };
            let widget = &new_widgets[new_top];
            if !self.can_update_element(old_child, widget) {
                break;
            }
            previous = self.update_child(Some(parent), Some(old_child), Some(widget), previous);
            new_top += 1;
            old_top += 1;
        }

        // 2. Bottom scan.
        while old_top < old_end && new_top < new_end {
            let Some(old_child) = ours(self, old[old_end - 1]) else {
                break;
            };
            if !self.can_update_element(old_child, &new_widgets[new_end - 1]) {
                break;
            }
            old_end -= 1;
            new_end -= 1;
        }

        // 3. Middle.
        let have_old = old_top < old_end;
        let mut keyed: HashMap<Key, ElementId> = HashMap::new();
        if have_old {
            while old_top < old_end {
                if let Some(old_child) = ours(self, old[old_top]) {
                    match self.elements.get(old_child).and_then(|n| n.widget.key().cloned()) {
                        Some(key) => {
                            // Equal keys among the old children (reported as
                            // an error last build): keep the last, drop the rest.
                            if let Some(displaced) = keyed.insert(key, old_child) {
                                self.deactivate_child(displaced);
                            }
                        }
                        None => self.deactivate_child(old_child),
                    }
                }
                old_top += 1;
            }
        }
        while new_top < new_end {
            let widget = &new_widgets[new_top];
            let mut old_child = None;
            if have_old
                && let Some(key) = widget.key()
                && let Some(&candidate) = keyed.get(key)
                && ours(self, candidate).is_some()
                && self.can_update_element(candidate, widget)
            {
                keyed.remove(key);
                old_child = Some(candidate);
            }
            previous = self.update_child(Some(parent), old_child, Some(widget), previous);
            new_top += 1;
        }

        // 4. Bottom.
        let (new_end, old_end) = (new_widgets.len(), old.len());
        while old_top < old_end && new_top < new_end {
            let old_child = ours(self, old[old_top]);
            previous = self.update_child(Some(parent), old_child, Some(&new_widgets[new_top]), previous);
            new_top += 1;
            old_top += 1;
        }

        // 5. Leftovers.
        for old_child in keyed.into_values() {
            if ours(self, old_child).is_some() {
                self.deactivate_child(old_child);
            }
        }
    }

    /// Updates the children of a render-object element. A single child goes
    /// through `update_child`, like Flutter's
    /// `SingleChildRenderObjectElement`; a list goes through the keyed diff,
    /// like `MultiChildRenderObjectElement`.
    fn update_render_children(&mut self, element: ElementId, children: Children<'_>) {
        if matches!(children, Children::Many(_)) || self.elements.child_count(element) > 1 {
            self.update_children(element, children.as_slice());
            return;
        }
        let child = self.elements.first_child(element);
        let new = match children {
            Children::One(widget) => Some(widget),
            Children::None | Children::Many(_) => None,
        };
        self.update_child(Some(element), child, new, None);
    }

    fn can_update_element(&self, element: ElementId, widget: &Widget) -> bool {
        self.elements
            .get(element)
            .is_some_and(|n| Widget::can_update(&n.widget, widget))
    }

    fn check_duplicate_keys(&mut self, widgets: &[Widget]) {
        if widgets.iter().filter(|w| w.key().is_some()).count() < 2 {
            return;
        }
        let mut seen = HashSet::new();
        for key in widgets.iter().filter_map(Widget::key) {
            if !seen.insert(key) {
                self.record(BuildError::DuplicateKey(key.clone()));
                return;
            }
        }
    }

    /// Flutter's `inflateWidget`: reuse the element registered for the
    /// widget's global key if possible, otherwise create and mount a new
    /// element.
    fn inflate(
        &mut self,
        parent: Option<ElementId>,
        widget: &Widget,
        slot: Option<ElementId>,
    ) -> Option<ElementId> {
        let mut register = true;
        if let Some(key) = widget.key().and_then(Key::as_global) {
            match self.retake_inactive(key, widget, parent) {
                Retake::Found(element) => {
                    self.activate_with_parent(element, parent, slot);
                    return self.update_child(parent, Some(element), Some(widget), slot);
                }
                Retake::Duplicate => {
                    self.record(BuildError::DuplicateGlobalKey(key));
                    register = false;
                }
                Retake::None => {}
            }
        }
        self.mount(parent, widget, slot, register)
    }

    /// Flutter's `_retakeInactiveElement`: finds the element registered for
    /// `key` and takes it out of wherever it is, ready to be put under
    /// `parent`.
    fn retake_inactive(&mut self, key: GlobalKey, widget: &Widget, parent: Option<ElementId>) -> Retake {
        let Some(&element) = self.global_keys.get(&key) else {
            return Retake::None;
        };
        let Some(node) = self.elements.get(element) else {
            self.global_keys.remove(&key);
            return Retake::None;
        };
        let active = node.is_active();
        if self.claimed.get(&key).is_some_and(|&e| e == element) {
            // Already placed in this build.
            return Retake::Duplicate;
        }
        if !Widget::can_update(&node.widget, widget) {
            // As in Flutter, a new element is inflated and takes over the
            // registration. If the old one stays in the tree this build, the
            // claim check in `mount` reports the duplicate.
            return Retake::None;
        }
        if let Some(parent) = parent
            && self.elements.is_ancestor_or_self(element, parent)
        {
            return Retake::Duplicate;
        }
        if self.elements.parent(element).is_some() || active {
            self.deactivate_child(element);
        }
        self.inactive.retain(|&e| e != element);
        Retake::Found(element)
    }

    /// Flutter's `_activateWithParent`: attaches an inactive element under
    /// `parent` after `slot`, activates its subtree and re-attaches its
    /// render object.
    fn activate_with_parent(
        &mut self,
        element: ElementId,
        parent: Option<ElementId>,
        slot: Option<ElementId>,
    ) {
        if let Some(parent) = parent
            && let Err(e) = self.elements.insert_child_after(parent, element, slot)
        {
            self.record(BuildError::ElementTree(e));
            return;
        }
        let subtree: Vec<ElementId> = self.elements.descendants(element).collect();
        // Pre-order, so each parent's depth is final before its children.
        for &e in &subtree {
            let depth = self
                .elements
                .parent(e)
                .and_then(|p| self.elements.get(p))
                .map_or(0, |n| n.depth + 1);
            if let Some(node) = self.elements.get_mut(e) {
                node.depth = depth;
            }
        }
        // Pre-order: parents get their inherited map before their children.
        for e in subtree {
            self.activate(e);
        }
        self.place_render(element);
    }

    /// Flutter's `Element.activate` (and the `StatefulElement` override).
    fn activate(&mut self, element: ElementId) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        let had_dependencies = !node.dependencies.is_empty() || node.had_unsatisfied_dependencies;
        node.lifecycle = Lifecycle::Active;
        node.dependencies.clear();
        node.had_unsatisfied_dependencies = false;
        let dirty = node.dirty;
        let stateful = if let ElementKind::Stateful { state, .. } = &mut node.kind {
            if let Some(state) = state.as_mut() {
                state.activate();
            }
            true
        } else {
            false
        };
        self.update_inheritance(element);
        if dirty {
            self.schedule_build(element);
        }
        if had_dependencies {
            self.did_change_dependencies(element);
        }
        if stateful {
            // The state may have released resources in deactivate.
            self.mark_needs_build(element);
        }
    }

    /// Flutter's `deactivateChild`: detaches `child` from its parent and its
    /// render object from the render tree, deactivates the subtree and
    /// queues it for unmounting at the end of the build.
    fn deactivate_child(&mut self, child: ElementId) {
        if let Some(render) = self.render_object_of(child)
            && let Err(e) = self.render.detach(render)
        {
            self.record(BuildError::RenderTree(e));
        }
        if let Err(e) = self.elements.detach(child) {
            self.record(BuildError::ElementTree(e));
            return;
        }
        let active = self.elements.get(child).is_some_and(ElementNode::is_active);
        if active {
            let subtree: Vec<ElementId> = self.elements.descendants(child).collect();
            for e in subtree {
                self.deactivate(e);
            }
        }
        if !self.inactive.contains(&child) {
            self.inactive.push(child);
        }
    }

    /// Flutter's `Element.deactivate`.
    fn deactivate(&mut self, element: ElementId) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        if let ElementKind::Stateful {
            state: Some(state), ..
        } = &mut node.kind
        {
            state.deactivate();
        }
        node.lifecycle = Lifecycle::Inactive;
        node.inherited = None;
        let dependencies: Vec<ElementId> = node.dependencies.iter().copied().collect();
        for dependency in dependencies {
            if let Some(node) = self.elements.get_mut(dependency)
                && let ElementKind::Inherited { dependents } = &mut node.kind
            {
                dependents.remove(&element);
            }
        }
    }

    /// Unmounts `element`'s children, then `element`: unregisters its global
    /// key, disposes its state and removes its render object. Flutter's
    /// `_InactiveElements._unmount`.
    fn unmount(&mut self, element: ElementId) {
        let children: Vec<ElementId> = self.elements.children(element).collect();
        for child in children {
            self.unmount(child);
        }
        let node = match self.elements.remove(element) {
            Ok(node) => node,
            Err(e) => {
                self.record(BuildError::ElementTree(e));
                return;
            }
        };
        if let Some(key) = node.widget.key().and_then(Key::as_global)
            && self.global_keys.get(&key) == Some(&element)
        {
            self.global_keys.remove(&key);
        }
        if self.root == Some(element) {
            self.root = None;
        }
        self.tickers.remove(&element);
        self.input_element_unmounted(element);
        self.focus_element_unmounted(element);
        self.scroll_element_unmounted(element);
        self.semantics_handlers.remove(&element);
        self.text_element_unmounted(element);
        match node.kind {
            ElementKind::Stateful {
                state: Some(mut state),
                ..
            } => state.dispose(),
            ElementKind::Render { render } if self.render.contains(render) => {
                if let Err(e) = self.render.remove_subtree(render) {
                    self.record(BuildError::RenderTree(e));
                }
            }
            _ => {}
        }
    }

    /// Creates an element for `widget` under `parent` after `slot` and
    /// mounts it: Flutter's `createElement` + `mount` + first build.
    fn mount(
        &mut self,
        parent: Option<ElementId>,
        widget: &Widget,
        slot: Option<ElementId>,
        register: bool,
    ) -> Option<ElementId> {
        let kind = match widget.erased() {
            Erased::Stateless(_) => ElementKind::Stateless,
            Erased::Stateful(stateful) => ElementKind::Stateful {
                state: Some(stateful.create_state()),
                did_change_dependencies: false,
            },
            Erased::Inherited(_) => ElementKind::Inherited {
                dependents: HashSet::new(),
            },
            Erased::Render(_) => ElementKind::Render {
                render: RenderId::default(),
            },
            Erased::ParentData(_) => ElementKind::ParentData,
        };
        let depth = parent
            .and_then(|p| self.elements.get(p))
            .map_or(0, |n| n.depth + 1);
        let element = self
            .elements
            .insert(ElementNode::new(widget.clone(), kind, depth));
        if let Some(parent) = parent
            && let Err(e) = self.elements.insert_child_after(parent, element, slot)
        {
            self.record(BuildError::ElementTree(e));
            let _ = self.elements.remove(element);
            return None;
        }
        if register
            && self.claim(widget, element)
            && let Some(key) = widget.key().and_then(Key::as_global)
        {
            self.global_keys.insert(key, element);
        }
        self.update_inheritance(element);

        match widget.erased() {
            Erased::Stateful(_) => {
                if let Some(node) = self.elements.get_mut(element)
                    && let ElementKind::Stateful { state, .. } = &mut node.kind
                    && let Some(mut taken) = state.take()
                {
                    let mut cx = BuildCx::new(self, element);
                    taken.init_state(widget.as_any(), &mut cx);
                    taken.did_change_dependencies(&mut cx);
                    self.put_state(element, taken);
                }
                self.rebuild(element, false);
            }
            Erased::Render(render) => {
                let object = render.create_render_object(&mut BuildCx::new(self, element));
                let id = self.render.insert_boxed(object);
                if let Some(node) = self.elements.get_mut(element) {
                    node.kind = ElementKind::Render { render: id };
                    node.dirty = false;
                }
                self.place_render(element);
                self.update_render_children(element, render.children());
            }
            Erased::Stateless(_) | Erased::Inherited(_) | Erased::ParentData(_) => {
                self.rebuild(element, false);
            }
        }
        Some(element)
    }

    // -----------------------------------------------------------------------
    // Inherited widgets.

    /// Sets the inherited map of `element` from its parent, extended with
    /// itself if it is an inherited element. Flutter's `_updateInheritance`.
    fn update_inheritance(&mut self, element: ElementId) {
        let parent_map = self
            .elements
            .parent(element)
            .and_then(|p| self.elements.get(p))
            .and_then(|n| n.inherited.clone());
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        node.inherited = if matches!(node.kind, ElementKind::Inherited { .. }) {
            let mut map: InheritedMap = parent_map.map(|m| (*m).clone()).unwrap_or_default();
            map.insert(node.widget.widget_type_id(), element);
            Some(Rc::new(map))
        } else {
            parent_map
        };
    }

    pub(crate) fn inherited_ancestor(&self, element: ElementId, type_id: TypeId) -> Option<ElementId> {
        let node = self.elements.get(element)?;
        node.inherited.as_ref()?.get(&type_id).copied()
    }

    pub(crate) fn inherited_widget<T: InheritedWidget>(&self, element: ElementId) -> Option<Rc<T>> {
        inherited_of::<T>(&self.elements.get(element)?.widget)
    }

    // -----------------------------------------------------------------------
    // Render tree wiring.

    /// The first render-object element at or below `element`, following the
    /// single child of component elements.
    fn top_render_element(&self, element: ElementId) -> Option<ElementId> {
        let mut current = element;
        loop {
            let node = self.elements.get(current)?;
            if matches!(node.kind, ElementKind::Render { .. }) {
                return Some(current);
            }
            current = self.elements.first_child(current)?;
        }
    }

    /// Where the render object of render-object element `top` belongs: the
    /// render object of the nearest render-object ancestor (`None` for the
    /// root), and the render object of the nearest previous sibling subtree
    /// to insert after.
    fn render_position(&self, top: ElementId) -> (Option<RenderId>, Option<RenderId>) {
        let mut current = top;
        loop {
            let Some(parent) = self.elements.parent(current) else {
                return (None, None);
            };
            if let Some(render) = self.elements.get(parent).and_then(|n| n.kind.render_id()) {
                let mut sibling = self.elements.prev_sibling(current);
                while let Some(s) = sibling {
                    if let Some(after) = self.render_object_of(s) {
                        return (Some(render), Some(after));
                    }
                    sibling = self.elements.prev_sibling(s);
                }
                return (Some(render), None);
            }
            current = parent;
        }
    }

    /// Puts the render object of the subtree at `element` where its element
    /// position says it belongs (Flutter's `attachRenderObject` and
    /// `moveRenderObjectChild`), then applies parent data.
    fn place_render(&mut self, element: ElementId) {
        let Some(top) = self.top_render_element(element) else {
            return;
        };
        let Some(id) = self.render_object_of(top) else {
            return;
        };
        let (parent, after) = self.render_position(top);
        let current_parent = self.render.parent(id);
        let result = match parent {
            None => match current_parent {
                Some(_) => self.render.detach(id).and_then(|_| self.render.set_root(id)),
                None => self.render.set_root(id),
            },
            Some(parent) if current_parent == Some(parent) => self.render.move_child_after(id, after),
            Some(parent) => {
                let detached = match current_parent {
                    Some(_) => self.render.detach(id).map(|_| ()),
                    None => Ok(()),
                };
                detached.and_then(|()| self.render.insert_child_after(parent, id, after))
            }
        };
        if let Err(e) = result {
            self.record(BuildError::RenderTree(e));
        }
        self.apply_parent_data(top);
    }

    /// Applies the nearest parent data widget between render-object element
    /// `top` and its render-object ancestor, or clears the parent data when
    /// there is none.
    fn apply_parent_data(&mut self, top: ElementId) {
        let Some(id) = self.render_object_of(top) else {
            return;
        };
        let mut found = Vec::new();
        let mut current = self.elements.parent(top);
        while let Some(e) = current {
            let Some(node) = self.elements.get(e) else {
                break;
            };
            match node.kind {
                ElementKind::Render { .. } => break,
                ElementKind::ParentData => found.push(e),
                _ => {}
            }
            current = self.elements.parent(e);
        }
        let Some(&nearest) = found.first() else {
            self.render.clear_parent_data(id);
            return;
        };
        if found.len() > 1 {
            self.record(BuildError::MultipleParentData(top));
        }
        let Some(widget) = self.elements.get(nearest).map(|n| n.widget.clone()) else {
            return;
        };
        if let Erased::ParentData(parent_data) = widget.erased() {
            parent_data.apply(&mut self.render, id);
        }
    }
}

/// The outcome of looking for an element to reuse for a global key.
enum Retake {
    Found(ElementId),
    Duplicate,
    None,
}
