//! [`CompositedTransformTarget`] and [`CompositedTransformFollower`]: a
//! child painted where another widget is, through a [`LayerLink`].

use std::sync::atomic::{AtomicU64, Ordering};

use molt_core::{Alignment, Offset};
use molt_render::{RenderFollowerLayer, RenderLeaderLayer};

use crate::context::BuildCx;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};

static NEXT_LINK: AtomicU64 = AtomicU64::new(1);

/// Connects one [`CompositedTransformTarget`] with any number of
/// [`CompositedTransformFollower`]s. Flutter's `LayerLink`, as a copyable
/// id: create one (in a state, say) and pass it to both widgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerLink(molt_render::LayerLink);

impl LayerLink {
    /// A new link, unique in this process.
    pub fn new() -> Self {
        Self(molt_render::LayerLink(NEXT_LINK.fetch_add(1, Ordering::Relaxed)))
    }

    /// The render tree's link.
    pub fn raw(&self) -> molt_render::LayerLink {
        self.0
    }
}

impl Default for LayerLink {
    fn default() -> Self {
        Self::new()
    }
}

/// Marks where the followers of `link` attach. Otherwise passes its child
/// through. Flutter's `CompositedTransformTarget`.
#[derive(Clone, Debug)]
pub struct CompositedTransformTarget {
    /// The link followers use.
    pub link: LayerLink,
    /// The child.
    pub child: Option<Widget>,
}

impl CompositedTransformTarget {
    /// A target for `link` with no child yet.
    pub fn new(link: LayerLink) -> Self {
        Self { link, child: None }
    }

    /// Sets the child.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl RenderObjectWidget for CompositedTransformTarget {
    type Render = RenderLeaderLayer;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderLeaderLayer {
        RenderLeaderLayer::new(self.link.0)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderLeaderLayer>) {
        let link = self.link.0;
        render.layout_if(|r| r.link != link, |r| r.link = link);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Paints its child at the [`CompositedTransformTarget`] of `link`, with
/// `follower_anchor` of the child on `target_anchor` of the target, moved
/// by `offset` in the target's coordinates. Hit testing follows the paint.
/// Flutter's `CompositedTransformFollower`.
///
/// It takes its child's size where it is laid out. Without a target it
/// paints the child at `offset` from itself when `show_when_unlinked`.
#[derive(Clone, Debug)]
pub struct CompositedTransformFollower {
    /// The link of the target to follow.
    pub link: LayerLink,
    /// Whether to paint the child while no target is linked. Defaults to
    /// true.
    pub show_when_unlinked: bool,
    /// Extra offset in the target's coordinates.
    pub offset: Offset,
    /// The target's point the child attaches to. Defaults to top left.
    pub target_anchor: Alignment,
    /// The child's point that attaches. Defaults to top left.
    pub follower_anchor: Alignment,
    /// The child.
    pub child: Option<Widget>,
}

impl CompositedTransformFollower {
    /// A follower of `link` with Flutter's defaults.
    pub fn new(link: LayerLink) -> Self {
        Self {
            link,
            show_when_unlinked: true,
            offset: Offset::ZERO,
            target_anchor: Alignment::TOP_LEFT,
            follower_anchor: Alignment::TOP_LEFT,
            child: None,
        }
    }

    /// Sets the offset.
    #[must_use]
    pub fn offset(mut self, offset: Offset) -> Self {
        self.offset = offset;
        self
    }

    /// Sets the anchors.
    #[must_use]
    pub fn anchors(mut self, target_anchor: Alignment, follower_anchor: Alignment) -> Self {
        self.target_anchor = target_anchor;
        self.follower_anchor = follower_anchor;
        self
    }

    /// Sets whether to show the child while unlinked.
    #[must_use]
    pub fn show_when_unlinked(mut self, show: bool) -> Self {
        self.show_when_unlinked = show;
        self
    }

    /// Sets the child.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    fn render(&self) -> RenderFollowerLayer {
        RenderFollowerLayer::new(self.link.0)
            .with_offset(self.offset)
            .with_anchors(self.target_anchor, self.follower_anchor)
            .with_show_when_unlinked(self.show_when_unlinked)
    }
}

impl RenderObjectWidget for CompositedTransformFollower {
    type Render = RenderFollowerLayer;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderFollowerLayer {
        self.render()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderFollowerLayer>) {
        let next = self.render();
        render.layout_if(|r| *r != next, |r| *r = next);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
