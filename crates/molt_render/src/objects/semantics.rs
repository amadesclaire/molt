//! Render objects that only annotate the semantics tree:
//! [`RenderSemanticsAnnotations`], [`RenderMergeSemantics`],
//! [`RenderExcludeSemantics`], [`RenderBlockSemantics`] and
//! [`RenderIndexedSemantics`], ported from Flutter's `proxy_box.dart`.
//!
//! All of them are pass-through boxes in layout, paint and hit testing
//! (Flutter's `RenderProxyBox`). They differ only in what they say to
//! [`RenderTree::build_semantics`](crate::RenderTree::build_semantics).
//! Their fields change semantics only, so change them with
//! [`RenderTree::update_semantics_only`](crate::RenderTree::update_semantics_only).

use molt_core::{BoxConstraints, Size};
use molt_semantics::{SemanticsConfiguration, SemanticsProperties};

use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;

/// Adds semantics annotations to its subtree, like Flutter's
/// `RenderSemanticsAnnotations` (behind the `Semantics` widget).
///
/// `properties` are applied with [`SemanticsProperties::apply_to`]. The
/// shape fields are separate, as in Flutter: `container` gives the object
/// its own node, `explicit_child_nodes` keeps descendants from merging into
/// it, `exclude_semantics` drops the semantics of every descendant (Flutter's
/// `Semantics(excludeSemantics: true)`), and `blocks_user_actions` stops the
/// subtree from offering actions other than focus changes. The `container`
/// and `explicit_child_nodes` of `properties` are honored too (either one
/// set is enough).
///
/// Actions in `properties.actions` are dispatched to this object: the widget
/// layer maps the dispatch back with
/// [`RenderTree::semantics_action_target`](crate::RenderTree::semantics_action_target).
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct RenderSemanticsAnnotations {
    /// The annotations.
    pub properties: SemanticsProperties,
    /// Whether this object gets its own semantics node.
    pub container: bool,
    /// Whether descendants with semantics get their own nodes instead of
    /// merging into this one.
    pub explicit_child_nodes: bool,
    /// Whether the semantics of descendants are dropped.
    pub exclude_semantics: bool,
    /// Whether this subtree's actions are blocked.
    pub blocks_user_actions: bool,
}

impl RenderSemanticsAnnotations {
    /// Annotations with `properties` and every shape flag off.
    pub fn new(properties: SemanticsProperties) -> Self {
        Self {
            properties,
            ..Self::default()
        }
    }

    /// Returns this object with `container` set.
    pub fn with_container(mut self, container: bool) -> Self {
        self.container = container;
        self
    }

    /// Returns this object with `explicit_child_nodes` set.
    pub fn with_explicit_child_nodes(mut self, explicit_child_nodes: bool) -> Self {
        self.explicit_child_nodes = explicit_child_nodes;
        self
    }

    /// Returns this object with `exclude_semantics` set.
    pub fn with_exclude_semantics(mut self, exclude_semantics: bool) -> Self {
        self.exclude_semantics = exclude_semantics;
        self
    }

    /// Returns this object with `blocks_user_actions` set.
    pub fn with_blocks_user_actions(mut self, blocks_user_actions: bool) -> Self {
        self.blocks_user_actions = blocks_user_actions;
        self
    }
}

impl RenderObject for RenderSemanticsAnnotations {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_semantic_boundary = self.container;
        config.explicit_child_nodes = self.explicit_child_nodes;
        config.is_blocking_user_actions = self.blocks_user_actions;
        self.properties.apply_to(config);
    }

    fn excludes_semantics_of_descendants(&self) -> bool {
        self.exclude_semantics
    }
}

/// Presents its whole subtree as one semantics node, like Flutter's
/// `RenderMergeSemantics` (behind `MergeSemantics`).
///
/// The labels of the descendants are joined and their flags and actions
/// combined; the descendant nodes still exist, marked as merged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderMergeSemantics;

impl RenderMergeSemantics {
    /// Creates a merging box.
    pub const fn new() -> Self {
        Self
    }
}

impl RenderObject for RenderMergeSemantics {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_semantic_boundary = true;
        config.is_merging_semantics_of_descendants = true;
    }
}

/// Drops the semantics of its subtree while `excluding`, like Flutter's
/// `RenderExcludeSemantics` (behind `ExcludeSemantics`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderExcludeSemantics {
    /// Whether the subtree's semantics are dropped.
    pub excluding: bool,
}

impl RenderExcludeSemantics {
    /// Creates an excluding box.
    pub const fn new(excluding: bool) -> Self {
        Self { excluding }
    }
}

impl Default for RenderExcludeSemantics {
    /// Excluding, as Flutter's `ExcludeSemantics` defaults.
    fn default() -> Self {
        Self::new(true)
    }
}

impl RenderObject for RenderExcludeSemantics {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn excludes_semantics_of_descendants(&self) -> bool {
        self.excluding
    }
}

/// While `blocking`, drops the semantics of everything painted before it
/// up to the nearest semantics boundary above, like Flutter's
/// `RenderBlockSemantics` (behind `BlockSemantics`, used by modal barriers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderBlockSemantics {
    /// Whether earlier siblings' semantics are dropped.
    pub blocking: bool,
}

impl RenderBlockSemantics {
    /// Creates a blocking box.
    pub const fn new(blocking: bool) -> Self {
        Self { blocking }
    }
}

impl Default for RenderBlockSemantics {
    /// Blocking, as Flutter's `BlockSemantics` defaults.
    fn default() -> Self {
        Self::new(true)
    }
}

impl RenderObject for RenderBlockSemantics {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_blocking_semantics_of_previously_painted_nodes = self.blocking;
    }
}

/// Marks its subtree as the child at `index` of a scrollable list, like
/// Flutter's `RenderIndexedSemantics` (behind `IndexedSemantics`).
///
/// It makes the subtree its own semantics node. Flutter also stores the
/// index in the configuration (`indexInParent`) so the scrollable can
/// report its first visible child (`scrollIndex`).
/// [`SemanticsConfiguration`] has no such field yet, so here the index is
/// only kept on the object, for the widget layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderIndexedSemantics {
    /// The child's index in its list.
    pub index: usize,
}

impl RenderIndexedSemantics {
    /// Creates an indexed box.
    pub const fn new(index: usize) -> Self {
        Self { index }
    }
}

impl RenderObject for RenderIndexedSemantics {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.is_semantic_boundary = true;
    }
}
