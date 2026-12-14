//! Semantics: [`RenderTree::build_semantics`], [`RenderTree::flush_semantics`]
//! and [`SemanticsCtx`].
//!
//! The render tree describes itself to `molt_semantics` the way Flutter's
//! `RenderObject` does in `flushSemantics`, but as plain data: one
//! [`SemanticsElement`] per render object, streamed in paint order into a
//! [`SemanticsTreeBuilder`]. Each element carries
//!
//! - the key [`RenderTree::semantics_key`] (the [`RenderId`]'s ffi value),
//!   which keeps platform node ids stable from frame to frame;
//! - the object's bounds, `Rect::from_origin_size(Offset::ZERO, size)`;
//! - the transform to its parent:
//!   [`RenderObject::semantics_child_transform`] of the parent, which is
//!   the child offset for most objects and the paint transform for
//!   transforming ones. The root gets the tree's
//!   [`semantics_transform`](RenderTree::semantics_transform);
//! - the clips of [`RenderObject::paint_clip`] and
//!   [`RenderObject::semantics_clip`];
//! - the configuration of [`RenderObject::describe_semantics_configuration`];
//! - [`RenderObject::excludes_semantics_of_descendants`].
//!
//! Children come from [`RenderObject::visit_children_for_semantics`].
//! The walk keeps its own stack, so it is not limited by the thread's stack
//! depth.
//!
//! # Dirty tracking
//!
//! Semantics cost nothing until [`flush_semantics`](RenderTree::flush_semantics)
//! is called. Every change that marks paint (and so every layout change,
//! tree mutation, `update`, `update_paint_only`, and `update_with` that
//! returns [`Dirty::Paint`](crate::Dirty::Paint) or
//! [`Dirty::Layout`](crate::Dirty::Layout)) also clears one flag on the
//! tree. Changes that only affect semantics go through
//! [`update_semantics_only`](RenderTree::update_semantics_only) or
//! [`mark_needs_semantics_update`](RenderTree::mark_needs_semantics_update).
//! A flush rebuilds the whole input when the flag is set and does nothing
//! otherwise. [`SemanticsOwner`] then diffs the result against the previous
//! frame, so the [`SemanticsUpdate`] holds only the nodes that changed.

use std::fmt;

use molt_core::{Affine, Offset, Rect, Size};
use molt_semantics::{
    ActionDispatch, SemanticsBuildError, SemanticsConfiguration, SemanticsElement, SemanticsInput,
    SemanticsOwner, SemanticsTreeBuilder, SemanticsUpdate, SourceKey,
};
use slotmap::{Key, KeyData};

use crate::object::RenderObject;
use crate::sliver::{SliverConstraints, SliverGeometry};
use crate::transform::TransformCtx;
use crate::tree::{RenderId, RenderTree};

/// Why [`RenderTree::build_semantics`] failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticsError {
    /// The id is stale.
    MissingNode(RenderId),
    /// A node the walk reached needs layout, so its geometry cannot be
    /// trusted.
    NeedsLayout(RenderId),
    /// The element stream was malformed. The walk always balances its
    /// pushes and pops, so this indicates a bug.
    Build(SemanticsBuildError),
}

impl fmt::Display for SemanticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingNode(id) => write!(f, "render node {id:?} does not exist"),
            Self::NeedsLayout(id) => write!(f, "render node {id:?} needs layout"),
            Self::Build(e) => write!(f, "semantics build failed: {e}"),
        }
    }
}

impl std::error::Error for SemanticsError {}

/// What a render object sees of the tree while it describes its semantics
/// children ([`RenderObject::visit_children_for_semantics`] and
/// [`RenderObject::semantics_child_transform`]).
///
/// Child methods return zero or `None` for ids that are not direct
/// children of this node.
#[derive(Clone, Copy, Debug)]
pub struct SemanticsCtx<'a> {
    tree: &'a RenderTree,
    id: RenderId,
}

impl<'a> SemanticsCtx<'a> {
    pub(crate) const fn new(tree: &'a RenderTree, id: RenderId) -> Self {
        Self { tree, id }
    }

    /// The id of the node being described.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The size of this node from its last layout.
    pub fn size(&self) -> Size {
        self.tree.tree.get(self.id).map_or(Size::ZERO, |n| n.size)
    }

    /// The first child.
    pub fn child(&self) -> Option<RenderId> {
        self.tree.first_child(self.id)
    }

    /// The children in order. Borrows the tree, not the context.
    pub fn children(&self) -> impl DoubleEndedIterator<Item = RenderId> + ExactSizeIterator + use<'a> {
        self.tree.children(self.id)
    }

    /// The size of `child` from its last layout. Zero if it is not a child.
    pub fn child_size(&self, child: RenderId) -> Size {
        if self.is_child(child) {
            self.tree.tree.get(child).map_or(Size::ZERO, |n| n.size)
        } else {
            Size::ZERO
        }
    }

    /// The position of `child` in this node's coordinates. Zero if it is not
    /// a child.
    pub fn child_offset(&self, child: RenderId) -> Offset {
        if self.is_child(child) {
            self.tree.tree.get(child).map_or(Offset::ZERO, |n| n.offset)
        } else {
            Offset::ZERO
        }
    }

    /// The parent data of `child`, if it is a `T` and `child` is a child.
    pub fn child_parent_data<T: std::any::Any>(&self, child: RenderId) -> Option<&'a T> {
        if !self.is_child(child) {
            return None;
        }
        self.tree.parent_data(child)
    }

    /// The constraints of this node's last sliver layout. `None` for a box.
    pub fn sliver_constraints(&self) -> Option<SliverConstraints> {
        self.tree.sliver_constraints(self.id)
    }

    /// The geometry of this node's last sliver layout. `None` for a box.
    pub fn sliver_geometry(&self) -> Option<SliverGeometry> {
        self.tree.sliver_geometry(self.id)
    }

    /// The geometry of the sliver `child` from its last layout. `None` if it
    /// is not a sliver or not a child.
    pub fn child_sliver_geometry(&self, child: RenderId) -> Option<SliverGeometry> {
        if self.is_child(child) {
            self.tree.sliver_geometry(child)
        } else {
            None
        }
    }

    /// The whole tree.
    pub fn tree(&self) -> &'a RenderTree {
        self.tree
    }

    /// The same view as a [`TransformCtx`], to call
    /// [`RenderObject::child_paint_transform`].
    pub fn transform_ctx(&self) -> TransformCtx<'a> {
        TransformCtx::new(self.tree, self.id)
    }

    fn is_child(&self, child: RenderId) -> bool {
        self.tree.parent(child) == Some(self.id)
    }
}

/// One step of the semantics walk.
enum Step {
    /// Push the element of this node, with this transform to its parent.
    Enter(RenderId, Affine),
    /// Pop the element opened last.
    Exit,
}

impl RenderTree {
    /// The [`SourceKey`] of `id` in semantics input: its slotmap ffi value.
    pub fn semantics_key(id: RenderId) -> SourceKey {
        id.data().as_ffi()
    }

    /// Describes the subtree at `root` for `molt_semantics`, like the
    /// render half of Flutter's `flushSemantics`.
    ///
    /// Pushes one [`SemanticsElement`] per render object reached through
    /// [`RenderObject::visit_children_for_semantics`], in paint order. The
    /// root's transform is `root_transform`, which maps `root`'s
    /// coordinates into the platform's (for example a device pixel ratio
    /// scale). Each element holds the node's
    /// [`semantics_key`](Self::semantics_key), its bounds at the origin, the
    /// transform to its parent from the parent's
    /// [`RenderObject::semantics_child_transform`] (`root_transform` for the
    /// root), the clips of [`RenderObject::paint_clip`] and
    /// [`RenderObject::semantics_clip`], its configuration, and
    /// [`RenderObject::excludes_semantics_of_descendants`].
    ///
    /// Reads only; it does not touch the dirty flag. Use
    /// [`flush_semantics`](Self::flush_semantics) for the per-frame path.
    ///
    /// # Errors
    ///
    /// [`SemanticsError::MissingNode`] for a stale `root`, and
    /// [`SemanticsError::NeedsLayout`] if any node reached needs layout or
    /// was never laid out.
    pub fn build_semantics(
        &self,
        root: RenderId,
        root_transform: Affine,
    ) -> Result<SemanticsInput, SemanticsError> {
        let mut builder = SemanticsTreeBuilder::new();
        let mut stack = vec![Step::Enter(root, root_transform)];
        let mut children: Vec<RenderId> = Vec::new();
        while let Some(step) = stack.pop() {
            let (id, transform) = match step {
                Step::Exit => {
                    builder.pop();
                    continue;
                }
                Step::Enter(id, transform) => (id, transform),
            };
            let node = self.tree.get(id).ok_or(SemanticsError::MissingNode(id))?;
            if node.needs_layout || !node.has_layout() {
                return Err(SemanticsError::NeedsLayout(id));
            }
            // The object is only out of its node during layout, which needs
            // the tree mutably, so this cannot fail here.
            let object: &dyn RenderObject = node.object.as_deref().ok_or(SemanticsError::MissingNode(id))?;
            let size = node.size;
            let mut config = SemanticsConfiguration::new();
            object.describe_semantics_configuration(&mut config);
            let exclude = object.excludes_semantics_of_descendants();
            builder.push(SemanticsElement {
                key: Self::semantics_key(id),
                rect: Rect::from_origin_size(Offset::ZERO, size),
                transform,
                paint_clip: object.paint_clip(size),
                semantics_clip: object.semantics_clip(size),
                config,
                exclude_descendants: exclude,
            });
            stack.push(Step::Exit);
            if exclude {
                continue;
            }
            let ctx = SemanticsCtx { tree: self, id };
            children.clear();
            object.visit_children_for_semantics(&ctx, &mut |child| children.push(child));
            for &child in children.iter().rev() {
                if self.tree.parent(child) == Some(id) {
                    stack.push(Step::Enter(child, object.semantics_child_transform(&ctx, child)));
                }
            }
        }
        builder.finish().map_err(SemanticsError::Build)
    }

    /// Brings `owner` up to date with the tree under [`root`](Self::root)
    /// and returns what changed, or `None` when nothing did.
    ///
    /// Rebuilds only when something was marked since the last successful
    /// flush (any change that marks paint, or
    /// [`mark_needs_semantics_update`](Self::mark_needs_semantics_update)
    /// and [`update_semantics_only`](Self::update_semantics_only)); otherwise
    /// returns `None`
    /// without walking the tree. A rebuild hands the input to
    /// [`SemanticsOwner::update`] and returns [`SemanticsOwner::flush`],
    /// or `None` if that is empty. Use the same owner for every flush of a
    /// tree.
    ///
    /// Also returns `None`, leaving the tree marked, when there is no root
    /// or [`build_semantics`](Self::build_semantics) fails (a node needs
    /// layout): lay out and flush again. The failure is kept in
    /// [`last_semantics_error`](Self::last_semantics_error) until the next
    /// flush that walks the tree.
    pub fn flush_semantics(&mut self, owner: &mut SemanticsOwner) -> Option<SemanticsUpdate> {
        if self.semantics_clean {
            return None;
        }
        let Some(root) = self.root() else {
            self.semantics_error = None;
            return None;
        };
        let input = match self.build_semantics(root, self.semantics_transform) {
            Ok(input) => input,
            Err(error) => {
                self.semantics_error = Some(error);
                return None;
            }
        };
        self.semantics_error = None;
        owner.update(&input);
        self.semantics_clean = true;
        let update = owner.flush();
        (!update.is_empty()).then_some(update)
    }

    /// Why the last [`flush_semantics`](Self::flush_semantics) that walked
    /// the tree could not build, or `None` if it built (or there was no
    /// root). A flush that finds nothing marked does not change it.
    pub fn last_semantics_error(&self) -> Option<SemanticsError> {
        self.semantics_error
    }

    /// How many children the sliver `id` contributes to its scrollable,
    /// when known: its [`RenderObject::semantic_child_count`]. `None` for a
    /// stale id or an object that does not know.
    pub fn semantic_child_count(&self, id: RenderId) -> Option<usize> {
        let object: &dyn RenderObject = self.tree.get(id)?.object.as_deref()?;
        object.semantic_child_count(&SemanticsCtx::new(self, id))
    }

    /// Whether the next [`flush_semantics`](Self::flush_semantics) will
    /// rebuild.
    pub fn needs_semantics_update(&self) -> bool {
        !self.semantics_clean
    }

    /// Marks the semantics as needing an update because something about
    /// `id` changed that only semantics read, like Flutter's
    /// `markNeedsSemanticsUpdate`. A stale id is ignored.
    pub fn mark_needs_semantics_update(&mut self, id: RenderId) {
        if self.tree.contains(id) {
            self.semantics_clean = false;
        }
    }

    /// Runs `f` on the object at `id` if it is a `T`, then marks only the
    /// semantics, for properties that change neither layout nor paint, such
    /// as a [`RenderSemanticsAnnotations`](crate::RenderSemanticsAnnotations)
    /// label.
    ///
    /// Returns false, without calling `f` or marking anything, for a stale id
    /// or a type mismatch.
    pub fn update_semantics_only<T: RenderObject>(&mut self, id: RenderId, f: impl FnOnce(&mut T)) -> bool {
        let ran = self
            .tree
            .get_mut(id)
            .and_then(|node| node.object.as_deref_mut())
            .and_then(|object| (object as &mut dyn std::any::Any).downcast_mut::<T>())
            .map(f)
            .is_some();
        if ran {
            self.semantics_clean = false;
        }
        ran
    }

    /// The transform from the root's coordinates to the platform's used by
    /// [`flush_semantics`](Self::flush_semantics). Identity by default.
    pub fn semantics_transform(&self) -> Affine {
        self.semantics_transform
    }

    /// Sets the transform from the root's coordinates to the platform's
    /// used by [`flush_semantics`](Self::flush_semantics), for example a
    /// device pixel ratio scale. Marks the semantics if it changed.
    pub fn set_semantics_transform(&mut self, transform: Affine) {
        if self.semantics_transform != transform {
            self.semantics_transform = transform;
            self.semantics_clean = false;
        }
    }

    /// The live render object that should handle an action the platform
    /// sent, as resolved by [`SemanticsOwner::perform_action`].
    ///
    /// `None` if that object has been removed since the semantics were
    /// built. The handlers themselves live in the widget layer.
    pub fn semantics_action_target(&self, dispatch: &ActionDispatch) -> Option<RenderId> {
        let id = RenderId::from(KeyData::from_ffi(dispatch.source));
        self.tree.contains(id).then_some(id)
    }
}
