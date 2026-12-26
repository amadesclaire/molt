//! [`LayoutBuilder`] and [`OrientationBuilder`]: widgets built from the
//! constraints they get at layout.
//!
//! Flutter's `LayoutBuilder` runs its builder from inside
//! `performLayout`. molt layout cannot call the widget layer, so the
//! builder runs between layout passes instead:
//!
//! 1. The render object, laid out with constraints other than those its
//!    child was built for, records its element and the constraints in the
//!    [`LayoutBuilderRequests`] service and lays out the child it has (none
//!    on the first pass, which takes the smallest size).
//! 2. After layout, [`BuildOwner::pump`](crate::BuildOwner::pump) gives the
//!    constraints to the element's state, rebuilds it with them and lays out
//!    again (see the pump's layout loop).
//!
//! So a frame where a layout builder's constraints change costs one extra
//! layout pass, and the builder runs once per new constraints. Laid out
//! again with the same constraints, it does not rebuild.

use std::fmt;
use std::rc::Rc;

use molt_core::{BoxConstraints, Size};
use molt_render::objects::proxy::proxy_layout;
use molt_render::{LayoutCtx, RenderObject};

use crate::context::BuildCx;
use crate::element::ElementId;
use crate::media_query::Orientation;
use crate::owner::BuildOwner;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget};

/// The outbox through which layout builder render objects ask for a
/// rebuild with new constraints. A render tree service the owner installs
/// and drains.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutBuilderRequests {
    requests: Vec<(ElementId, BoxConstraints)>,
}

impl LayoutBuilderRequests {
    /// An empty outbox.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that the layout builder `element` was laid out with
    /// `constraints`.
    pub fn insert(&mut self, element: ElementId, constraints: BoxConstraints) {
        self.requests.retain(|(e, _)| *e != element);
        self.requests.push((element, constraints));
    }

    /// Takes every request.
    pub fn drain(&mut self) -> Vec<(ElementId, BoxConstraints)> {
        std::mem::take(&mut self.requests)
    }

    /// Whether no request is pending.
    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }
}

/// Builds a widget for some constraints.
pub type LayoutWidgetBuilder = Rc<dyn Fn(&mut BuildCx<'_>, BoxConstraints) -> Widget>;

/// Builds its child from the constraints its parent gives it. Flutter's
/// `LayoutBuilder` (see the [module docs](self) for how it builds between
/// layout passes).
#[derive(Clone)]
pub struct LayoutBuilder {
    /// The builder.
    pub builder: LayoutWidgetBuilder,
}

impl fmt::Debug for LayoutBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LayoutBuilder").finish_non_exhaustive()
    }
}

impl LayoutBuilder {
    /// A layout builder calling `builder`.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>, BoxConstraints) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
        }
    }
}

/// The state of a [`LayoutBuilder`]: the constraints its child was built
/// for.
#[derive(Debug, Default)]
pub struct LayoutBuilderState {
    constraints: Option<BoxConstraints>,
    builds: u64,
}

impl LayoutBuilderState {
    /// The constraints the child was last built for.
    pub fn constraints(&self) -> Option<BoxConstraints> {
        self.constraints
    }

    /// How many times the builder ran.
    pub fn builder_calls(&self) -> u64 {
        self.builds
    }
}

impl StatefulWidget for LayoutBuilder {
    type State = LayoutBuilderState;

    fn create_state(&self) -> LayoutBuilderState {
        LayoutBuilderState::default()
    }
}

impl State<LayoutBuilder> for LayoutBuilderState {
    fn build(&mut self, widget: &LayoutBuilder, cx: &mut BuildCx<'_>) -> Widget {
        let child = self.constraints.map(|c| {
            self.builds += 1;
            (widget.builder)(cx, c)
        });
        LayoutBuilderBox {
            element: cx.element(),
            built_for: self.constraints,
            child,
        }
        .into_widget()
    }
}

/// The render widget of a [`LayoutBuilder`].
#[derive(Clone, Debug)]
struct LayoutBuilderBox {
    element: ElementId,
    built_for: Option<BoxConstraints>,
    child: Option<Widget>,
}

impl RenderObjectWidget for LayoutBuilderBox {
    type Render = RenderLayoutBuilder;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderLayoutBuilder {
        RenderLayoutBuilder {
            element: self.element,
            built_for: self.built_for,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderLayoutBuilder>) {
        render.layout_if(
            |r| r.built_for != self.built_for || r.element != self.element,
            |r| {
                r.built_for = self.built_for;
                r.element = self.element;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// The render object of a [`LayoutBuilder`]: a proxy box that asks for a
/// rebuild when its constraints differ from those its child was built for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLayoutBuilder {
    /// The layout builder's element.
    pub element: ElementId,
    /// The constraints the child was built for.
    pub built_for: Option<BoxConstraints>,
}

impl RenderObject for RenderLayoutBuilder {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        if self.built_for != Some(constraints)
            && let Some(requests) = ctx.service_mut::<LayoutBuilderRequests>()
        {
            requests.insert(self.element, constraints);
        }
        proxy_layout(ctx, constraints)
    }

    fn debug_name(&self) -> &'static str {
        "RenderLayoutBuilder"
    }
}

impl BuildOwner {
    /// Gives every pending [`LayoutBuilderRequests`] entry to its layout
    /// builder and marks it for a rebuild. Returns whether any changed.
    pub(crate) fn fulfil_layout_builder_requests(&mut self) -> bool {
        let requests = self
            .render
            .service_mut::<LayoutBuilderRequests>()
            .map(LayoutBuilderRequests::drain)
            .unwrap_or_default();
        let mut work = false;
        for (element, constraints) in requests {
            let changed = self
                .with_state_mut::<LayoutBuilderState, _>(element, |s| {
                    let changed = s.constraints != Some(constraints);
                    s.constraints = Some(constraints);
                    changed
                })
                .unwrap_or(false);
            if changed {
                self.mark_needs_build(element);
                work = true;
            }
        }
        work
    }
}

/// Builds its child from the orientation of its constraints: landscape when
/// wider than tall. Flutter's `OrientationBuilder`.
#[derive(Clone)]
pub struct OrientationBuilder {
    builder: OrientationWidgetBuilder,
}

/// The builder callback an [`OrientationBuilder`] holds.
type OrientationWidgetBuilder = Rc<dyn Fn(&mut BuildCx<'_>, Orientation) -> Widget>;

impl fmt::Debug for OrientationBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OrientationBuilder").finish_non_exhaustive()
    }
}

impl OrientationBuilder {
    /// An orientation builder calling `builder`.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>, Orientation) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
        }
    }
}

impl crate::widget::StatelessWidget for OrientationBuilder {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let builder = Rc::clone(&self.builder);
        LayoutBuilder::new(move |cx, constraints| {
            let biggest = constraints.biggest();
            builder(cx, Orientation::of_size(biggest))
        })
        .into_widget()
    }
}
