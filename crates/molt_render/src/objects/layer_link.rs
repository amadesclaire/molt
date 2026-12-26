//! [`RenderLeaderLayer`] and [`RenderFollowerLayer`], Flutter's
//! `CompositedTransformTarget` and `CompositedTransformFollower`, without
//! compositing layers.
//!
//! Flutter links a `LeaderLayer` and `FollowerLayer` in the layer tree and
//! works out the follower's transform when the layers are composited. molt
//! has no layer tree, but it does not need one: paint and hit testing have
//! the whole laid-out tree, so the follower reads the leader's transform
//! straight from it with
//! [`RenderTree::transform_to_ancestor`](crate::RenderTree::transform_to_ancestor).
//!
//! - The leader registers itself under its [`LayerLink`] in the tree's
//!   [`LayerLinks`] service when it is laid out (the service is created on
//!   first use).
//! - The follower's [`child_paint_transform`](RenderObject::child_paint_transform)
//!   is `inverse(follower to global)` times `leader to global` times
//!   `translate(link offset)`. Paint, hit testing, semantics and
//!   [`RenderTree::global_rect`](crate::RenderTree::global_rect) all use it.
//!
//! There is no one-frame lag and paint order does not matter: everything
//! the follower reads was settled by layout, so a follower painted before
//! its leader is still in the right place. What remains is retained
//! painting: a follower inside a clean repaint boundary would keep its old
//! picture when only the leader moved. So
//! [`RenderTree::flush_paint`](crate::RenderTree::flush_paint) first
//! compares each registered follower's link transform with the one it was
//! last painted with and marks the changed ones as needing paint.

use std::collections::BTreeMap;

use molt_core::{Affine, Alignment, BoxConstraints, Offset, Size};

use crate::hit_test::HitTestCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::objects::proxy::proxy_layout;
use crate::objects::transform::paint_transformed;
use crate::paint::PaintCtx;
use crate::transform::TransformCtx;
use crate::tree::{RenderId, RenderTree};

/// How deep follower transforms may nest inside each other (a follower
/// whose leader sits inside another follower, and so on) before the
/// innermost is treated as unlinked. Only reached by cycles in practice.
pub const MAX_FOLLOWER_NESTING: u32 = 64;

thread_local! {
    /// The current nesting depth of [`RenderFollowerLayer::link_transform`].
    static NESTING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The key that connects a [`RenderLeaderLayer`] with its
/// [`RenderFollowerLayer`]s, Flutter's `LayerLink`. Any value unique among
/// the live leaders of one tree works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayerLink(pub u64);

/// The tree service that connects leaders and followers, stored with
/// [`RenderTree::insert_service`](crate::RenderTree::insert_service).
/// Leaders and followers add themselves when laid out, creating the service
/// if needed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerLinks {
    /// The leader that last registered each link.
    leaders: BTreeMap<LayerLink, RenderId>,
    /// Every follower that registered, with the link transform it was last
    /// painted with (`None`: not linked).
    followers: BTreeMap<RenderId, Option<Affine>>,
}

impl LayerLinks {
    /// An empty service.
    pub fn new() -> Self {
        Self::default()
    }

    /// The node that last registered as the leader of `link`. May be stale
    /// or no longer a leader of `link`; [`RenderTree::layer_link_leader`]
    /// checks.
    pub fn leader(&self, link: LayerLink) -> Option<RenderId> {
        self.leaders.get(&link).copied()
    }

    /// The registered followers.
    pub fn followers(&self) -> impl Iterator<Item = RenderId> + '_ {
        self.followers.keys().copied()
    }
}

impl RenderTree {
    /// The live [`RenderLeaderLayer`] of `link`, if one has been laid out
    /// and still has that link.
    pub fn layer_link_leader(&self, link: LayerLink) -> Option<RenderId> {
        let id = self.service::<LayerLinks>()?.leader(link)?;
        let leader = self.object::<RenderLeaderLayer>(id)?;
        (leader.link == link && self.size(id).is_some()).then_some(id)
    }

    /// Marks every registered follower whose link transform changed since
    /// it was last painted as needing paint, and forgets removed followers.
    /// Run by [`flush_paint`](Self::flush_paint).
    pub(crate) fn sync_layer_link_followers(&mut self) {
        let Some(links) = self.service::<LayerLinks>() else {
            return;
        };
        let followers: Vec<(RenderId, Option<Affine>)> =
            links.followers.iter().map(|(&k, &v)| (k, v)).collect();
        let mut updated = Vec::with_capacity(followers.len());
        let mut changed = Vec::new();
        for (id, last) in followers {
            let Some(follower) = self.object::<RenderFollowerLayer>(id) else {
                continue;
            };
            let now = follower.link_transform(self, id);
            if now != last {
                changed.push(id);
            }
            updated.push((id, now));
        }
        if let Some(links) = self.service_mut::<LayerLinks>() {
            links.followers = updated.into_iter().collect();
        }
        for id in changed {
            self.mark_needs_paint(id);
        }
    }
}

/// Registers in the [`LayerLinks`] service, creating it if needed.
fn with_links(ctx: &mut LayoutCtx<'_>, f: impl FnOnce(&mut LayerLinks)) {
    if ctx.service::<LayerLinks>().is_none() {
        ctx.insert_service(LayerLinks::new());
    }
    if let Some(links) = ctx.service_mut::<LayerLinks>() {
        f(links);
    }
}

/// Marks where followers of `link` attach, like Flutter's
/// `RenderLeaderLayer` (behind `CompositedTransformTarget`).
///
/// Otherwise a transparent pass-through: it sizes itself to its child (or
/// the smallest allowed size without one), paints and hit tests it
/// unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderLeaderLayer {
    /// The link followers use to find this leader.
    pub link: LayerLink,
}

impl RenderLeaderLayer {
    /// Creates a leader for `link`.
    pub const fn new(link: LayerLink) -> Self {
        Self { link }
    }
}

impl RenderObject for RenderLeaderLayer {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let id = ctx.id();
        let link = self.link;
        with_links(ctx, |links| {
            links.leaders.insert(link, id);
        });
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();
}

/// Paints and hit tests its child where the leader of `link` is, like
/// Flutter's `RenderFollowerLayer` (behind `CompositedTransformFollower`).
///
/// The follower lays its child out as a proxy and takes its size, but
/// paints the child with `follower_anchor` of the child placed on
/// `target_anchor` of the leader, moved by `offset` (in the leader's
/// coordinates, so a rotated leader rotates the offset too). Without a
/// live leader it paints the child at `offset` from itself if
/// `show_when_unlinked`, and nothing otherwise.
///
/// Hit testing follows paint and, as in Flutter, does not check the
/// follower's own box: the child is hit where it is painted. The follower
/// adds itself after its child, like every molt object. There is no frame
/// lag: the leader's transform is read from the laid-out tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderFollowerLayer {
    /// The link of the leader to follow.
    pub link: LayerLink,
    /// Whether to paint the child (at `offset`) while no leader is linked.
    /// Defaults to true, as in Flutter.
    pub show_when_unlinked: bool,
    /// Extra offset from the anchor point, in the leader's coordinates.
    pub offset: Offset,
    /// The point of the leader the child is attached to. Defaults to the
    /// top-left corner.
    pub target_anchor: Alignment,
    /// The point of the child that is attached. Defaults to the top-left
    /// corner.
    pub follower_anchor: Alignment,
}

impl RenderFollowerLayer {
    /// A follower of `link` with Flutter's defaults: top-left anchors, no
    /// offset, shown when unlinked.
    pub const fn new(link: LayerLink) -> Self {
        Self {
            link,
            show_when_unlinked: true,
            offset: Offset::ZERO,
            target_anchor: Alignment::TOP_LEFT,
            follower_anchor: Alignment::TOP_LEFT,
        }
    }

    /// Returns a copy with `offset` set.
    pub const fn with_offset(mut self, offset: Offset) -> Self {
        self.offset = offset;
        self
    }

    /// Returns a copy with the anchors set.
    pub const fn with_anchors(mut self, target_anchor: Alignment, follower_anchor: Alignment) -> Self {
        self.target_anchor = target_anchor;
        self.follower_anchor = follower_anchor;
        self
    }

    /// Returns a copy with `show_when_unlinked` set.
    pub const fn with_show_when_unlinked(mut self, show: bool) -> Self {
        self.show_when_unlinked = show;
        self
    }

    /// The transform from the follower's content coordinates to its own
    /// while it is linked: `inverse(follower to global)` times `leader to
    /// global` times `translate(anchored offset)`. `None` while no live
    /// leader is linked, the leader is the follower or inside it, or the
    /// follower's transform cannot be inverted.
    ///
    /// Followers that follow leaders inside each other (a cycle) would
    /// recurse forever; past a nesting depth of
    /// [`MAX_FOLLOWER_NESTING`] the innermost reads as unlinked.
    pub fn link_transform(&self, tree: &RenderTree, id: RenderId) -> Option<Affine> {
        let depth = NESTING.with(|n| {
            let depth = n.get();
            n.set(depth + 1);
            depth
        });
        let result = if depth < MAX_FOLLOWER_NESTING {
            self.link_transform_unguarded(tree, id)
        } else {
            None
        };
        NESTING.with(|n| n.set(depth));
        result
    }

    fn link_transform_unguarded(&self, tree: &RenderTree, id: RenderId) -> Option<Affine> {
        let leader = tree.layer_link_leader(self.link)?;
        if leader == id || tree.is_ancestor_of(id, leader) {
            return None;
        }
        let follower_to_global = tree.transform_to_ancestor(id, None);
        let leader_to_global = tree.transform_to_ancestor(leader, None);
        let det = follower_to_global.determinant();
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let global_to_follower = follower_to_global.inverse()?;
        let leader_size = tree.size(leader).unwrap_or(Size::ZERO);
        let size = tree.size(id).unwrap_or(Size::ZERO);
        let anchored =
            self.target_anchor.along_size(leader_size) - self.follower_anchor.along_size(size) + self.offset;
        Some(global_to_follower * leader_to_global * Affine::translate(anchored))
    }

    /// The content transform to paint and hit test with, or `None` when
    /// nothing is shown.
    fn content_transform(&self, tree: &RenderTree, id: RenderId) -> Option<Affine> {
        match self.link_transform(tree, id) {
            Some(transform) => Some(transform),
            None => self.show_when_unlinked.then(|| Affine::translate(self.offset)),
        }
    }
}

impl RenderObject for RenderFollowerLayer {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let id = ctx.id();
        with_links(ctx, |links| {
            links.followers.entry(id).or_insert(None);
        });
        proxy_layout(ctx, constraints)
    }

    crate::objects::proxy::proxy_protocol!();

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if ctx.child().is_none() {
            return;
        }
        if let Some(transform) = self.content_transform(ctx.tree(), ctx.id()) {
            paint_transformed(ctx, offset, transform);
        }
    }

    fn child_paint_transform(&self, ctx: &TransformCtx<'_>, child: RenderId) -> Affine {
        let content = self
            .content_transform(ctx.tree(), ctx.id())
            .unwrap_or(Affine::IDENTITY);
        content * Affine::translate(ctx.child_offset(child))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let Some(transform) = self.content_transform(ctx.tree(), ctx.id()) else {
            return false;
        };
        let hit = ctx.hit_test_children_with_paint_transform(transform, position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}
