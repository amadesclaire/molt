//! Widgets: immutable descriptions of part of the UI.
//!
//! Users implement one of five traits and convert to the shared [`Widget`]
//! handle with [`IntoWidget::into_widget`]:
//!
//! - [`StatelessWidget`]: builds other widgets from its own fields.
//! - [`StatefulWidget`] with its [`State`]: builds from long-lived mutable
//!   state that the element keeps across rebuilds.
//! - [`InheritedWidget`]: makes data available to descendants, which
//!   rebuild when it changes.
//! - [`RenderObjectWidget`]: creates and configures a render object.
//! - [`ParentDataWidget`]: stores per-child data (a flex factor, stack
//!   positioning) on the render object of its child.

use std::any::{Any, TypeId};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

use molt_render::{RenderId, RenderObject, RenderTree};

use crate::context::BuildCx;
use crate::key::Key;

/// A cheap-to-clone handle to an immutable widget, plus an optional key.
///
/// Cloning shares the widget. Two handles are *identical* when they share
/// the same allocation and carry equal keys; the framework skips updating
/// an element whose new widget is identical to its current one, like
/// Flutter's `updateChild` does for `const` widgets.
#[derive(Clone)]
pub struct Widget {
    inner: Rc<dyn AnyWidget>,
    key: Option<Key>,
}

impl Widget {
    fn from_inner(inner: Rc<dyn AnyWidget>) -> Self {
        Self { inner, key: None }
    }

    /// The key, if any.
    pub fn key(&self) -> Option<&Key> {
        self.key.as_ref()
    }

    /// Returns this widget with `key` set, replacing any earlier key.
    pub fn with_key(mut self, key: impl Into<Key>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Whether an element configured by `old` can be updated to `new`: same
    /// concrete widget type and equal keys (Flutter's `Widget.canUpdate`).
    pub fn can_update(old: &Self, new: &Self) -> bool {
        old.inner.widget_type() == new.inner.widget_type() && old.key == new.key
    }

    /// Whether `a` and `b` are the same widget instance with the same key.
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        Rc::ptr_eq(&a.inner, &b.inner) && a.key == b.key
    }

    /// The `TypeId` of the concrete widget type.
    pub fn widget_type_id(&self) -> TypeId {
        self.inner.widget_type()
    }

    /// The name of the concrete widget type.
    pub fn type_name(&self) -> &'static str {
        self.inner.type_name()
    }

    /// Which of the widget traits this widget implements.
    pub fn kind(&self) -> WidgetKind {
        match self.inner.erased() {
            Erased::Stateless(_) => WidgetKind::Stateless,
            Erased::Stateful(_) => WidgetKind::Stateful,
            Erased::Inherited(_) => WidgetKind::Inherited,
            Erased::Render(_) => WidgetKind::RenderObject,
            Erased::ParentData(_) => WidgetKind::ParentData,
        }
    }

    /// The concrete widget, if it is a `T`.
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.inner.as_any().downcast_ref::<T>()
    }

    /// Whether the concrete widget is a `T`.
    pub fn is<T: 'static>(&self) -> bool {
        self.widget_type_id() == TypeId::of::<T>()
    }

    pub(crate) fn erased(&self) -> Erased<'_> {
        self.inner.erased()
    }

    pub(crate) fn as_any(&self) -> &dyn Any {
        self.inner.as_any()
    }
}

impl fmt::Debug for Widget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("Widget");
        s.field("type", &self.type_name());
        if let Some(key) = &self.key {
            s.field("key", key);
        }
        s.finish_non_exhaustive()
    }
}

/// Which widget trait a [`Widget`] implements, and so which kind of element
/// it inflates to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    /// A [`StatelessWidget`].
    Stateless,
    /// A [`StatefulWidget`].
    Stateful,
    /// An [`InheritedWidget`].
    Inherited,
    /// A [`RenderObjectWidget`].
    RenderObject,
    /// A [`ParentDataWidget`].
    ParentData,
}

/// A widget that builds other widgets from its own configuration, like
/// Flutter's `StatelessWidget`.
///
/// `build` runs when the widget is first inflated, whenever its parent
/// rebuilds with a new (non-identical) instance, and when an inherited
/// widget it depends on changes.
pub trait StatelessWidget: 'static {
    /// Describes the part of the UI this widget stands for.
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget;
}

/// A widget with mutable state that outlives rebuilds, like Flutter's
/// `StatefulWidget`.
pub trait StatefulWidget: Sized + 'static {
    /// The state kept by the element.
    type State: State<Self>;

    /// Creates the state. Called once, when the widget is inflated.
    fn create_state(&self) -> Self::State;
}

/// The mutable state of a [`StatefulWidget`] `W`, like Flutter's `State<W>`.
///
/// The lifecycle, in Flutter's order:
///
/// 1. [`StatefulWidget::create_state`]
/// 2. [`init_state`](Self::init_state)
/// 3. [`did_change_dependencies`](Self::did_change_dependencies)
/// 4. [`build`](Self::build), and again after each
///    [`StateHandle::set_state`](crate::StateHandle::set_state)
/// 5. on each parent rebuild with a new widget of the same type and key:
///    [`did_update_widget`](Self::did_update_widget), then `build`
/// 6. when an inherited widget it depends on changes:
///    `did_change_dependencies`, then `build`
/// 7. when removed: [`deactivate`](Self::deactivate), and at the end of the
///    build, [`dispose`](Self::dispose) (exactly once), after every
///    descendant was disposed. A state moved with a
///    [`GlobalKey`](crate::GlobalKey) gets `deactivate`,
///    [`activate`](Self::activate) and a rebuild instead.
///
/// While the state's ticker runs ([`BuildCx::start_ticker`]),
/// [`on_tick`](Self::on_tick) is called at the start of every frame, before
/// the build phase. Unmounting stops the ticker; a state moved with a
/// global key keeps it.
pub trait State<W>: 'static {
    /// Called once after the state is created. Get a
    /// [`StateHandle`](crate::StateHandle) here with
    /// [`BuildCx::handle`] if callbacks need to change the state.
    fn init_state(&mut self, _widget: &W, _cx: &mut BuildCx<'_>) {}

    /// Called when the parent rebuilt with a new widget of the same type and
    /// key, before `build`.
    fn did_update_widget(&mut self, _old: &W, _new: &W) {}

    /// [`did_update_widget`](Self::did_update_widget) with a context, so the
    /// state can start or stop its ticker
    /// ([`BuildCx::start_ticker`]) when its configuration changes. The
    /// framework calls this one; the default calls `did_update_widget`.
    /// Override one of the two, not both.
    fn did_update_widget_with_cx(&mut self, old: &W, new: &W, cx: &mut BuildCx<'_>) {
        let _ = cx;
        self.did_update_widget(old, new);
    }

    /// Called once per frame, by
    /// [`BuildOwner::begin_frame`](crate::BuildOwner::begin_frame), while
    /// this state's ticker is active (see [`BuildCx::start_ticker`]).
    ///
    /// `elapsed` is the time since the first frame after the ticker started,
    /// so the first call gets zero, like a Flutter `Ticker` callback. Drive
    /// an owned `AnimationController` with `controller.tick(elapsed)`, call
    /// [`BuildCx::mark_needs_build`] when the value changed, and
    /// [`BuildCx::stop_ticker`] when the animation is done.
    ///
    /// Ticks run in tree order, before the frame's build phase.
    fn on_tick(&mut self, _widget: &W, _cx: &mut BuildCx<'_>, _elapsed: Duration) {}

    /// How long after the tick at `elapsed` this state next needs a tick,
    /// read by the framework right after every [`on_tick`](Self::on_tick)
    /// while the ticker still runs. `elapsed` is the value that `on_tick`
    /// just got.
    ///
    /// `None`, the default, means "every frame", which is what animations
    /// need. A state that only changes at known moments (a caret blink, a
    /// clock showing seconds) returns the delay to the next moment, so
    /// [`BuildOwner::next_ticker_deadline`](crate::BuildOwner::next_ticker_deadline)
    /// lets a shell sleep until then instead of drawing every frame.
    ///
    /// This is a hint, not a promise: `on_tick` is still called on every
    /// frame that runs while the ticker is active, also before the
    /// deadline (because something else asked for a frame), so it must
    /// compute its value from `elapsed` and do nothing when nothing
    /// changed. Flutter has no counterpart; its tickers always ask for the
    /// next frame.
    fn next_tick_after(&self, _elapsed: Duration) -> Option<Duration> {
        None
    }

    /// Called after `init_state`, and before the next `build` whenever an
    /// inherited widget this state depends on changes.
    fn did_change_dependencies(&mut self, _cx: &mut BuildCx<'_>) {}

    /// Describes the part of the UI this state stands for.
    fn build(&mut self, widget: &W, cx: &mut BuildCx<'_>) -> Widget;

    /// Called when the element is removed from the tree. It may come back
    /// within the same build if it is moved with a global key.
    fn deactivate(&mut self) {}

    /// Called when a deactivated element is put back into the tree.
    fn activate(&mut self) {}

    /// Called once, when the element is removed for good.
    fn dispose(&mut self) {}

    /// Whether this state wants the lazy list child it is in to stay alive
    /// while scrolled out of view. Checked after every build; a change is
    /// sent to the enclosing [`AutomaticKeepAlive`](crate::AutomaticKeepAlive).
    /// Flutter's `AutomaticKeepAliveClientMixin.wantKeepAlive`. Default
    /// false.
    fn wants_keep_alive(&self) -> bool {
        false
    }
}

/// A widget that makes itself available to its descendants, like Flutter's
/// `InheritedWidget`. Look it up with [`BuildCx::depend_on`].
pub trait InheritedWidget: 'static {
    /// The subtree below this widget.
    fn child(&self) -> &Widget;

    /// Whether elements that depend on `old` must rebuild now that this
    /// widget replaced it.
    fn update_should_notify(&self, old: &Self) -> bool;
}

/// Which dirty flags an update of a render object needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UpdateKind {
    /// Nothing changed. The render object is left clean.
    #[default]
    None,
    /// Only the appearance changed: repaint.
    Paint,
    /// Something that affects layout changed: relayout and repaint.
    Layout,
}

/// Mutable access to the render object of a [`RenderObjectWidget`] during
/// [`update_render_object`](RenderObjectWidget::update_render_object).
///
/// Every change goes through [`layout`](Self::layout) or
/// [`paint`](Self::paint) (or their `_if` forms), which mark the node with
/// exactly the dirty flag it needs, like a Flutter property setter. A widget
/// that changes nothing leaves the render object clean, so its cached
/// layout and display list are kept.
pub struct RenderMut<'a, R> {
    tree: &'a mut RenderTree,
    id: RenderId,
    kind: UpdateKind,
    marker: PhantomData<fn() -> R>,
}

impl<'a, R: RenderObject> RenderMut<'a, R> {
    pub(crate) fn new(tree: &'a mut RenderTree, id: RenderId) -> Self {
        Self {
            tree,
            id,
            kind: UpdateKind::None,
            marker: PhantomData,
        }
    }

    /// The id of the render object.
    pub fn id(&self) -> RenderId {
        self.id
    }

    /// The current render object. `None` only if the tree no longer holds a
    /// `R` at this id, which the framework never lets happen.
    pub fn get(&self) -> Option<&R> {
        self.tree.object::<R>(self.id)
    }

    /// The strongest dirty flag applied so far.
    pub fn kind(&self) -> UpdateKind {
        self.kind
    }

    /// Applies `f` and marks the render object as needing layout (and
    /// paint). Returns whether `f` ran.
    pub fn layout(&mut self, f: impl FnOnce(&mut R)) -> bool {
        let ran = self.tree.update::<R>(self.id, f);
        if ran {
            self.kind = self.kind.max(UpdateKind::Layout);
        }
        ran
    }

    /// Applies `f` and marks the render object as needing paint only.
    /// Returns whether `f` ran.
    pub fn paint(&mut self, f: impl FnOnce(&mut R)) -> bool {
        let ran = self.tree.update_paint_only::<R>(self.id, f);
        if ran {
            self.kind = self.kind.max(UpdateKind::Paint);
        }
        ran
    }

    /// Applies `f` with [`layout`](Self::layout) if `changed` says the
    /// current object differs from the widget. Returns whether `f` ran.
    pub fn layout_if(&mut self, changed: impl FnOnce(&R) -> bool, f: impl FnOnce(&mut R)) -> bool {
        if self.get().is_some_and(changed) {
            self.layout(f)
        } else {
            false
        }
    }

    /// Applies `f` and marks only the semantics of the render object dirty,
    /// for properties that change neither layout nor paint (labels,
    /// semantics actions). Returns whether `f` ran.
    pub fn semantics(&mut self, f: impl FnOnce(&mut R)) -> bool {
        self.tree.update_semantics_only::<R>(self.id, f)
    }

    /// Applies `f` with [`paint`](Self::paint) if `changed` says the current
    /// object differs from the widget. Returns whether `f` ran.
    pub fn paint_if(&mut self, changed: impl FnOnce(&R) -> bool, f: impl FnOnce(&mut R)) -> bool {
        if self.get().is_some_and(changed) {
            self.paint(f)
        } else {
            false
        }
    }
}

impl<R> fmt::Debug for RenderMut<'_, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderMut")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// The child widgets of a [`RenderObjectWidget`].
#[derive(Clone, Copy, Debug, Default)]
pub enum Children<'a> {
    /// A leaf.
    #[default]
    None,
    /// Exactly one child.
    One(&'a Widget),
    /// Any number of children, in paint order.
    Many(&'a [Widget]),
}

impl<'a> Children<'a> {
    /// `One` for `Some`, `None` for `None`. Handy for optional children.
    pub fn from_option(child: Option<&'a Widget>) -> Self {
        child.map_or(Self::None, Self::One)
    }

    /// The children as a slice.
    pub fn as_slice(self) -> &'a [Widget] {
        match self {
            Self::None => &[],
            Self::One(child) => std::slice::from_ref(child),
            Self::Many(children) => children,
        }
    }
}

/// A widget that owns a render object, like Flutter's
/// `RenderObjectWidget`.
///
/// The element creates the render object when it mounts and inserts it under
/// the nearest ancestor render object, at the position given by its place
/// among its siblings. On each update it calls
/// [`update_render_object`](Self::update_render_object).
pub trait RenderObjectWidget: 'static {
    /// The render object type.
    type Render: RenderObject;

    /// Creates the render object, configured from this widget.
    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> Self::Render;

    /// Brings the render object in line with this widget. Change it only
    /// through `render`, which applies the dirty flags each change needs,
    /// and change nothing that is already equal, so an unchanged widget
    /// leaves the render tree clean.
    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, Self::Render>);

    /// The child widgets. The default is a leaf.
    fn children(&self) -> Children<'_> {
        Children::None
    }
}

/// A widget that stores data on the render object of its child, read by the
/// parent render object during layout, like Flutter's `ParentDataWidget`
/// (`Expanded`, `Positioned`).
///
/// The data goes onto the nearest render object below this widget, with
/// [`RenderTree::set_parent_data`]. It is only written when it differs from
/// what is stored, so an unchanged widget does not dirty the parent's
/// layout. A render object that ends up without a parent data widget above
/// it (below its render parent) has its parent data cleared.
pub trait ParentDataWidget: 'static {
    /// The data stored in the child's slot.
    type Data: Any + PartialEq;

    /// The subtree below this widget.
    fn child(&self) -> &Widget;

    /// The data to store.
    fn parent_data(&self) -> Self::Data;

    /// Whether the stored data `current` must be replaced with
    /// [`parent_data`](Self::parent_data). The default replaces it when it
    /// differs. Override it when the parent render object writes fields of
    /// the data itself (a lazy sliver writes each child's layout offset),
    /// so only the fields this widget owns are compared.
    fn should_apply(&self, current: Option<&Self::Data>) -> bool {
        current != Some(&self.parent_data())
    }
}

/// Converts a value into a [`Widget`].
///
/// There is one blanket implementation per widget trait, each with its own
/// marker type `M`, plus the identity on `Widget`. A type implementing one
/// widget trait therefore converts with `.into_widget()`, and parameters
/// can take `impl IntoWidget<M>`.
pub trait IntoWidget<M> {
    /// Wraps `self` in a shared [`Widget`] handle.
    fn into_widget(self) -> Widget;

    /// Converts and sets a key in one go.
    fn with_key(self, key: impl Into<Key>) -> Widget
    where
        Self: Sized,
    {
        self.into_widget().with_key(key)
    }
}

/// Marker for the identity [`IntoWidget`] implementation on [`Widget`].
#[derive(Debug)]
pub struct WidgetMarker;
/// Marker for [`StatelessWidget`] conversions.
#[derive(Debug)]
pub struct StatelessMarker;
/// Marker for [`StatefulWidget`] conversions.
#[derive(Debug)]
pub struct StatefulMarker;
/// Marker for [`InheritedWidget`] conversions.
#[derive(Debug)]
pub struct InheritedMarker;
/// Marker for [`RenderObjectWidget`] conversions.
#[derive(Debug)]
pub struct RenderObjectMarker;
/// Marker for [`ParentDataWidget`] conversions.
#[derive(Debug)]
pub struct ParentDataMarker;

impl IntoWidget<WidgetMarker> for Widget {
    fn into_widget(self) -> Widget {
        self
    }
}

impl<W: StatelessWidget> IntoWidget<StatelessMarker> for W {
    fn into_widget(self) -> Widget {
        Widget::from_inner(Rc::new(StatelessAdapter(self)))
    }
}

impl<W: StatefulWidget> IntoWidget<StatefulMarker> for W {
    fn into_widget(self) -> Widget {
        Widget::from_inner(Rc::new(StatefulAdapter(self)))
    }
}

impl<W: InheritedWidget> IntoWidget<InheritedMarker> for W {
    fn into_widget(self) -> Widget {
        Widget::from_inner(Rc::new(InheritedAdapter(Rc::new(self))))
    }
}

impl<W: RenderObjectWidget> IntoWidget<RenderObjectMarker> for W {
    fn into_widget(self) -> Widget {
        Widget::from_inner(Rc::new(RenderAdapter(self)))
    }
}

impl<W: ParentDataWidget> IntoWidget<ParentDataMarker> for W {
    fn into_widget(self) -> Widget {
        Widget::from_inner(Rc::new(ParentDataAdapter(self)))
    }
}

// ---------------------------------------------------------------------------
// Erased widget operations. Users never see these.

/// Object-safe view of a widget of any kind.
pub(crate) trait AnyWidget: 'static {
    fn widget_type(&self) -> TypeId;
    fn type_name(&self) -> &'static str;
    fn as_any(&self) -> &dyn Any;
    fn erased(&self) -> Erased<'_>;
}

/// The operations of each widget kind.
pub(crate) enum Erased<'a> {
    Stateless(&'a dyn ErasedStateless),
    Stateful(&'a dyn ErasedStateful),
    Inherited(&'a dyn ErasedInherited),
    Render(&'a dyn ErasedRender),
    ParentData(&'a dyn ErasedParentData),
}

pub(crate) trait ErasedStateless {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget;
}

pub(crate) trait ErasedStateful {
    fn create_state(&self) -> Box<dyn AnyState>;
}

pub(crate) trait ErasedInherited {
    fn child(&self) -> &Widget;
    /// `old` is the previous concrete widget. False on a type mismatch.
    fn update_should_notify(&self, old: &dyn Any) -> bool;
    /// The concrete widget as a shared `Rc<dyn Any>`, for `depend_on`.
    fn shared(&self) -> Rc<dyn Any>;
}

pub(crate) trait ErasedRender {
    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> Box<dyn RenderObject>;
    fn update_render_object(&self, cx: &mut BuildCx<'_>, tree: &mut RenderTree, id: RenderId) -> UpdateKind;
    fn children(&self) -> Children<'_>;
}

pub(crate) trait ErasedParentData {
    fn child(&self) -> &Widget;
    /// Writes the data onto `id` if it differs from what is stored.
    fn apply(&self, tree: &mut RenderTree, id: RenderId);
}

struct StatelessAdapter<W>(W);
struct StatefulAdapter<W>(W);
struct InheritedAdapter<W>(Rc<W>);
struct RenderAdapter<W>(W);
struct ParentDataAdapter<W>(W);

macro_rules! any_widget {
    ($adapter:ident, $bound:ident, $variant:ident, $this:ident => $inner:expr) => {
        impl<W: $bound> AnyWidget for $adapter<W> {
            fn widget_type(&self) -> TypeId {
                TypeId::of::<W>()
            }
            fn type_name(&self) -> &'static str {
                std::any::type_name::<W>()
            }
            fn as_any(&self) -> &dyn Any {
                let $this = self;
                let inner: &W = $inner;
                inner
            }
            fn erased(&self) -> Erased<'_> {
                Erased::$variant(self)
            }
        }
    };
}

any_widget!(StatelessAdapter, StatelessWidget, Stateless, a => &a.0);
any_widget!(StatefulAdapter, StatefulWidget, Stateful, a => &a.0);
any_widget!(InheritedAdapter, InheritedWidget, Inherited, a => &a.0);
any_widget!(RenderAdapter, RenderObjectWidget, Render, a => &a.0);
any_widget!(ParentDataAdapter, ParentDataWidget, ParentData, a => &a.0);

impl<W: StatelessWidget> ErasedStateless for StatelessAdapter<W> {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        self.0.build(cx)
    }
}

impl<W: StatefulWidget> ErasedStateful for StatefulAdapter<W> {
    fn create_state(&self) -> Box<dyn AnyState> {
        Box::new(StateBox::<W, W::State> {
            state: self.0.create_state(),
            marker: PhantomData,
        })
    }
}

impl<W: InheritedWidget> ErasedInherited for InheritedAdapter<W> {
    fn child(&self) -> &Widget {
        self.0.child()
    }

    fn update_should_notify(&self, old: &dyn Any) -> bool {
        old.downcast_ref::<W>()
            .is_some_and(|old| self.0.update_should_notify(old))
    }

    fn shared(&self) -> Rc<dyn Any> {
        self.0.clone()
    }
}

impl<W: RenderObjectWidget> ErasedRender for RenderAdapter<W> {
    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> Box<dyn RenderObject> {
        Box::new(self.0.create_render_object(cx))
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, tree: &mut RenderTree, id: RenderId) -> UpdateKind {
        let mut render = RenderMut::<W::Render>::new(tree, id);
        self.0.update_render_object(cx, &mut render);
        render.kind()
    }

    fn children(&self) -> Children<'_> {
        self.0.children()
    }
}

impl<W: ParentDataWidget> ErasedParentData for ParentDataAdapter<W> {
    fn child(&self) -> &Widget {
        self.0.child()
    }

    fn apply(&self, tree: &mut RenderTree, id: RenderId) {
        if self.0.should_apply(tree.parent_data::<W::Data>(id)) {
            tree.set_parent_data(id, self.0.parent_data());
        }
    }
}

// ---------------------------------------------------------------------------
// Erased state.

/// Object-safe view of a `State<W>`. Widget arguments arrive as `&dyn Any`
/// and are downcast to `W`; a mismatch (which the framework never causes)
/// skips the call.
pub(crate) trait AnyState {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn init_state(&mut self, widget: &dyn Any, cx: &mut BuildCx<'_>);
    fn did_update_widget(&mut self, old: &dyn Any, new: &dyn Any, cx: &mut BuildCx<'_>);
    fn on_tick(&mut self, widget: &dyn Any, cx: &mut BuildCx<'_>, elapsed: Duration);
    fn next_tick_after(&self, elapsed: Duration) -> Option<Duration>;
    fn did_change_dependencies(&mut self, cx: &mut BuildCx<'_>);
    fn build(&mut self, widget: &dyn Any, cx: &mut BuildCx<'_>) -> Option<Widget>;
    fn deactivate(&mut self);
    fn activate(&mut self);
    fn dispose(&mut self);
    fn wants_keep_alive(&self) -> bool;
}

struct StateBox<W, S> {
    state: S,
    marker: PhantomData<fn(&W)>,
}

impl<W: 'static, S: State<W>> AnyState for StateBox<W, S> {
    fn as_any(&self) -> &dyn Any {
        &self.state
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        &mut self.state
    }

    fn init_state(&mut self, widget: &dyn Any, cx: &mut BuildCx<'_>) {
        if let Some(widget) = widget.downcast_ref::<W>() {
            self.state.init_state(widget, cx);
        }
    }

    fn did_update_widget(&mut self, old: &dyn Any, new: &dyn Any, cx: &mut BuildCx<'_>) {
        if let (Some(old), Some(new)) = (old.downcast_ref::<W>(), new.downcast_ref::<W>()) {
            self.state.did_update_widget_with_cx(old, new, cx);
        }
    }

    fn on_tick(&mut self, widget: &dyn Any, cx: &mut BuildCx<'_>, elapsed: Duration) {
        if let Some(widget) = widget.downcast_ref::<W>() {
            self.state.on_tick(widget, cx, elapsed);
        }
    }

    fn next_tick_after(&self, elapsed: Duration) -> Option<Duration> {
        self.state.next_tick_after(elapsed)
    }

    fn did_change_dependencies(&mut self, cx: &mut BuildCx<'_>) {
        self.state.did_change_dependencies(cx);
    }

    fn build(&mut self, widget: &dyn Any, cx: &mut BuildCx<'_>) -> Option<Widget> {
        let widget = widget.downcast_ref::<W>()?;
        Some(self.state.build(widget, cx))
    }

    fn deactivate(&mut self) {
        self.state.deactivate();
    }

    fn activate(&mut self) {
        self.state.activate();
    }

    fn dispose(&mut self) {
        self.state.dispose();
    }

    fn wants_keep_alive(&self) -> bool {
        self.state.wants_keep_alive()
    }
}
