//! The render tree: an arena of render objects plus their layout state.
//!
//! Every mutation delegates to [`molt_core::tree::Tree`], which validates
//! before it changes anything. A refused call returns the [`TreeError`] and
//! leaves both the links and the layout state exactly as they were.
//!
//! # Relayout boundaries
//!
//! Each laid-out node records its relayout boundary: itself when it is a
//! boundary, otherwise the boundary of its parent. The recorded value is kept
//! accurate three ways:
//!
//! - Whenever a node's parent changes (attach, detach, reparent), the node's
//!   own record is cleared, and so are the records of descendants that
//!   inherited it. Descendants that are boundaries themselves keep theirs,
//!   since their status does not depend on anything above them.
//! - When a node is laid out again and its boundary differs from the one
//!   recorded, the same clearing runs on its descendants before
//!   `perform_layout`, as Flutter's `_cleanChildRelayoutBoundary` does.
//! - When layout is skipped because the node is clean and its constraints
//!   are unchanged, but its boundary changed, the new boundary is pushed down
//!   to the clean descendants that inherited the old one, as Flutter's
//!   `_propagateRelayoutBoundary` does.
//!
//! [`RenderTree::mark_needs_layout`] walks up parent links, marking every
//! node it passes, and stops at the first node that is its own boundary. A
//! node with no recorded boundary is passed through to its parent, so a
//! cleared record can never stop the walk early.
//!
//! # Paint invalidation
//!
//! Every node has a `needs_paint` flag, and a node that owns a cached display
//! list (a repaint boundary, or the node [`RenderTree::flush_paint`] was
//! called on) keeps it next to the flag. A cache is valid only while its node
//! is clean.
//!
//! [`RenderTree::mark_needs_paint`] marks the node and *every* ancestor up to
//! the top, not just up to the nearest repaint boundary. The nearest boundary
//! has to re-record, and each boundary above it embeds the old list by `Arc`,
//! so each of them has to re-record too. Re-recording an ancestor is cheap:
//! clean boundaries below it are embedded again by `Arc` without calling
//! their `paint`. Only the non-boundary nodes on the way are painted again.
//!
//! Layout marks paint as well: [`RenderTree::mark_needs_layout`] marks paint,
//! and so does every node right before it runs `perform_layout`, which
//! covers size and child offset changes. Tree mutations, `update` and
//! `set_parent_data` all go through `mark_needs_layout`.

use std::any::Any;
use std::sync::Arc;

use molt_core::tree::{Tree, TreeError};
use molt_core::{BoxConstraints, Offset, Size};
use molt_paint::DisplayList;

use crate::intrinsics::IntrinsicCache;
use crate::layout::LayoutError;
use crate::object::RenderObject;
use crate::services::Services;
use crate::sliver::{SliverConstraints, SliverGeometry};

slotmap::new_key_type! {
    /// Handle to a node of a [`RenderTree`].
    ///
    /// Ids are generational. Once a node is removed its id stays dead even if
    /// the slot is reused, and every accessor reports it as missing.
    pub struct RenderId;
}

/// A node taken out by [`RenderTree::remove_subtree`]: its now dead id and
/// its object.
pub type RemovedNode = (RenderId, Box<dyn RenderObject>);

/// Storage for one render object and its layout state.
#[derive(Debug)]
pub(crate) struct RenderNode {
    /// `None` only while this node is running layout.
    pub(crate) object: Option<Box<dyn RenderObject>>,
    /// Size from the last layout.
    pub(crate) size: Size,
    /// Position in the parent's coordinates, written by the parent.
    pub(crate) offset: Offset,
    /// Constraints of the last box layout. `None` for a node last laid out
    /// as a sliver.
    pub(crate) constraints: Option<BoxConstraints>,
    /// Constraints of the last sliver layout. `None` for a node last laid
    /// out as a box.
    pub(crate) sliver_constraints: Option<SliverConstraints>,
    /// Geometry from the last sliver layout.
    pub(crate) sliver_geometry: SliverGeometry,
    /// Whether the node must run `perform_layout` before its size is valid.
    pub(crate) needs_layout: bool,
    /// The nearest relayout boundary at or above this node, as of its last layout.
    pub(crate) relayout_boundary: Option<RenderId>,
    /// What the parent stores about this child slot. Cleared when the node
    /// leaves its parent.
    pub(crate) parent_data: Option<Box<dyn Any>>,
    /// Whether the node's paint output may have changed since it was last
    /// painted. Starts true.
    pub(crate) needs_paint: bool,
    /// The display list this node recorded with its origin at (0, 0), kept
    /// for repaint boundaries and for the node `flush_paint` was called on.
    /// Only valid while `needs_paint` is false.
    pub(crate) paint_cache: Option<Arc<DisplayList>>,
    /// Intrinsic sizes and dry layouts computed for this node. Cleared when
    /// it is marked as needing layout.
    pub(crate) intrinsic_cache: IntrinsicCache,
}

impl RenderNode {
    fn new(object: Box<dyn RenderObject>) -> Self {
        Self {
            object: Some(object),
            size: Size::ZERO,
            offset: Offset::ZERO,
            constraints: None,
            sliver_constraints: None,
            sliver_geometry: SliverGeometry::ZERO,
            needs_layout: true,
            relayout_boundary: None,
            parent_data: None,
            needs_paint: true,
            paint_cache: None,
            intrinsic_cache: Vec::new(),
        }
    }

    /// Whether the node has been laid out at least once, with either
    /// protocol.
    pub(crate) fn has_layout(&self) -> bool {
        self.constraints.is_some() || self.sliver_constraints.is_some()
    }
}

/// What a change made with [`RenderTree::update_with`] invalidates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dirty {
    /// Nothing visible changed. Nothing is marked.
    #[default]
    None,
    /// Only how the node looks changed, like a color. Marks paint.
    Paint,
    /// The node's layout may have changed. Marks layout and paint.
    Layout,
}

/// An arena-backed forest of render objects.
///
/// Like [`Tree`], this is a forest: any number of nodes may be detached.
/// One of them may be marked as the [root](Self::root), which is only
/// bookkeeping for the layer above. Layout works on any detached node.
#[derive(Debug, Default)]
pub struct RenderTree {
    pub(crate) tree: Tree<RenderId, RenderNode>,
    root: Option<RenderId>,
    /// Relayout boundaries waiting for [`flush_layout`](Self::flush_layout).
    /// May hold stale or already clean entries, which the flush skips.
    pub(crate) dirty: Vec<RenderId>,
    /// First error of the layout pass in progress.
    pub(crate) error: Option<LayoutError>,
    /// Typed values shared by all nodes, such as the font collection. Empty
    /// while an intrinsic pass holds them.
    pub(crate) services: Services,
    /// Whether the semantics last built by
    /// [`flush_semantics`](Self::flush_semantics) are still up to date.
    /// Starts false, so the first flush builds.
    pub(crate) semantics_clean: bool,
    /// Maps the root's coordinates to the platform's for semantics.
    pub(crate) semantics_transform: molt_core::Affine,
    /// Why the last semantics flush that walked the tree failed.
    pub(crate) semantics_error: Option<crate::semantics::SemanticsError>,
}

impl RenderTree {
    /// Creates an empty render tree.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of live nodes, attached or not.
    pub fn len(&self) -> usize {
        self.tree.len()
    }

    /// Whether the tree holds no nodes.
    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }

    /// Stores `value` as the service of type `T`, such as the font
    /// collection, and returns the previous one of that type.
    ///
    /// Services are things render objects need that do not belong to one
    /// node. Objects reach them through their context, for example
    /// [`LayoutCtx::service_mut`](crate::LayoutCtx::service_mut). Inserting
    /// one marks nothing: call [`mark_needs_layout`](Self::mark_needs_layout)
    /// on the nodes that depend on it if its change matters.
    pub fn insert_service<T: Any>(&mut self, value: T) -> Option<T> {
        self.services.insert(value)
    }

    /// The service of type `T`, if one is stored.
    pub fn service<T: Any>(&self) -> Option<&T> {
        self.services.get()
    }

    /// The service of type `T`, mutably, if one is stored.
    pub fn service_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.services.get_mut()
    }

    /// Removes the service of type `T` and returns it.
    pub fn remove_service<T: Any>(&mut self) -> Option<T> {
        self.services.remove()
    }

    /// Adds a detached node holding `object`. It starts out needing layout.
    pub fn insert(&mut self, object: impl RenderObject) -> RenderId {
        self.insert_boxed(Box::new(object))
    }

    /// Adds a detached node holding an already boxed object.
    pub fn insert_boxed(&mut self, object: Box<dyn RenderObject>) -> RenderId {
        self.tree.insert(RenderNode::new(object))
    }

    /// Whether `id` refers to a live node.
    pub fn contains(&self, id: RenderId) -> bool {
        self.tree.contains(id)
    }

    /// The parent of `id`, if it is attached.
    pub fn parent(&self, id: RenderId) -> Option<RenderId> {
        self.tree.parent(id)
    }

    /// The first child of `id`.
    pub fn first_child(&self, id: RenderId) -> Option<RenderId> {
        self.tree.first_child(id)
    }

    /// The last child of `id`.
    pub fn last_child(&self, id: RenderId) -> Option<RenderId> {
        self.tree.last_child(id)
    }

    /// The sibling after `id`.
    pub fn next_sibling(&self, id: RenderId) -> Option<RenderId> {
        self.tree.next_sibling(id)
    }

    /// The sibling before `id`.
    pub fn prev_sibling(&self, id: RenderId) -> Option<RenderId> {
        self.tree.prev_sibling(id)
    }

    /// The children of `id` in order. Empty for a stale id.
    pub fn children(
        &self,
        id: RenderId,
    ) -> impl DoubleEndedIterator<Item = RenderId> + ExactSizeIterator + '_ {
        self.tree.children(id)
    }

    /// How many children `id` has. Zero for a stale id.
    pub fn child_count(&self, id: RenderId) -> usize {
        self.tree.child_count(id)
    }

    /// The size from the last layout of `id`.
    ///
    /// `None` for a stale id or a node that has never been laid out. A node
    /// that needs layout again still reports its previous size. For a sliver
    /// this is the physical size of the region it paints: its paint extent
    /// along the main axis by its cross axis extent.
    pub fn size(&self, id: RenderId) -> Option<Size> {
        let node = self.tree.get(id)?;
        node.has_layout().then_some(node.size)
    }

    /// The position of `id` in its parent's coordinates, as last set by the
    /// parent. `None` for a stale id.
    pub fn offset(&self, id: RenderId) -> Option<Offset> {
        self.tree.get(id).map(|n| n.offset)
    }

    /// The constraints of the last box layout of `id`. `None` for a sliver.
    pub fn constraints(&self, id: RenderId) -> Option<BoxConstraints> {
        self.tree.get(id)?.constraints
    }

    /// The constraints of the last sliver layout of `id`. `None` for a
    /// stale id, a node never laid out, or a box.
    pub fn sliver_constraints(&self, id: RenderId) -> Option<SliverConstraints> {
        self.tree.get(id)?.sliver_constraints
    }

    /// The geometry from the last sliver layout of `id`. `None` for a stale
    /// id, a node never laid out, or a box.
    pub fn sliver_geometry(&self, id: RenderId) -> Option<SliverGeometry> {
        let node = self.tree.get(id)?;
        node.sliver_constraints.map(|_| node.sliver_geometry)
    }

    /// Whether `id` must be laid out before its size is valid. False for a
    /// stale id.
    pub fn needs_layout(&self, id: RenderId) -> bool {
        self.tree.get(id).is_some_and(|n| n.needs_layout)
    }

    /// The relayout boundary recorded for `id` at its last layout.
    ///
    /// `None` for a stale id, a node never laid out, or a node whose record
    /// was cleared because it or an ancestor moved.
    pub fn relayout_boundary(&self, id: RenderId) -> Option<RenderId> {
        self.tree.get(id)?.relayout_boundary
    }

    /// Whether `id` was its own relayout boundary at its last layout.
    pub fn is_relayout_boundary(&self, id: RenderId) -> bool {
        self.relayout_boundary(id) == Some(id)
    }

    /// The object at `id`, if it is a `T`.
    ///
    /// `None` for a stale id, a type mismatch, or a node that is mid-layout.
    pub fn object<T: RenderObject>(&self, id: RenderId) -> Option<&T> {
        let object: &dyn RenderObject = self.tree.get(id)?.object.as_deref()?;
        (object as &dyn Any).downcast_ref::<T>()
    }

    /// Runs `f` on the object at `id` if it is a `T`, then marks the node as
    /// needing layout and paint, as a Flutter property setter does.
    ///
    /// Returns false, without calling `f` or marking anything, for a stale id
    /// or a type mismatch.
    pub fn update<T: RenderObject>(&mut self, id: RenderId, f: impl FnOnce(&mut T)) -> bool {
        if !self.modify(id, f) {
            return false;
        }
        self.mark_needs_layout(id);
        true
    }

    /// Like [`update`](Self::update), but only marks the node as needing
    /// paint. For properties that change how a node looks but not its
    /// layout, such as a color.
    ///
    /// Returns false, without calling `f` or marking anything, for a stale id
    /// or a type mismatch.
    pub fn update_paint_only<T: RenderObject>(&mut self, id: RenderId, f: impl FnOnce(&mut T)) -> bool {
        if !self.modify(id, f) {
            return false;
        }
        self.mark_needs_paint(id);
        true
    }

    /// Runs `f` on the object at `id` if it is a `T`, then marks only what
    /// `f` says changed: nothing, paint, or layout and paint.
    ///
    /// Use it when a change may or may not matter, for example a setter that
    /// compares the old and new value:
    ///
    /// ```text
    /// tree.update_with::<RenderViewport>(id, |v| {
    ///     if v.offset == pixels { Dirty::None } else { v.offset = pixels; Dirty::Layout }
    /// });
    /// ```
    ///
    /// Returns false, without calling `f` or marking anything, for a stale id
    /// or a type mismatch.
    pub fn update_with<T: RenderObject>(&mut self, id: RenderId, f: impl FnOnce(&mut T) -> Dirty) -> bool {
        let Some(dirty) = self.modify_with(id, f) else {
            return false;
        };
        match dirty {
            Dirty::None => {}
            Dirty::Paint => self.mark_needs_paint(id),
            Dirty::Layout => self.mark_needs_layout(id),
        }
        true
    }

    /// Runs `f` on the object at `id` if it is a `T`. Drops the node's cached
    /// display list if `f` changed whether it is a repaint boundary. The
    /// caller marks paint, which reaches the parent boundary too.
    fn modify<T: RenderObject>(&mut self, id: RenderId, f: impl FnOnce(&mut T)) -> bool {
        self.modify_with(id, f).is_some()
    }

    /// [`modify`](Self::modify), returning what `f` returns.
    fn modify_with<T: RenderObject, R>(&mut self, id: RenderId, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let node = self.tree.get_mut(id)?;
        let object = node.object.as_deref_mut()?;
        let object = (object as &mut dyn Any).downcast_mut::<T>()?;
        let was_boundary = object.is_repaint_boundary();
        let result = f(object);
        if object.is_repaint_boundary() != was_boundary {
            node.paint_cache = None;
        }
        Some(result)
    }

    /// Whether `id` must be painted again before its paint output is up to
    /// date. False for a stale id.
    pub fn needs_paint(&self, id: RenderId) -> bool {
        self.tree.get(id).is_some_and(|n| n.needs_paint)
    }

    /// Marks `id` and every ancestor as needing paint, and the semantics as
    /// needing an update (see [`flush_semantics`](Self::flush_semantics)).
    /// A stale id is ignored.
    ///
    /// This invalidates the cached display list of the nearest repaint
    /// boundary, and also of every boundary above it: each of those embeds
    /// the list below it by `Arc`, so when the nearest boundary re-records,
    /// they must re-record too. That is cheap, because clean repaint
    /// boundaries elsewhere keep their lists and
    /// [`flush_paint`](Self::flush_paint) embeds them again without calling
    /// their `paint`. Only the non-boundary nodes on the way up are painted
    /// again.
    pub fn mark_needs_paint(&mut self, id: RenderId) {
        if self.tree.contains(id) {
            // Whatever changes paint may change semantics too.
            self.semantics_clean = false;
        }
        let mut current = id;
        loop {
            let parent = self.tree.parent(current);
            let Some(node) = self.tree.get_mut(current) else {
                return;
            };
            // A node mid-layout that is already dirty was marked, with all of
            // its ancestors, right before its `perform_layout` started, and
            // nothing clears paint flags during layout. So the rest of the
            // walk would change nothing.
            if node.needs_paint && node.object.is_none() {
                return;
            }
            node.needs_paint = true;
            match parent {
                Some(p) => current = p,
                None => return,
            }
        }
    }

    /// Stores `data` as the parent data of `child` and marks its parent, if
    /// any, as needing layout and paint. Replaces any earlier data, of any
    /// type. Returns false for a stale id.
    ///
    /// Parent data belongs to the child's slot in its parent: it is cleared
    /// when the child leaves its parent, through [`detach`](Self::detach) or
    /// a [`reparent`](Self::reparent) to another parent. Reordering among
    /// the same siblings keeps it. Data set on a detached node is kept when
    /// the node is attached.
    pub fn set_parent_data<T: Any>(&mut self, child: RenderId, data: T) -> bool {
        let Some(node) = self.tree.get_mut(child) else {
            return false;
        };
        node.parent_data = Some(Box::new(data));
        if let Some(parent) = self.tree.parent(child) {
            self.mark_needs_layout(parent);
        }
        true
    }

    /// The parent data of `child`, if it is a `T`. `None` for a stale id, no
    /// data, or a type mismatch.
    pub fn parent_data<T: Any>(&self, child: RenderId) -> Option<&T> {
        self.tree.get(child)?.parent_data.as_deref()?.downcast_ref::<T>()
    }

    /// Runs `f` on the parent data of `child` in place if it is a `T`, and
    /// marks the parent as needing layout and paint when `f` changed it (by
    /// `PartialEq`). Returns false, without calling `f`, for a stale id, no
    /// data, or another type.
    ///
    /// Unlike [`set_parent_data`](Self::set_parent_data) this keeps the
    /// fields `f` does not touch, such as
    /// [`SliverMultiBoxParentData::layout_offset`](crate::SliverMultiBoxParentData::layout_offset)
    /// when only `keep_alive` changes.
    pub fn update_parent_data<T: Any + PartialEq + Clone>(
        &mut self,
        child: RenderId,
        f: impl FnOnce(&mut T),
    ) -> bool {
        let Some(data) = self
            .tree
            .get_mut(child)
            .and_then(|n| n.parent_data.as_deref_mut())
            .and_then(|d| d.downcast_mut::<T>())
        else {
            return false;
        };
        let before = data.clone();
        f(data);
        let changed = *data != before;
        if changed && let Some(parent) = self.tree.parent(child) {
            self.mark_needs_layout(parent);
        }
        true
    }

    /// Removes the parent data of `child`. If there was any and the child is
    /// attached, marks the parent as needing layout and paint.
    pub fn clear_parent_data(&mut self, child: RenderId) {
        let had_data = self
            .tree
            .get_mut(child)
            .and_then(|n| n.parent_data.take())
            .is_some();
        if had_data && let Some(parent) = self.tree.parent(child) {
            self.mark_needs_layout(parent);
        }
    }

    /// Marks `id` as the root of the tree.
    ///
    /// The root is bookkeeping for the layer above. It is cleared when the
    /// node is removed or attached under another node.
    ///
    /// # Errors
    ///
    /// - [`TreeError::MissingNode`] if `id` is stale.
    /// - [`TreeError::AlreadyAttached`] if `id` has a parent.
    pub fn set_root(&mut self, id: RenderId) -> Result<(), TreeError> {
        if !self.tree.contains(id) {
            return Err(TreeError::MissingNode);
        }
        if self.tree.parent(id).is_some() {
            return Err(TreeError::AlreadyAttached);
        }
        if self.root != Some(id) {
            self.semantics_clean = false;
        }
        self.root = Some(id);
        Ok(())
    }

    /// The root set with [`set_root`](Self::set_root), if it is still live
    /// and detached.
    pub fn root(&self) -> Option<RenderId> {
        self.root.filter(|&r| self.tree.contains(r))
    }

    /// Attaches the detached node `child` as the last child of `parent`, and
    /// marks `parent` as needing layout.
    ///
    /// # Errors
    ///
    /// Same as [`Tree::append_child`]: [`TreeError::MissingNode`],
    /// [`TreeError::AlreadyAttached`] or [`TreeError::WouldCycle`].
    pub fn append_child(&mut self, parent: RenderId, child: RenderId) -> Result<(), TreeError> {
        self.tree.append_child(parent, child)?;
        self.adopted(parent, child);
        Ok(())
    }

    /// Attaches the detached node `child` to `parent` right after `after`,
    /// or first when `after` is `None`, and marks `parent` as needing layout.
    ///
    /// # Errors
    ///
    /// Same as [`Tree::insert_child_after`].
    pub fn insert_child_after(
        &mut self,
        parent: RenderId,
        child: RenderId,
        after: Option<RenderId>,
    ) -> Result<(), TreeError> {
        self.tree.insert_child_after(parent, child, after)?;
        self.adopted(parent, child);
        Ok(())
    }

    /// Detaches `child` from its parent, keeping its subtree, and marks the
    /// former parent as needing layout. Returns the former parent.
    ///
    /// The subtree keeps its cached sizes, so re-attaching it where it gets
    /// the same constraints does not lay it out again.
    ///
    /// # Errors
    ///
    /// [`TreeError::MissingNode`] if `child` is stale.
    pub fn detach(&mut self, child: RenderId) -> Result<Option<RenderId>, TreeError> {
        let old = self.tree.detach(child)?;
        if let Some(old) = old {
            self.drop_parent_data(child);
            self.parent_changed(child);
            self.mark_needs_layout(old);
        }
        Ok(old)
    }

    /// Moves `child`, with its subtree, to the end of `new_parent`'s children.
    /// Marks the old parent, if any, and the new parent as needing layout.
    ///
    /// The child's parent data is cleared if it had a different parent
    /// before. Moving it to the end of its own parent keeps it.
    ///
    /// # Errors
    ///
    /// Same as [`Tree::reparent`]: [`TreeError::MissingNode`] or
    /// [`TreeError::WouldCycle`].
    pub fn reparent(&mut self, child: RenderId, new_parent: RenderId) -> Result<(), TreeError> {
        let old = self.tree.parent(child);
        self.tree.reparent(child, new_parent)?;
        if let Some(old) = old {
            if old != new_parent {
                self.drop_parent_data(child);
            }
            self.mark_needs_layout(old);
        }
        self.adopted(new_parent, child);
        Ok(())
    }

    /// Moves `child` to sit right after its sibling `after`, or first when
    /// `after` is `None`. Marks the parent as needing layout if the order
    /// changed.
    ///
    /// # Errors
    ///
    /// Same as [`Tree::move_child_after`]: [`TreeError::MissingNode`] or
    /// [`TreeError::NotAChild`].
    pub fn move_child_after(&mut self, child: RenderId, after: Option<RenderId>) -> Result<(), TreeError> {
        let unchanged = self.tree.prev_sibling(child) == after;
        self.tree.move_child_after(child, after)?;
        if !unchanged && let Some(parent) = self.tree.parent(child) {
            self.mark_needs_layout(parent);
        }
        Ok(())
    }

    /// Removes `id` and everything below it, and marks its former parent as
    /// needing layout.
    ///
    /// Returns the removed ids with their objects, in depth-first pre-order.
    /// The removed ids are purged from the dirty list, and the root is
    /// cleared if it was removed.
    ///
    /// # Errors
    ///
    /// [`TreeError::MissingNode`] if `id` is stale.
    pub fn remove_subtree(&mut self, id: RenderId) -> Result<Vec<RemovedNode>, TreeError> {
        let parent = self.tree.parent(id);
        let removed = self.tree.remove_subtree(id)?;
        let tree = &self.tree;
        self.dirty.retain(|&d| tree.contains(d));
        if self.root.is_some_and(|r| !self.tree.contains(r)) {
            self.root = None;
            self.semantics_clean = false;
        }
        if let Some(parent) = parent {
            self.mark_needs_layout(parent);
        }
        Ok(removed
            .into_iter()
            .filter_map(|(k, node)| node.object.map(|o| (k, o)))
            .collect())
    }

    /// Marks `id` as needing layout, along with every ancestor up to its
    /// nearest relayout boundary, and queues that boundary for
    /// [`flush_layout`](Self::flush_layout).
    ///
    /// If the walk reaches a detached node that is not a boundary (because
    /// it was never laid out, or it moved since), nothing is queued and the
    /// subtree waits for the next [`layout`](Self::layout) call. A stale id
    /// is ignored.
    ///
    /// Clears the cached intrinsic sizes and dry layouts of every node it
    /// marks. A boundary that had cached ones does not stop the walk, since
    /// its parent may have used them; the walk goes on to the parent's
    /// boundary, which is queued instead.
    ///
    /// Also marks `id` as needing paint (see
    /// [`mark_needs_paint`](Self::mark_needs_paint)), and with it the
    /// semantics, so painting before the
    /// next layout reports [`PaintError::NeedsLayout`](crate::PaintError::NeedsLayout)
    /// instead of returning a stale cached list.
    pub fn mark_needs_layout(&mut self, id: RenderId) {
        self.mark_needs_paint(id);
        let mut current = id;
        loop {
            let parent = self.tree.parent(current);
            let Some(node) = self.tree.get_mut(current) else {
                return;
            };
            let was_dirty = node.needs_layout;
            node.needs_layout = true;
            let had_intrinsics = !node.intrinsic_cache.is_empty();
            node.intrinsic_cache.clear();
            if node.relayout_boundary == Some(current) {
                // A parent may have read this node's intrinsic sizes, and
                // then depends on them even across a boundary, as in
                // Flutter's `markNeedsLayout`. Its parent's layout lays
                // this node out again, so it is not queued itself.
                if had_intrinsics && let Some(p) = parent {
                    current = p;
                    continue;
                }
                // A dirty boundary is always queued already, so the `contains`
                // scan only runs as a safety net when re-marking one.
                if !was_dirty || !self.dirty.contains(&current) {
                    self.dirty.push(current);
                }
                return;
            }
            match parent {
                Some(p) => current = p,
                None => return,
            }
        }
    }

    /// Bookkeeping after `child` was attached under `parent`.
    fn adopted(&mut self, parent: RenderId, child: RenderId) {
        if self.root == Some(child) {
            self.root = None;
        }
        self.parent_changed(child);
        self.mark_needs_layout(parent);
    }

    /// Drops the parent data of `id`, which belonged to its old parent slot.
    fn drop_parent_data(&mut self, id: RenderId) {
        if let Some(node) = self.tree.get_mut(id) {
            node.parent_data = None;
        }
    }

    /// Forgets layout state that depended on `id`'s old parent: its offset
    /// and its relayout boundary record, plus the records its descendants
    /// inherited from it.
    fn parent_changed(&mut self, id: RenderId) {
        if let Some(node) = self.tree.get_mut(id) {
            node.offset = Offset::ZERO;
            node.relayout_boundary = None;
        }
        self.clean_descendant_boundaries(id);
    }

    /// Clears the relayout boundary record of every descendant of `id` that
    /// is not its own boundary. Descendants of a boundary are left alone,
    /// since their record points at that boundary, which is unaffected.
    /// Iterative, so it is safe on arbitrarily deep trees.
    pub(crate) fn clean_descendant_boundaries(&mut self, id: RenderId) {
        let mut stack: Vec<RenderId> = self.tree.children(id).collect();
        while let Some(current) = stack.pop() {
            let Some(node) = self.tree.get_mut(current) else {
                continue;
            };
            if node.relayout_boundary == Some(current) {
                continue;
            }
            node.relayout_boundary = None;
            stack.extend(self.tree.children(current));
        }
    }

    /// Pushes `id`'s relayout boundary down to the clean descendants that
    /// inherited the old one. Stops at descendants that are their own
    /// boundary or have never been laid out. Iterative.
    pub(crate) fn propagate_boundary(&mut self, id: RenderId) {
        let mut stack: Vec<RenderId> = self.tree.children(id).collect();
        while let Some(current) = stack.pop() {
            let inherited = self
                .tree
                .parent(current)
                .and_then(|p| self.tree.get(p))
                .and_then(|p| p.relayout_boundary);
            let Some(node) = self.tree.get_mut(current) else {
                continue;
            };
            if node.relayout_boundary == Some(current) || !node.has_layout() {
                continue;
            }
            if node.relayout_boundary != inherited {
                node.relayout_boundary = inherited;
                stack.extend(self.tree.children(current));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Column, Fixed, Wrapper, assert_consistent, counter};
    use crate::{RenderConstrainedBox, RenderPadding};
    use molt_core::EdgeInsets;

    fn leaf(tree: &mut RenderTree) -> RenderId {
        tree.insert(Fixed::new(Size::new(10.0, 10.0), counter()))
    }

    #[test]
    fn insert_starts_detached_and_dirty() {
        let mut t = RenderTree::new();
        assert!(t.is_empty());
        let a = leaf(&mut t);
        assert_eq!(t.len(), 1);
        assert!(t.contains(a));
        assert!(t.needs_layout(a));
        assert_eq!(t.size(a), None);
        assert_eq!(t.offset(a), Some(Offset::ZERO));
        assert_eq!(t.constraints(a), None);
        assert_eq!(t.relayout_boundary(a), None);
        assert!(!t.is_relayout_boundary(a));
        assert_eq!(t.parent(a), None);
        assert!(t.dirty.is_empty());
    }

    #[test]
    fn insert_boxed_works_like_insert() {
        let mut t = RenderTree::new();
        let boxed: Box<dyn RenderObject> = Box::new(RenderPadding::new(EdgeInsets::all(3.0)));
        let a = t.insert_boxed(boxed);
        assert_eq!(
            t.object::<RenderPadding>(a).map(|p| p.padding),
            Some(EdgeInsets::all(3.0))
        );
    }

    #[test]
    fn navigation_mirrors_core_tree() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let a = leaf(&mut t);
        let b = leaf(&mut t);
        let c = leaf(&mut t);
        t.append_child(root, a).unwrap();
        t.append_child(root, c).unwrap();
        t.insert_child_after(root, b, Some(a)).unwrap();
        assert_eq!(t.children(root).collect::<Vec<_>>(), [a, b, c]);
        assert_eq!(t.children(root).rev().collect::<Vec<_>>(), [c, b, a]);
        assert_eq!(t.child_count(root), 3);
        assert_eq!(t.first_child(root), Some(a));
        assert_eq!(t.last_child(root), Some(c));
        assert_eq!(t.next_sibling(a), Some(b));
        assert_eq!(t.prev_sibling(c), Some(b));
        assert_eq!(t.parent(b), Some(root));
        assert_consistent(&t);
    }

    #[test]
    fn typed_object_access() {
        let mut t = RenderTree::new();
        let p = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
        assert!(t.object::<RenderPadding>(p).is_some());
        assert!(t.object::<RenderConstrainedBox>(p).is_none());

        t.layout(p, BoxConstraints::loose(Size::new(10.0, 10.0))).unwrap();
        assert!(!t.needs_layout(p));
        assert!(!t.update::<RenderConstrainedBox>(p, |_| panic!("wrong type must not run")));
        assert!(!t.needs_layout(p), "a refused update must not mark");
        assert!(t.update::<RenderPadding>(p, |obj| obj.padding = EdgeInsets::all(2.0)));
        assert!(t.needs_layout(p));
        assert_eq!(
            t.object::<RenderPadding>(p).map(|o| o.padding),
            Some(EdgeInsets::all(2.0))
        );
    }

    #[test]
    fn root_bookkeeping() {
        let mut t = RenderTree::new();
        let a = leaf(&mut t);
        let b = leaf(&mut t);
        assert_eq!(t.root(), None);
        t.set_root(a).unwrap();
        assert_eq!(t.root(), Some(a));
        t.append_child(a, b).unwrap();
        assert_eq!(t.set_root(b), Err(TreeError::AlreadyAttached));
        assert_eq!(t.root(), Some(a));

        // Attaching the root under another node clears it.
        let c = t.insert(Column::new(counter()));
        t.append_child(c, a).unwrap();
        assert_eq!(t.root(), None);

        t.set_root(c).unwrap();
        t.remove_subtree(c).unwrap();
        assert_eq!(t.root(), None);
        assert_eq!(t.set_root(c), Err(TreeError::MissingNode));
    }

    #[test]
    fn mutations_mark_old_and_new_parents() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let p1 = t.insert(Column::new(counter()));
        let p2 = t.insert(Column::new(counter()));
        let a = leaf(&mut t);
        let b = leaf(&mut t);
        t.append_child(root, p1).unwrap();
        t.append_child(root, p2).unwrap();
        t.append_child(p1, a).unwrap();
        t.append_child(p1, b).unwrap();
        t.layout(root, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        let all = [root, p1, p2, a, b];
        assert!(all.iter().all(|&n| !t.needs_layout(n)));

        t.reparent(a, p2).unwrap();
        assert!(t.needs_layout(p1) && t.needs_layout(p2) && t.needs_layout(root));
        assert!(!t.needs_layout(a), "a moved node keeps its cached layout");
        assert_eq!(t.relayout_boundary(a), None);
        t.flush_layout().unwrap();
        assert!(all.iter().all(|&n| !t.needs_layout(n)));

        t.move_child_after(b, None).unwrap(); // b is already first: no change
        assert!(!t.needs_layout(p1));

        let c = t.insert(Fixed::new(Size::ZERO, counter()));
        t.append_child(p2, c).unwrap();
        t.flush_layout().unwrap();
        t.move_child_after(c, None).unwrap();
        assert!(t.needs_layout(p2) && t.needs_layout(root));
        assert!(!t.needs_layout(p1));
        t.flush_layout().unwrap();

        assert_eq!(t.detach(b), Ok(Some(p1)));
        assert!(t.needs_layout(p1));
        assert_eq!(t.detach(b), Ok(None), "detaching a detached node is a no-op");
        t.flush_layout().unwrap();
        assert_consistent(&t);
    }

    #[test]
    fn refused_mutations_leave_everything_untouched() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let a = t.insert(Column::new(counter()));
        let b = leaf(&mut t);
        let other = t.insert(Column::new(counter()));
        t.append_child(root, a).unwrap();
        t.append_child(a, b).unwrap();
        t.layout(root, BoxConstraints::loose(Size::new(50.0, 50.0)))
            .unwrap();
        t.layout(other, BoxConstraints::loose(Size::new(50.0, 50.0)))
            .unwrap();
        let snapshot = |t: &RenderTree| {
            [root, a, b, other].map(|n| {
                (
                    t.needs_layout(n),
                    t.relayout_boundary(n),
                    t.size(n),
                    t.offset(n),
                    t.parent(n),
                )
            })
        };
        let before = snapshot(&t);

        assert_eq!(t.append_child(b, root), Err(TreeError::WouldCycle));
        assert_eq!(t.append_child(a, a), Err(TreeError::AlreadyAttached));
        assert_eq!(t.append_child(other, other), Err(TreeError::WouldCycle));
        assert_eq!(t.reparent(root, b), Err(TreeError::WouldCycle));
        assert_eq!(t.reparent(a, a), Err(TreeError::WouldCycle));
        assert_eq!(t.append_child(other, b), Err(TreeError::AlreadyAttached));
        assert_eq!(
            t.insert_child_after(other, a, None),
            Err(TreeError::AlreadyAttached)
        );
        assert_eq!(
            t.insert_child_after(root, other, Some(b)),
            Err(TreeError::NotAChild)
        );
        assert_eq!(t.move_child_after(b, Some(a)), Err(TreeError::NotAChild));
        assert_eq!(t.move_child_after(root, None), Err(TreeError::NotAChild));

        assert_eq!(snapshot(&t), before);
        assert!(t.dirty.is_empty());
        assert_consistent(&t);
    }

    #[test]
    fn remove_subtree_leaves_nothing_behind() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let keep = leaf(&mut t);
        // `sub` lays out its child with tight constraints, so `inner` is a boundary.
        let sub = t.insert(Wrapper::tight(Size::new(5.0, 5.0), counter()));
        let inner = t.insert(Wrapper::loosen(counter()));
        let deep = leaf(&mut t);
        t.append_child(root, keep).unwrap();
        t.append_child(root, sub).unwrap();
        t.append_child(sub, inner).unwrap();
        t.append_child(inner, deep).unwrap();
        t.layout(root, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        assert!(t.is_relayout_boundary(inner));

        // Queue `inner` on the dirty list, then remove it before flushing.
        t.mark_needs_layout(deep);
        assert_eq!(t.dirty, [inner]);
        let removed = t.remove_subtree(sub).unwrap();
        assert_eq!(
            removed.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            [sub, inner, deep]
        );
        assert_eq!(t.len(), 2);
        assert!(t.dirty.iter().all(|&d| t.contains(d)));
        assert!(!t.dirty.contains(&inner));
        assert_eq!(t.children(root).collect::<Vec<_>>(), [keep]);
        assert!(t.needs_layout(root));
        t.flush_layout().unwrap();
        assert!(!t.needs_layout(root));
        assert_consistent(&t);
    }

    #[test]
    fn detached_queued_boundary_is_skipped_by_flush() {
        let mut t = RenderTree::new();
        let (pc, bc, lc) = (counter(), counter(), counter());
        let parent = t.insert(Wrapper::tight(Size::new(20.0, 20.0), pc.clone()));
        let boundary = t.insert(Wrapper::loosen(bc.clone()));
        let deep = t.insert(Fixed::new(Size::new(5.0, 5.0), lc.clone()));
        t.append_child(parent, boundary).unwrap();
        t.append_child(boundary, deep).unwrap();
        t.layout(parent, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        assert!(t.is_relayout_boundary(boundary));

        t.mark_needs_layout(deep);
        assert_eq!(t.dirty, [boundary]);
        t.detach(boundary).unwrap();
        assert!(!t.is_relayout_boundary(boundary));
        assert_eq!(t.relayout_boundary(deep), None);
        t.flush_layout().unwrap();
        // The old parent ran again; the detached subtree waits.
        assert_eq!((pc.get(), bc.get(), lc.get()), (2, 1, 1));
        assert!(t.needs_layout(boundary) && t.needs_layout(deep));
        assert!(t.dirty.is_empty());
        assert_eq!(
            t.layout(boundary, BoxConstraints::loose(Size::new(9.0, 9.0))),
            Ok(Size::new(5.0, 5.0))
        );
        assert_eq!((bc.get(), lc.get()), (2, 2));
        assert_consistent(&t);
    }

    #[test]
    fn stale_ids_never_panic() {
        let mut t = RenderTree::new();
        let live = t.insert(Column::new(counter()));
        let dead = leaf(&mut t);
        t.remove_subtree(dead).unwrap();
        // Reuse the slot to make sure the generation check holds.
        let reused = leaf(&mut t);
        assert_ne!(reused, dead);

        assert!(!t.contains(dead));
        assert_eq!(t.parent(dead), None);
        assert_eq!(t.first_child(dead), None);
        assert_eq!(t.last_child(dead), None);
        assert_eq!(t.next_sibling(dead), None);
        assert_eq!(t.prev_sibling(dead), None);
        assert_eq!(t.children(dead).count(), 0);
        assert_eq!(t.child_count(dead), 0);
        assert_eq!(t.size(dead), None);
        assert_eq!(t.offset(dead), None);
        assert_eq!(t.constraints(dead), None);
        assert!(!t.needs_layout(dead));
        assert!(!t.is_relayout_boundary(dead));
        assert_eq!(t.relayout_boundary(dead), None);
        assert!(t.object::<Fixed>(dead).is_none());
        assert!(!t.update::<Fixed>(dead, |_| {}));
        t.mark_needs_layout(dead);
        assert!(t.dirty.is_empty());

        assert_eq!(t.append_child(live, dead), Err(TreeError::MissingNode));
        assert_eq!(t.append_child(dead, live), Err(TreeError::MissingNode));
        assert_eq!(
            t.insert_child_after(live, dead, None),
            Err(TreeError::MissingNode)
        );
        assert_eq!(t.detach(dead), Err(TreeError::MissingNode));
        assert_eq!(t.reparent(dead, live), Err(TreeError::MissingNode));
        assert_eq!(t.reparent(live, dead), Err(TreeError::MissingNode));
        assert_eq!(t.move_child_after(dead, None), Err(TreeError::MissingNode));
        assert!(t.remove_subtree(dead).is_err());
        assert_eq!(t.set_root(dead), Err(TreeError::MissingNode));
        assert_eq!(
            t.layout(dead, BoxConstraints::UNBOUNDED),
            Err(LayoutError::MissingNode(dead))
        );
        assert_eq!(t.flush_layout(), Ok(()));
        assert_eq!(t.len(), 2);
        assert_consistent(&t);
    }

    // ---- parent data ----

    #[test]
    fn parent_data_set_get_and_types() {
        let mut t = RenderTree::new();
        let p = t.insert(Column::new(counter()));
        let c = leaf(&mut t);
        t.append_child(p, c).unwrap();
        assert_eq!(t.parent_data::<f64>(c), None);
        assert!(t.set_parent_data(c, 2.5_f64));
        assert_eq!(t.parent_data::<f64>(c), Some(&2.5));
        assert_eq!(t.parent_data::<i32>(c), None, "a type mismatch reads as nothing");
        assert_eq!(t.parent_data::<f64>(p), None, "the parent has its own slot");
        // Replacing with another type.
        assert!(t.set_parent_data(c, "flex"));
        assert_eq!(t.parent_data::<f64>(c), None);
        assert_eq!(t.parent_data::<&str>(c), Some(&"flex"));
        t.clear_parent_data(c);
        assert_eq!(t.parent_data::<&str>(c), None);

        // Stale ids.
        let dead = leaf(&mut t);
        t.remove_subtree(dead).unwrap();
        assert!(!t.set_parent_data(dead, 1_u8));
        assert_eq!(t.parent_data::<u8>(dead), None);
        t.clear_parent_data(dead);
    }

    #[test]
    fn parent_data_marks_the_parent() {
        let mut t = RenderTree::new();
        let root = t.insert(Column::new(counter()));
        let p = t.insert(Column::new(counter()));
        let c = leaf(&mut t);
        t.append_child(root, p).unwrap();
        t.append_child(p, c).unwrap();
        t.layout(root, BoxConstraints::loose(Size::new(50.0, 50.0)))
            .unwrap();
        t.flush_paint(root).unwrap();

        assert!(t.set_parent_data(c, 1_u32));
        assert!(t.needs_layout(p) && t.needs_paint(p) && t.needs_layout(root));
        assert!(!t.needs_layout(c), "the child itself is not marked");
        t.flush_layout().unwrap();
        t.flush_paint(root).unwrap();

        t.clear_parent_data(c);
        assert!(t.needs_layout(p) && t.needs_paint(p));
        t.flush_layout().unwrap();

        // Setting it on a detached node marks nothing and does not fail.
        let lone = leaf(&mut t);
        t.layout(lone, BoxConstraints::UNBOUNDED).unwrap();
        assert!(t.set_parent_data(lone, 7_i8));
        assert!(!t.needs_layout(lone));
        assert!(t.dirty.is_empty());
    }

    #[test]
    fn parent_data_follows_the_slot() {
        let mut t = RenderTree::new();
        let p1 = t.insert(Column::new(counter()));
        let p2 = t.insert(Column::new(counter()));
        let a = leaf(&mut t);
        let b = leaf(&mut t);
        t.append_child(p1, a).unwrap();
        t.append_child(p1, b).unwrap();
        t.set_parent_data(a, 1_i32);
        t.set_parent_data(b, 2_i32);

        // Reordering among the same siblings keeps it.
        t.move_child_after(a, Some(b)).unwrap();
        assert_eq!(t.parent_data::<i32>(a), Some(&1));
        t.reparent(b, p1).unwrap(); // to the end of the same parent
        assert_eq!(t.children(p1).collect::<Vec<_>>(), [a, b]);
        assert_eq!(t.parent_data::<i32>(b), Some(&2));

        // Moving to another parent clears it.
        t.reparent(a, p2).unwrap();
        assert_eq!(t.parent_data::<i32>(a), None);
        assert_eq!(t.parent_data::<i32>(b), Some(&2), "siblings keep theirs");

        // So does detaching.
        assert_eq!(t.detach(b), Ok(Some(p1)));
        assert_eq!(t.parent_data::<i32>(b), None);

        // Data set while detached survives the attach.
        t.set_parent_data(b, 3_i32);
        t.append_child(p2, b).unwrap();
        assert_eq!(t.parent_data::<i32>(b), Some(&3));
        let c = leaf(&mut t);
        t.set_parent_data(c, 4_i32);
        t.insert_child_after(p2, c, None).unwrap();
        assert_eq!(t.parent_data::<i32>(c), Some(&4));

        // A refused move changes nothing.
        assert_eq!(t.reparent(p2, b), Err(TreeError::WouldCycle));
        assert_eq!(t.parent_data::<i32>(b), Some(&3));
        assert_consistent(&t);
    }

    #[test]
    fn layout_reads_parent_data() {
        /// A column that leaves a gap above each child, read from its parent
        /// data as an `f64`.
        #[derive(Debug)]
        struct Gapped {
            foreign: Option<RenderId>,
        }
        impl RenderObject for Gapped {
            fn perform_layout(
                &mut self,
                ctx: &mut crate::LayoutCtx<'_>,
                constraints: BoxConstraints,
            ) -> Size {
                if let Some(f) = self.foreign {
                    assert_eq!(
                        ctx.child_parent_data::<f64>(f),
                        None,
                        "foreign ids read as nothing"
                    );
                }
                let mut y = 0.0;
                for child in ctx.children() {
                    y += ctx.child_parent_data::<f64>(child).copied().unwrap_or(0.0);
                    ctx.position_child(child, Offset::new(0.0, y));
                    y += ctx.layout_child(child, constraints.loosen()).height;
                }
                constraints.constrain(Size::new(10.0, y))
            }
        }
        let mut t = RenderTree::new();
        let other = t.insert(Column::new(counter()));
        let foreign = leaf(&mut t);
        t.append_child(other, foreign).unwrap();
        t.set_parent_data(foreign, 99.0_f64);
        let g = t.insert(Gapped {
            foreign: Some(foreign),
        });
        let a = leaf(&mut t);
        let b = leaf(&mut t);
        t.append_child(g, a).unwrap();
        t.append_child(g, b).unwrap();
        let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
        assert_eq!(t.layout(g, loose), Ok(Size::new(10.0, 20.0)));
        t.set_parent_data(b, 5.0_f64);
        t.flush_layout().unwrap();
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 15.0)));
        assert_eq!(t.size(g), Some(Size::new(10.0, 25.0)));
        t.set_parent_data(b, "not a gap");
        t.flush_layout().unwrap();
        assert_eq!(t.offset(b), Some(Offset::new(0.0, 10.0)));
    }
}
