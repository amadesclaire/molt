//! [`SliverPersistentHeader`] and the sliver versions of a few box
//! wrappers: [`SliverOpacity`], [`SliverIgnorePointer`],
//! [`SliverOffstage`], [`SliverVisibility`] and [`SliverSafeArea`].

use std::fmt;
use std::rc::Rc;

use molt_core::EdgeInsets;
use molt_render::{
    Dirty, PersistentHeaderMode, RenderSliverIgnorePointer, RenderSliverOffstage, RenderSliverOpacity,
    RenderSliverPersistentHeader, RenderViewport,
};

use crate::context::{BuildCx, owner_of_mut};
use crate::element::ElementId;
use crate::key::Key;
use crate::media_query::MediaQuery;
use crate::owner::BuildOwner;
use crate::scroll_view::CustomScrollView;
use crate::sliver::{SliverPadding, SliverToBoxAdapter};
use crate::widget::{
    Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, StatelessWidget, Widget,
};

/// Describes a [`SliverPersistentHeader`]: its extents and how to build
/// its child. Flutter's `SliverPersistentHeaderDelegate`.
pub trait SliverPersistentHeaderDelegate: 'static {
    /// The extent the header shrinks to.
    fn min_extent(&self) -> f64;

    /// The extent the header starts at.
    fn max_extent(&self) -> f64;

    /// Builds the child for `shrink_offset` (how far the header has shrunk
    /// from its maximum extent) and `overlaps_content` (whether content is
    /// under a pinned or floating header).
    fn build(&self, cx: &mut BuildCx<'_>, shrink_offset: f64, overlaps_content: bool) -> Widget;
}

/// A sliver header that shrinks from its delegate's maximum to its minimum
/// extent as it scrolls, and can stay pinned or float back in. Flutter's
/// `SliverPersistentHeader`.
///
/// Layout cannot build widgets, so the child is built after each layout
/// round that changed the shrink offset or the overlap (the way
/// [`LayoutBuilder`](crate::LayoutBuilder) is), and the frame runs another
/// round to lay it out. Floating headers expand while the user scrolls
/// toward the start but do not snap.
#[derive(Clone)]
pub struct SliverPersistentHeader {
    /// The delegate.
    pub delegate: Rc<dyn SliverPersistentHeaderDelegate>,
    /// Whether the header stays at the leading edge at its minimum extent.
    pub pinned: bool,
    /// Whether the header comes back as soon as the user scrolls back.
    pub floating: bool,
}

impl fmt::Debug for SliverPersistentHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SliverPersistentHeader")
            .field("pinned", &self.pinned)
            .field("floating", &self.floating)
            .finish_non_exhaustive()
    }
}

impl SliverPersistentHeader {
    /// A scrolling header for `delegate`.
    pub fn new(delegate: impl SliverPersistentHeaderDelegate) -> Self {
        Self {
            delegate: Rc::new(delegate),
            pinned: false,
            floating: false,
        }
    }

    /// Sets whether the header is pinned.
    #[must_use]
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Sets whether the header floats.
    #[must_use]
    pub fn floating(mut self, floating: bool) -> Self {
        self.floating = floating;
        self
    }

    fn mode(&self) -> PersistentHeaderMode {
        match (self.pinned, self.floating) {
            (false, false) => PersistentHeaderMode::Scrolling,
            (true, false) => PersistentHeaderMode::Pinned,
            (false, true) => PersistentHeaderMode::Floating,
            (true, true) => PersistentHeaderMode::FloatingPinned,
        }
    }
}

/// The state of a [`SliverPersistentHeader`]: the values the child was
/// last built with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliverPersistentHeaderState {
    /// The shrink offset of the last layout.
    pub shrink_offset: f64,
    /// Whether the header overlapped content at the last layout.
    pub overlaps_content: bool,
}

impl StatefulWidget for SliverPersistentHeader {
    type State = SliverPersistentHeaderState;

    fn create_state(&self) -> SliverPersistentHeaderState {
        SliverPersistentHeaderState::default()
    }
}

impl State<SliverPersistentHeader> for SliverPersistentHeaderState {
    fn init_state(&mut self, _widget: &SliverPersistentHeader, cx: &mut BuildCx<'_>) {
        let element = cx.element();
        owner_of_mut(cx).add_after_layout_hook(element, header_after_layout);
    }

    fn build(&mut self, widget: &SliverPersistentHeader, cx: &mut BuildCx<'_>) -> Widget {
        let child = widget
            .delegate
            .build(cx, self.shrink_offset, self.overlaps_content);
        HeaderRender {
            mode: widget.mode(),
            min_extent: widget.delegate.min_extent(),
            max_extent: widget.delegate.max_extent(),
            child,
        }
        .into_widget()
    }
}

/// After layout: rebuilds the header when its shrink offset or overlap
/// changed.
fn header_after_layout(owner: &mut BuildOwner, element: ElementId) -> bool {
    let Some(id) = owner.render_object_of(element) else {
        return false;
    };
    let Some(render) = owner.render.object::<RenderSliverPersistentHeader>(id) else {
        return false;
    };
    let (shrink_offset, overlaps_content) = (render.shrink_offset(), render.overlaps_content());
    let changed = owner
        .with_state_mut::<SliverPersistentHeaderState, _>(element, |s| {
            let changed = s.shrink_offset != shrink_offset || s.overlaps_content != overlaps_content;
            s.shrink_offset = shrink_offset;
            s.overlaps_content = overlaps_content;
            changed
        })
        .unwrap_or(false);
    if changed {
        owner.mark_needs_build(element);
    }
    changed
}

/// Passes a scroll position's user scroll direction to its sliver viewport
/// (Flutter's `RenderViewport.userScrollDirection`, set by `ScrollPosition`
/// through the viewport offset), so floating headers can expand while the
/// user scrolls toward the start. Changes no layout by itself: a direction
/// changes only along with the offset, which lays the viewport out.
pub(crate) fn set_viewport_scroll_direction(
    tree: &mut molt_render::RenderTree,
    id: molt_render::RenderId,
    direction: molt_scroll::ScrollDirection,
) {
    let direction = match direction {
        molt_scroll::ScrollDirection::Idle => molt_core::ScrollDirection::Idle,
        molt_scroll::ScrollDirection::Forward => molt_core::ScrollDirection::Forward,
        molt_scroll::ScrollDirection::Reverse => molt_core::ScrollDirection::Reverse,
    };
    let set = |current: &mut molt_core::ScrollDirection| {
        *current = direction;
        molt_render::Dirty::None
    };
    if !tree.update_with::<molt_render::RenderViewport>(id, |v| set(&mut v.user_scroll_direction)) {
        tree.update_with::<molt_render::RenderShrinkWrappingViewport>(id, |v| {
            set(&mut v.user_scroll_direction)
        });
    }
}

#[derive(Debug)]
struct HeaderRender {
    mode: PersistentHeaderMode,
    min_extent: f64,
    max_extent: f64,
    child: Widget,
}

impl RenderObjectWidget for HeaderRender {
    type Render = RenderSliverPersistentHeader;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverPersistentHeader {
        RenderSliverPersistentHeader::new(self.mode, self.min_extent, self.max_extent)
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderSliverPersistentHeader>,
    ) {
        render.layout_if(
            |r| r.mode != self.mode || r.min_extent != self.min_extent || r.max_extent != self.max_extent,
            |r| {
                r.mode = self.mode;
                r.min_extent = self.min_extent;
                r.max_extent = self.max_extent;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}

// ---------------------------------------------------------------------------
// Sliver proxies.

/// Paints its sliver with an opacity. Flutter's `SliverOpacity`.
#[derive(Clone, Debug)]
pub struct SliverOpacity {
    /// From 0 to 1.
    pub opacity: f64,
    /// Whether the sliver's semantics stay when fully transparent.
    pub always_include_semantics: bool,
    /// The sliver.
    pub sliver: Option<Widget>,
}

impl SliverOpacity {
    /// An opacity around `sliver`.
    pub fn new<M>(opacity: f64, sliver: impl IntoWidget<M>) -> Self {
        Self {
            opacity,
            always_include_semantics: false,
            sliver: Some(sliver.into_widget()),
        }
    }
}

impl RenderObjectWidget for SliverOpacity {
    type Render = RenderSliverOpacity;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverOpacity {
        let mut render = RenderSliverOpacity::new(self.opacity);
        render.always_include_semantics = self.always_include_semantics;
        render
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderSliverOpacity>) {
        render.paint_if(
            |r| r.opacity != self.opacity || r.always_include_semantics != self.always_include_semantics,
            |r| {
                r.opacity = self.opacity;
                r.always_include_semantics = self.always_include_semantics;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.sliver.as_ref())
    }
}

/// Makes its sliver invisible to hit testing. Flutter's
/// `SliverIgnorePointer`.
#[derive(Clone, Debug)]
pub struct SliverIgnorePointer {
    /// Whether hit tests are ignored.
    pub ignoring: bool,
    /// The sliver.
    pub sliver: Option<Widget>,
}

impl SliverIgnorePointer {
    /// An ignoring wrapper around `sliver`.
    pub fn new<M>(ignoring: bool, sliver: impl IntoWidget<M>) -> Self {
        Self {
            ignoring,
            sliver: Some(sliver.into_widget()),
        }
    }
}

impl RenderObjectWidget for SliverIgnorePointer {
    type Render = RenderSliverIgnorePointer;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverIgnorePointer {
        RenderSliverIgnorePointer::new(self.ignoring)
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderSliverIgnorePointer>,
    ) {
        render.paint_if(|r| r.ignoring != self.ignoring, |r| r.ignoring = self.ignoring);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.sliver.as_ref())
    }
}

/// Lays its sliver out but takes no space and paints nothing while
/// `offstage`. Flutter's `SliverOffstage`.
#[derive(Clone, Debug)]
pub struct SliverOffstage {
    /// Whether the sliver is hidden.
    pub offstage: bool,
    /// The sliver.
    pub sliver: Option<Widget>,
}

impl SliverOffstage {
    /// An offstage wrapper around `sliver`.
    pub fn new<M>(offstage: bool, sliver: impl IntoWidget<M>) -> Self {
        Self {
            offstage,
            sliver: Some(sliver.into_widget()),
        }
    }
}

impl RenderObjectWidget for SliverOffstage {
    type Render = RenderSliverOffstage;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSliverOffstage {
        RenderSliverOffstage::new(self.offstage)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderSliverOffstage>) {
        render.layout_if(|r| r.offstage != self.offstage, |r| r.offstage = self.offstage);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.sliver.as_ref())
    }
}

/// Shows or hides a sliver, like [`Visibility`](crate::Visibility).
/// Flutter's `SliverVisibility`.
#[derive(Clone, Debug)]
pub struct SliverVisibility {
    /// Whether the sliver is shown.
    pub visible: bool,
    /// Shown instead of a hidden sliver whose state is not kept.
    pub replacement: Widget,
    /// Keep the hidden sliver's state (offstage).
    pub maintain_state: bool,
    /// Keep the hidden sliver's space (and state), transparent and ignoring
    /// pointers.
    pub maintain_size: bool,
    /// The sliver.
    pub sliver: Widget,
}

impl SliverVisibility {
    /// Shows `sliver` when `visible`.
    pub fn new<M>(visible: bool, sliver: impl IntoWidget<M>) -> Self {
        Self {
            visible,
            replacement: SliverToBoxAdapter::new(crate::basic::SizedBox::shrink()).into_widget(),
            maintain_state: false,
            maintain_size: false,
            sliver: sliver.into_widget(),
        }
    }

    /// Keeps the hidden sliver's state.
    #[must_use]
    pub fn maintain_state(mut self, maintain: bool) -> Self {
        self.maintain_state = maintain;
        self
    }

    /// Keeps the hidden sliver's space and state.
    #[must_use]
    pub fn maintain_size(mut self, maintain: bool) -> Self {
        self.maintain_size = maintain;
        self
    }
}

impl StatelessWidget for SliverVisibility {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        if self.maintain_size {
            let ignoring = SliverIgnorePointer::new(!self.visible, self.sliver.clone());
            return SliverOpacity::new(if self.visible { 1.0 } else { 0.0 }, ignoring).into_widget();
        }
        if self.maintain_state {
            return SliverOffstage::new(!self.visible, self.sliver.clone()).into_widget();
        }
        if self.visible {
            self.sliver.clone()
        } else {
            self.replacement.clone()
        }
    }
}

/// Pads its sliver by the [`MediaQuery`] padding (the parts covered by
/// system UI), at least `minimum` on each side. Flutter's
/// `SliverSafeArea`.
#[derive(Clone, Debug)]
pub struct SliverSafeArea {
    /// Which sides to pad: left, top, right, bottom.
    pub sides: [bool; 4],
    /// The smallest padding on each side.
    pub minimum: EdgeInsets,
    /// The sliver.
    pub sliver: Widget,
}

impl SliverSafeArea {
    /// A safe area around `sliver`, padding every side.
    pub fn new<M>(sliver: impl IntoWidget<M>) -> Self {
        Self {
            sides: [true; 4],
            minimum: EdgeInsets::ZERO,
            sliver: sliver.into_widget(),
        }
    }
}

impl StatelessWidget for SliverSafeArea {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let padding = MediaQuery::maybe_of(cx).map_or(EdgeInsets::ZERO, |d| d.padding);
        let insets = crate::safe_area::safe_insets(padding, self.minimum, self.sides);
        SliverPadding::new(insets, self.sliver.clone()).into_widget()
    }
}

// ---------------------------------------------------------------------------
// Viewport center.

/// After the build, points the viewport being built at the sliver keyed
/// `center` (or back at its first sliver).
pub(crate) fn schedule_viewport_center(cx: &mut BuildCx<'_>, center: Option<Key>) {
    let viewport = cx.element();
    let owner = owner_of_mut(cx);
    owner.add_post_build_callback(move |cx| {
        let owner = cx.owner_mut();
        let Some(viewport_render) = owner.render_object_of(viewport) else {
            return;
        };
        let target = center.and_then(|key| {
            owner
                .children(viewport)
                .into_iter()
                .find(|&e| owner.widget(e).and_then(Widget::key) == Some(&key))
                .and_then(|e| owner.render_object_of(e))
        });
        owner.render.update_with::<RenderViewport>(viewport_render, |v| {
            if v.center == target {
                Dirty::None
            } else {
                v.center = target;
                Dirty::Layout
            }
        });
    });
}

impl CustomScrollView {
    /// Sets the key of the sliver at scroll offset zero. Flutter's
    /// `center`.
    #[must_use]
    pub fn center(mut self, key: impl Into<Key>) -> Self {
        self.center = Some(key.into());
        self
    }
}
