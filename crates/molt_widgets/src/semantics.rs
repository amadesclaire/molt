//! Semantics widgets ([`Semantics`], [`MergeSemantics`],
//! [`ExcludeSemantics`], [`BlockSemantics`], [`IndexedSemantics`]) and the
//! owner side of semantics: [`BuildOwner::flush_semantics`] and
//! [`BuildOwner::perform_semantics_action`].
//!
//! Flutter's `Semantics` takes callbacks (`onTap`) that the semantics node
//! calls. Here a node only names its source render object
//! ([`ActionDispatch::source`]). Widgets register their callbacks with the
//! owner per element, and [`BuildOwner::perform_semantics_action`] maps the
//! dispatch to the render object, then to its element, then to the
//! callback. Scroll actions on a viewport node go to the enclosing
//! [`Scrollable`](crate::Scrollable), which moves by 80% of the viewport.

use std::fmt;
use std::rc::Rc;

use molt_render::{
    RenderBlockSemantics, RenderExcludeSemantics, RenderId, RenderIndexedSemantics, RenderMergeSemantics,
    RenderSemanticsAnnotations,
};
use molt_semantics::{
    ActionArgs, ActionDispatch, SemanticsAction, SemanticsOwner, SemanticsProperties, SemanticsUpdate,
};

use crate::context::{BuildCx, Callback, EventCx, owner_of_mut};
use crate::element::{ElementId, ElementKind};
use crate::owner::BuildOwner;
use crate::scrollable::ViewportRef;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};

/// A semantics action callback that reads the action's arguments (the
/// selection of `SetSelection`, the text of `SetText`).
pub(crate) type ArgsCallback = Rc<dyn Fn(&mut EventCx<'_>, &ActionArgs)>;

/// The semantics action callbacks one element registered.
#[derive(Clone, Default)]
pub(crate) struct SemanticsHandlers {
    handlers: Vec<(SemanticsAction, Callback)>,
    with_args: Vec<(SemanticsAction, ArgsCallback)>,
}

impl SemanticsHandlers {
    pub(crate) fn push(&mut self, action: SemanticsAction, callback: Callback) {
        self.handlers.retain(|(a, _)| *a != action);
        self.handlers.push((action, callback));
    }

    /// Registers a callback that receives the action's arguments. It wins
    /// over a plain callback for the same action.
    pub(crate) fn push_with_args(&mut self, action: SemanticsAction, callback: ArgsCallback) {
        self.with_args.retain(|(a, _)| *a != action);
        self.with_args.push((action, callback));
    }

    fn get_with_args(&self, action: SemanticsAction) -> Option<ArgsCallback> {
        self.with_args
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, c)| Rc::clone(c))
    }

    fn get(&self, action: SemanticsAction) -> Option<Callback> {
        self.handlers
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, c)| Rc::clone(c))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.handlers.is_empty() && self.with_args.is_empty()
    }
}

impl BuildOwner {
    /// Registers the semantics callbacks of `element`, replacing earlier
    /// ones. Empty handlers unregister it.
    pub(crate) fn set_semantics_handlers(&mut self, element: ElementId, handlers: SemanticsHandlers) {
        if handlers.is_empty() {
            self.semantics_handlers.remove(&element);
        } else {
            self.semantics_handlers.insert(element, handlers);
        }
    }

    /// Brings `owner` up to date with the render tree's semantics and
    /// returns what changed, or `None` if nothing did. A passthrough to
    /// [`RenderTree::flush_semantics`](molt_render::RenderTree::flush_semantics);
    /// call it after [`pump`](Self::pump), with the same owner every time.
    pub fn flush_semantics(&mut self, owner: &mut SemanticsOwner) -> Option<SemanticsUpdate> {
        self.render.flush_semantics(owner)
    }

    /// Runs the widget callback for an action the platform sent, as
    /// resolved by [`SemanticsOwner::perform_action`]. Returns whether a
    /// callback ran or a scrollable moved. State changes take effect at
    /// the next [`pump`](Self::pump).
    ///
    /// The dispatch names a render object. Its element's registered
    /// callback for the action runs (a [`Semantics`] or
    /// [`GestureDetector`](crate::GestureDetector) callback). For a scroll
    /// action on a viewport, the enclosing scrollable moves by 80% of the
    /// viewport toward the content the action reveals, clamped to range.
    pub fn perform_semantics_action(&mut self, dispatch: &ActionDispatch) -> bool {
        let Some(target) = self.render.semantics_action_target(dispatch) else {
            return false;
        };
        let Some(element) = self.element_of_render(target) else {
            return false;
        };
        let handlers = self.semantics_handlers.get(&element);
        let with_args = handlers.and_then(|h| h.get_with_args(dispatch.action));
        let callback = handlers.and_then(|h| h.get(dispatch.action));
        let ran = if let Some(callback) = with_args {
            callback(&mut EventCx::new(self), &dispatch.args);
            true
        } else if let Some(callback) = callback {
            callback(&mut EventCx::new(self));
            true
        } else if let Some(viewport) = ViewportRef::classify(&self.render, target)
            && let Some(dims) = viewport.dims(&self.render)
            && let Some(scrollable) = self.enclosing_scrollable(element)
        {
            use molt_core::AxisDirection as A;
            let (forward, backward) = match dims.axis_direction {
                A::Up => (SemanticsAction::ScrollDown, SemanticsAction::ScrollUp),
                A::Down => (SemanticsAction::ScrollUp, SemanticsAction::ScrollDown),
                A::Left => (SemanticsAction::ScrollRight, SemanticsAction::ScrollLeft),
                A::Right => (SemanticsAction::ScrollLeft, SemanticsAction::ScrollRight),
            };
            if dispatch.action == forward {
                self.semantics_scroll(scrollable, true)
            } else if dispatch.action == backward {
                self.semantics_scroll(scrollable, false)
            } else {
                false
            }
        } else {
            false
        };
        self.after_input();
        ran
    }

    /// The render-object element owning `id`.
    pub(crate) fn element_of_render(&self, id: RenderId) -> Option<ElementId> {
        let root = self.root()?;
        self.elements.descendants(root).find(|&e| {
            self.elements
                .get(e)
                .is_some_and(|n| matches!(n.kind, ElementKind::Render { render } if render == id))
        })
    }
}

/// Builds the handlers and the action set of a [`Semantics`] widget.
fn semantics_handlers(widget: &Semantics) -> (SemanticsHandlers, molt_semantics::SemanticsActions) {
    let mut handlers = SemanticsHandlers::default();
    let mut actions = widget.properties.actions;
    let pairs = [
        (SemanticsAction::Tap, &widget.on_tap),
        (SemanticsAction::LongPress, &widget.on_long_press),
        (SemanticsAction::ScrollUp, &widget.on_scroll_up),
        (SemanticsAction::ScrollDown, &widget.on_scroll_down),
        (SemanticsAction::ScrollLeft, &widget.on_scroll_left),
        (SemanticsAction::ScrollRight, &widget.on_scroll_right),
        (SemanticsAction::Increase, &widget.on_increase),
        (SemanticsAction::Decrease, &widget.on_decrease),
    ];
    for (action, callback) in pairs {
        if let Some(callback) = callback {
            handlers.push(action, Rc::clone(callback));
            actions.insert(action);
        }
    }
    (handlers, actions)
}

/// Annotates its subtree with semantics. Flutter's `Semantics`.
///
/// `properties` carries the label, flags and the rest; the `on_*`
/// callbacks add their action and run when the platform performs it (see
/// [`BuildOwner::perform_semantics_action`]).
#[derive(Clone, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Semantics {
    /// The properties. Its `actions` are added to those of the callbacks.
    pub properties: SemanticsProperties,
    /// Whether this widget makes its own node.
    pub container: bool,
    /// Whether the children's semantics stay separate nodes.
    pub explicit_child_nodes: bool,
    /// Whether the semantics of the subtree are dropped.
    pub excluding: bool,
    /// Whether nodes painted before this one stop taking user actions.
    pub blocks_user_actions: bool,
    /// [`SemanticsAction::Tap`].
    pub on_tap: Option<Callback>,
    /// [`SemanticsAction::LongPress`].
    pub on_long_press: Option<Callback>,
    /// [`SemanticsAction::ScrollUp`].
    pub on_scroll_up: Option<Callback>,
    /// [`SemanticsAction::ScrollDown`].
    pub on_scroll_down: Option<Callback>,
    /// [`SemanticsAction::ScrollLeft`].
    pub on_scroll_left: Option<Callback>,
    /// [`SemanticsAction::ScrollRight`].
    pub on_scroll_right: Option<Callback>,
    /// [`SemanticsAction::Increase`].
    pub on_increase: Option<Callback>,
    /// [`SemanticsAction::Decrease`].
    pub on_decrease: Option<Callback>,
    /// The child.
    pub child: Option<Widget>,
}

impl fmt::Debug for Semantics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Semantics")
            .field("properties", &self.properties)
            .field("container", &self.container)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

macro_rules! semantics_callbacks {
    ($($name:ident,)*) => {
        impl Semantics {
            $(
                #[doc = concat!("Sets `", stringify!($name), "`.")]
                pub fn $name(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
                    self.$name = Some(Rc::new(f));
                    self
                }
            )*
        }
    };
}

semantics_callbacks! {
    on_tap,
    on_long_press,
    on_scroll_up,
    on_scroll_down,
    on_scroll_left,
    on_scroll_right,
    on_increase,
    on_decrease,
}

impl Semantics {
    /// Semantics with `properties` around `child`.
    pub fn new<M>(properties: SemanticsProperties, child: impl IntoWidget<M>) -> Self {
        Self {
            properties,
            child: Some(child.into_widget()),
            ..Self::default()
        }
    }

    /// Semantics with only a label.
    pub fn label<M>(label: impl Into<String>, child: impl IntoWidget<M>) -> Self {
        Self::new(
            SemanticsProperties {
                label: Some(label.into()),
                ..SemanticsProperties::default()
            },
            child,
        )
    }

    /// Semantics with no child.
    pub fn leaf(properties: SemanticsProperties) -> Self {
        Self {
            properties,
            ..Self::default()
        }
    }

    /// Sets `container`.
    pub fn container(mut self, container: bool) -> Self {
        self.container = container;
        self
    }

    /// Sets `explicit_child_nodes`.
    pub fn explicit_child_nodes(mut self, explicit: bool) -> Self {
        self.explicit_child_nodes = explicit;
        self
    }

    /// Sets `excluding`.
    pub fn excluding(mut self, excluding: bool) -> Self {
        self.excluding = excluding;
        self
    }

    fn render(&self) -> RenderSemanticsAnnotations {
        let (_, actions) = semantics_handlers(self);
        let mut properties = self.properties.clone();
        properties.actions = actions;
        RenderSemanticsAnnotations::new(properties)
            .with_container(self.container)
            .with_explicit_child_nodes(self.explicit_child_nodes)
            .with_exclude_semantics(self.excluding)
            .with_blocks_user_actions(self.blocks_user_actions)
    }
}

impl RenderObjectWidget for Semantics {
    type Render = RenderSemanticsAnnotations;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderSemanticsAnnotations {
        let element = cx.element();
        owner_of_mut(cx).set_semantics_handlers(element, semantics_handlers(self).0);
        self.render()
    }

    fn update_render_object(
        &self,
        cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderSemanticsAnnotations>,
    ) {
        let element = cx.element();
        owner_of_mut(cx).set_semantics_handlers(element, semantics_handlers(self).0);
        let new = self.render();
        if render.get().is_some_and(|r| *r != new) {
            render.semantics(|r| *r = new);
        }
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Merges the semantics of its subtree into one node. Flutter's
/// `MergeSemantics`.
#[derive(Clone, Debug)]
pub struct MergeSemantics {
    /// The child.
    pub child: Option<Widget>,
}

impl MergeSemantics {
    /// Merges `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: Some(child.into_widget()),
        }
    }
}

impl RenderObjectWidget for MergeSemantics {
    type Render = RenderMergeSemantics;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderMergeSemantics {
        RenderMergeSemantics::new()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, _render: &mut RenderMut<'_, RenderMergeSemantics>) {
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Drops the semantics of its subtree. Flutter's `ExcludeSemantics`.
#[derive(Clone, Debug)]
pub struct ExcludeSemantics {
    /// Whether to drop them. Default true.
    pub excluding: bool,
    /// The child.
    pub child: Option<Widget>,
}

impl ExcludeSemantics {
    /// Excludes the semantics of `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            excluding: true,
            child: Some(child.into_widget()),
        }
    }

    /// Sets `excluding`.
    pub fn excluding(mut self, excluding: bool) -> Self {
        self.excluding = excluding;
        self
    }
}

impl RenderObjectWidget for ExcludeSemantics {
    type Render = RenderExcludeSemantics;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderExcludeSemantics {
        RenderExcludeSemantics::new(self.excluding)
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderExcludeSemantics>,
    ) {
        if render.get().is_some_and(|r| r.excluding != self.excluding) {
            render.semantics(|r| r.excluding = self.excluding);
        }
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Hides the semantics of everything painted before it. Flutter's
/// `BlockSemantics`.
#[derive(Clone, Debug)]
pub struct BlockSemantics {
    /// Whether to block. Default true.
    pub blocking: bool,
    /// The child.
    pub child: Option<Widget>,
}

impl BlockSemantics {
    /// Blocks what is painted before `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            blocking: true,
            child: Some(child.into_widget()),
        }
    }
}

impl RenderObjectWidget for BlockSemantics {
    type Render = RenderBlockSemantics;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderBlockSemantics {
        RenderBlockSemantics::new(self.blocking)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderBlockSemantics>) {
        if render.get().is_some_and(|r| r.blocking != self.blocking) {
            render.semantics(|r| r.blocking = self.blocking);
        }
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Gives its subtree's node an index among a scrollable's children.
/// Flutter's `IndexedSemantics`; lazy slivers add it to every child.
#[derive(Clone, Debug)]
pub struct IndexedSemantics {
    /// The index.
    pub index: usize,
    /// The child.
    pub child: Option<Widget>,
}

impl IndexedSemantics {
    /// `child` at semantic `index`.
    pub fn new<M>(index: usize, child: impl IntoWidget<M>) -> Self {
        Self {
            index,
            child: Some(child.into_widget()),
        }
    }
}

impl RenderObjectWidget for IndexedSemantics {
    type Render = RenderIndexedSemantics;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderIndexedSemantics {
        RenderIndexedSemantics::new(self.index)
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderIndexedSemantics>,
    ) {
        if render.get().is_some_and(|r| r.index != self.index) {
            render.semantics(|r| r.index = self.index);
        }
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}
