//! [`Navigator`]: a stack of routes shown in an [`Overlay`], with the
//! imperative API of Flutter's Navigator 1.0 on a copyable
//! [`NavigatorHandle`].
//!
//! Every route here is a modal route (Flutter's `ModalRoute`): it puts two
//! entries in the navigator's overlay, a [`ModalBarrier`](crate::ModalBarrier)
//! and a scope with the route's page, its transitions, an [`Actions`] that
//! pops on [`DismissIntent`] when the route is barrier-dismissible, and a
//! [`FocusScope`]. The navigator owns the routes' animation controllers and
//! drives them from its ticker, passing the values to the routes as plain
//! numbers.
//!
//! Results: instead of a `Future`, a push takes an optional callback that
//! gets the result when the route is popped (or `None` when it is removed
//! or replaced without one).
//!
//! Not ported: the declarative `pages` API, restoration and a built-in
//! swipe-back gesture. Hero flights are in [`crate::heroes`] (through a
//! [`HeroController`](crate::HeroController) observer), a design layer that
//! drives a back swipe itself reports it with
//! [`NavigatorHandle::did_start_user_gesture`], and a small `Router` is in
//! [`crate::router`].

use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use molt_animation::AnimationController;
use molt_core::Color;

use crate::actions::{Actions, CallbackAction, DismissIntent};
use crate::basic::{RepaintBoundary, SizedBox};
use crate::context::{BuildCx, EventCx, OwnerContext, owner_of, owner_of_mut};
use crate::element::{ElementId, ElementKind};
use crate::extra::IgnorePointer;
use crate::focus::FocusHandle;
use crate::focus_widgets::FocusScope;
use crate::key::GlobalKey;
use crate::overlay::{Overlay, OverlayEntry, OverlayEntryId, OverlayHandle};
use crate::owner::BuildOwner;
use crate::pages::PageRoute;
use crate::routes::ModalBarrier;
use crate::widget::{InheritedWidget, IntoWidget, State, StatefulWidget, StatelessWidget, Widget};
use molt_render::RenderId;

static NEXT_ROUTE_ID: AtomicU64 = AtomicU64::new(1);

/// Identifies a route pushed on a navigator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RouteId(u64);

impl RouteId {
    fn next() -> Self {
        Self(NEXT_ROUTE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// A route's name and arguments. Flutter's `RouteSettings`.
#[derive(Clone, Default)]
pub struct RouteSettings {
    /// The route's name, such as `"/settings"`.
    pub name: Option<String>,
    /// Arguments passed with the route.
    pub arguments: Option<Rc<dyn Any>>,
}

impl RouteSettings {
    /// Settings with `name` and no arguments.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            arguments: None,
        }
    }

    /// Returns a copy with `arguments` set.
    #[must_use]
    pub fn with_arguments(mut self, arguments: impl Any) -> Self {
        self.arguments = Some(Rc::new(arguments));
        self
    }
}

impl fmt::Debug for RouteSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RouteSettings")
            .field("name", &self.name)
            .field("has_arguments", &self.arguments.is_some())
            .finish()
    }
}

/// What a popped route hands back.
pub type RouteResult = Option<Rc<dyn Any>>;

/// Called with a route's result when it is popped, removed or replaced.
pub type RouteResultCallback = Rc<dyn Fn(&mut EventCx<'_>, RouteResult)>;

/// A screen or popup managed by a [`Navigator`]: Flutter's `ModalRoute`
/// with its `TransitionRoute` animation.
///
/// The navigator animates each route from 0 to 1 over
/// [`transition_duration`](Self::transition_duration) when it is pushed
/// and back when it is popped (`animation`), and passes the animation of
/// the route above it as `secondary` (when the two routes agree through
/// [`can_transition_to`](Self::can_transition_to) and
/// [`can_transition_from`](Self::can_transition_from)).
pub trait Route: 'static {
    /// The route's name and arguments.
    fn settings(&self) -> RouteSettings {
        RouteSettings::default()
    }

    /// Whether the route covers the whole navigator once pushed, so routes
    /// below need not be painted.
    fn opaque(&self) -> bool;

    /// Whether the route stays built while hidden by an opaque route.
    fn maintain_state(&self) -> bool {
        true
    }

    /// How long the push animation takes.
    fn transition_duration(&self) -> Duration;

    /// How long the pop animation takes.
    fn reverse_transition_duration(&self) -> Duration {
        self.transition_duration()
    }

    /// The color of the barrier behind the route, faded in with the route.
    fn barrier_color(&self) -> Option<Color> {
        None
    }

    /// Whether tapping the barrier, or the [`DismissIntent`] (Escape),
    /// pops the route.
    fn barrier_dismissible(&self) -> bool {
        false
    }

    /// The semantics label of a dismissible barrier.
    fn barrier_label(&self) -> Option<String> {
        None
    }

    /// Builds the page. Called once per mounted route; the page does not
    /// rebuild with the animation unless it depends on
    /// [`ModalRoute::of`].
    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget;

    /// Wraps the page in the route's transitions, called on every frame of
    /// an animation. Must return the same widget structure for every value,
    /// so the page keeps its state.
    fn build_transitions(
        &self,
        _cx: &mut BuildCx<'_>,
        _animation: f64,
        _secondary: f64,
        child: Widget,
    ) -> Widget {
        child
    }

    /// Whether this is a page route (for the default transition rules).
    fn is_page_route(&self) -> bool {
        false
    }

    /// Whether this route animates with `next` pushed above it (gets the
    /// next route's animation as its secondary animation).
    fn can_transition_to(&self, _next: &dyn Route) -> bool {
        true
    }

    /// Whether `previous` may animate along with this route.
    fn can_transition_from(&self, _previous: &dyn Route) -> bool {
        true
    }
}

/// A route as observers and predicates see it.
#[derive(Clone, Debug)]
pub struct RouteRef {
    /// The route's id.
    pub id: RouteId,
    /// The route's settings.
    pub settings: RouteSettings,
}

impl RouteRef {
    /// The route's name, if any.
    pub fn name(&self) -> Option<&str> {
        self.settings.name.as_deref()
    }
}

/// Receives the changes of a navigator's history. Flutter's
/// `NavigatorObserver`. Every method defaults to doing nothing.
pub trait NavigatorObserver {
    /// `route` was pushed above `previous`.
    fn did_push(&self, _cx: &mut EventCx<'_>, _route: &RouteRef, _previous: Option<&RouteRef>) {}

    /// `route` was popped, uncovering `previous`.
    fn did_pop(&self, _cx: &mut EventCx<'_>, _route: &RouteRef, _previous: Option<&RouteRef>) {}

    /// `route` was removed without animation; `previous` was below it.
    fn did_remove(&self, _cx: &mut EventCx<'_>, _route: &RouteRef, _previous: Option<&RouteRef>) {}

    /// `old_route` was replaced by `new_route`.
    fn did_replace(
        &self,
        _cx: &mut EventCx<'_>,
        _new_route: Option<&RouteRef>,
        _old_route: Option<&RouteRef>,
    ) {
    }
}

/// Builds a page for a named route.
pub type NamedPageBuilder = Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>;

/// Makes a route from settings, or `None` when it has no route of that
/// name. Flutter's `RouteFactory`.
pub type RouteFactory = Rc<dyn Fn(&RouteSettings) -> Option<Rc<dyn Route>>>;

/// Manages a stack of [`Route`]s. Flutter's `Navigator` (1.0 API).
///
/// The initial routes appear without animation. Named routes resolve
/// through the [`routes`](Self::route) table (each a [`PageRoute`] with the
/// default transition), then
/// [`on_generate_route`](Self::on_generate_route), then
/// [`on_unknown_route`](Self::on_unknown_route).
#[derive(Clone, Default)]
pub struct Navigator {
    initial_routes: Vec<Rc<dyn Route>>,
    initial_route_name: Option<String>,
    routes: HashMap<String, NamedPageBuilder>,
    on_generate_route: Option<RouteFactory>,
    on_unknown_route: Option<RouteFactory>,
    observers: Vec<Rc<dyn NavigatorObserver>>,
}

impl fmt::Debug for Navigator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Navigator")
            .field("initial_routes", &self.initial_routes.len())
            .field("initial_route_name", &self.initial_route_name)
            .field("routes", &self.routes.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Navigator {
    /// A navigator with no routes yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an initial route, above those added before.
    #[must_use]
    pub fn initial_route(mut self, route: impl Route) -> Self {
        self.initial_routes.push(Rc::new(route));
        self
    }

    /// Starts with the named route `name` when no initial route was given.
    #[must_use]
    pub fn initial_route_name(mut self, name: impl Into<String>) -> Self {
        self.initial_route_name = Some(name.into());
        self
    }

    /// Adds a named route to the routes table.
    #[must_use]
    pub fn route(
        mut self,
        name: impl Into<String>,
        builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static,
    ) -> Self {
        self.routes.insert(name.into(), Rc::new(builder));
        self
    }

    /// Sets the factory for named routes not in the table.
    #[must_use]
    pub fn on_generate_route(
        mut self,
        f: impl Fn(&RouteSettings) -> Option<Rc<dyn Route>> + 'static,
    ) -> Self {
        self.on_generate_route = Some(Rc::new(f));
        self
    }

    /// Sets the factory used when no other one makes the route.
    #[must_use]
    pub fn on_unknown_route(mut self, f: impl Fn(&RouteSettings) -> Option<Rc<dyn Route>> + 'static) -> Self {
        self.on_unknown_route = Some(Rc::new(f));
        self
    }

    /// Adds an observer.
    #[must_use]
    pub fn observer(mut self, observer: impl NavigatorObserver + 'static) -> Self {
        self.observers.push(Rc::new(observer));
        self
    }

    /// The nearest navigator above the element being built. Flutter's
    /// `Navigator.maybeOf(context)`.
    pub fn of(cx: &BuildCx<'_>) -> Option<NavigatorHandle> {
        Self::of_element(cx, cx.element())
    }

    /// The nearest navigator above `element`, or `element` itself.
    pub fn of_element(cx: &impl OwnerContext, element: ElementId) -> Option<NavigatorHandle> {
        let owner = owner_of(cx);
        let mut current = Some(element);
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<Navigator>) {
                return Some(NavigatorHandle { element: e });
            }
            current = owner.parent(e);
        }
        None
    }

    /// Resolves a named route: table, `on_generate_route`,
    /// `on_unknown_route`.
    fn resolve(&self, settings: &RouteSettings) -> Option<Rc<dyn Route>> {
        if let Some(name) = &settings.name
            && let Some(builder) = self.routes.get(name)
        {
            let builder = Rc::clone(builder);
            let route = PageRoute::new(move |cx| builder(cx)).settings(settings.clone());
            return Some(Rc::new(route));
        }
        if let Some(f) = &self.on_generate_route
            && let Some(route) = f(settings)
        {
            return Some(route);
        }
        self.on_unknown_route.as_ref().and_then(|f| f(settings))
    }
}

// ---------------------------------------------------------------------------
// State.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lifecycle {
    /// Animating in.
    Pushing,
    /// Shown.
    Idle,
    /// Animating out after a pop.
    Popping,
    /// Replaced or removed; disposed when `dispose_after` finishes pushing.
    Doomed,
}

struct RouteEntry {
    id: RouteId,
    route: Rc<dyn Route>,
    controller: AnimationController,
    lifecycle: Lifecycle,
    on_result: Option<RouteResultCallback>,
    barrier: OverlayEntryId,
    scope: OverlayEntryId,
    focus: FocusHandle,
    dispose_after: Option<RouteId>,
}

impl RouteEntry {
    fn is_active(&self) -> bool {
        matches!(self.lifecycle, Lifecycle::Pushing | Lifecycle::Idle)
    }

    fn reference(&self) -> RouteRef {
        RouteRef {
            id: self.id,
            settings: self.route.settings(),
        }
    }
}

/// A deferred call, run once the navigator's state is back in its element.
type Effect = Box<dyn FnOnce(&mut EventCx<'_>)>;

/// The state of a [`Navigator`]: its routes, bottom first.
pub struct NavigatorState {
    entries: Vec<RouteEntry>,
    overlay_key: GlobalKey,
    initial_overlay: Vec<OverlayEntry>,
    /// Whether a user gesture (a back swipe) drives the routes.
    user_gesture: bool,
}

impl fmt::Debug for NavigatorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NavigatorState")
            .field(
                "routes",
                &self
                    .entries
                    .iter()
                    .map(|e| (e.id, e.lifecycle))
                    .collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

/// What a route's scope and barrier read from the navigator.
#[derive(Clone)]
pub(crate) struct RouteSnapshot {
    pub(crate) route: Rc<dyn Route>,
    pub(crate) animation: f64,
    pub(crate) secondary: f64,
    pub(crate) is_current: bool,
    pub(crate) is_active: bool,
    pub(crate) popping: bool,
    pub(crate) focus: FocusHandle,
}

/// The navigator's state while an operation runs, with the owner.
struct NavCx<'a> {
    owner: &'a mut BuildOwner,
    nav: ElementId,
    effects: Vec<Effect>,
}

impl NavCx<'_> {
    fn overlay(&self, state: &NavigatorState) -> Option<OverlayHandle> {
        let element = self.owner.element_for(&state.overlay_key)?;
        Overlay::of_element(self.owner, element)
    }

    fn widget(&self) -> Option<Navigator> {
        self.owner.widget(self.nav)?.downcast_ref::<Navigator>().cloned()
    }

    fn observers(&self) -> Vec<Rc<dyn NavigatorObserver>> {
        let mut observers = self.widget().map(|w| w.observers).unwrap_or_default();
        if let Some(controller) = crate::heroes::HeroControllerScope::for_navigator(self.owner, self.nav) {
            observers.push(Rc::new(controller));
        }
        observers
    }

    fn effect(&mut self, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
        self.effects.push(Box::new(f));
    }

    fn notify(&mut self, f: impl Fn(&dyn NavigatorObserver, &mut EventCx<'_>) + 'static) {
        let observers = self.observers();
        if observers.is_empty() {
            return;
        }
        let nav = self.nav;
        self.effect(move |cx| {
            let outer = cx.owner_mut().heroes.notifying.replace(nav);
            for observer in &observers {
                f(observer.as_ref(), cx);
            }
            cx.owner_mut().heroes.notifying = outer;
        });
    }

    fn deliver(&mut self, callback: Option<RouteResultCallback>, result: RouteResult) {
        if let Some(callback) = callback {
            self.effect(move |cx| callback(cx, result));
        }
    }

    /// Focuses `scope` after the next build, when its widget is attached.
    fn focus_after_build(&mut self, scope: FocusHandle) {
        self.owner
            .add_post_build_callback(move |cx| scope.request_focus(cx));
    }
}

/// Runs `f` on the navigator state of `nav` taken out of its element, then
/// puts it back and runs the effects `f` queued.
fn with_navigator<R>(
    owner: &mut BuildOwner,
    nav: ElementId,
    f: impl FnOnce(&mut NavigatorState, &mut NavCx<'_>) -> R,
) -> Option<R> {
    let node = owner.elements.get_mut(nav)?;
    let ElementKind::Stateful { state, .. } = &mut node.kind else {
        return None;
    };
    let mut taken = state.take()?;
    let result = match taken.as_any_mut().downcast_mut::<NavigatorState>() {
        Some(navigator) => {
            let mut ncx = NavCx {
                owner: &mut *owner,
                nav,
                effects: Vec::new(),
            };
            let result = f(navigator, &mut ncx);
            Some((result, ncx.effects))
        }
        None => None,
    };
    owner.put_state(nav, taken);
    let (result, effects) = result?;
    for effect in effects {
        effect(&mut EventCx::new(owner));
    }
    Some(result)
}

impl NavigatorState {
    fn top_active(&self) -> Option<usize> {
        self.entries.iter().rposition(RouteEntry::is_active)
    }

    fn active_count(&self) -> usize {
        self.entries.iter().filter(|e| e.is_active()).count()
    }

    fn index_of(&self, id: RouteId) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    /// The values a route's scope and barrier show.
    pub(crate) fn snapshot(&self, id: RouteId) -> Option<RouteSnapshot> {
        let index = self.index_of(id)?;
        let entry = &self.entries[index];
        let secondary = self.entries[index + 1..]
            .iter()
            .find(|e| e.lifecycle != Lifecycle::Doomed)
            .filter(|next| {
                entry.route.can_transition_to(&*next.route) && next.route.can_transition_from(&*entry.route)
            })
            .map_or(0.0, |next| next.controller.value());
        Some(RouteSnapshot {
            route: Rc::clone(&entry.route),
            animation: entry.controller.value(),
            secondary,
            is_current: self.top_active() == Some(index),
            is_active: entry.is_active(),
            popping: entry.lifecycle == Lifecycle::Popping,
            focus: entry.focus,
        })
    }

    /// Creates the entry for `route` and its overlay entries (returned, not
    /// inserted).
    fn new_entry(
        ncx: &mut NavCx<'_>,
        route: Rc<dyn Route>,
        on_result: Option<RouteResultCallback>,
        animated: bool,
    ) -> (RouteEntry, [OverlayEntry; 2]) {
        let id = RouteId::next();
        let nav = ncx.nav;
        let mut controller = AnimationController::new(route.transition_duration())
            .with_reverse_duration(route.reverse_transition_duration());
        let lifecycle = if animated {
            controller.forward(Some(0.0));
            Lifecycle::Pushing
        } else {
            controller.set_value(1.0);
            Lifecycle::Idle
        };
        let focus_id = ncx.owner.focus.create(Some(nav), true);
        if let Some(data) = ncx.owner.focus.data_mut(focus_id) {
            data.debug_label = Some(format!("route scope {:?}", route.settings().name));
        }
        let barrier = OverlayEntry::new(move |_| {
            RouteBarrier {
                navigator: nav,
                route: id,
            }
            .into_widget()
        })
        .opaque(!animated && route.opaque());
        let scope = OverlayEntry::new(move |_| {
            ModalScope {
                navigator: nav,
                route: id,
            }
            .into_widget()
        })
        .maintain_state(route.maintain_state());
        let entry = RouteEntry {
            id,
            route,
            controller,
            lifecycle,
            on_result,
            barrier: barrier.id(),
            scope: scope.id(),
            focus: FocusHandle(focus_id),
            dispose_after: None,
        };
        (entry, [barrier, scope])
    }

    /// Puts overlay entries on top of the overlay, or into the initial
    /// entries while the overlay is not built yet.
    fn insert_overlay_entries(&mut self, ncx: &mut NavCx<'_>, entries: [OverlayEntry; 2]) {
        match ncx.overlay(self) {
            Some(overlay) => overlay.insert_all(ncx.owner, entries.into()),
            None => self.initial_overlay.extend(entries),
        }
    }

    /// Asks the overlay to rebuild the barrier and scope of the routes at
    /// `indices`.
    fn mark_routes(&self, ncx: &mut NavCx<'_>, indices: impl IntoIterator<Item = usize>) {
        let Some(overlay) = ncx.overlay(self) else {
            return;
        };
        for index in indices {
            if let Some(entry) = self.entries.get(index) {
                overlay.mark_needs_build(ncx.owner, entry.barrier);
                overlay.mark_needs_build(ncx.owner, entry.scope);
            }
        }
    }

    /// Rebuilds every route whose values may have changed in an operation.
    fn mark_all(&self, ncx: &mut NavCx<'_>) {
        self.mark_routes(ncx, 0..self.entries.len());
        ncx.owner.start_ticker(ncx.nav);
    }

    fn push(
        &mut self,
        ncx: &mut NavCx<'_>,
        route: Rc<dyn Route>,
        on_result: Option<RouteResultCallback>,
    ) -> RouteId {
        let previous = self.top_active().map(|i| self.entries[i].reference());
        let (entry, overlay_entries) = Self::new_entry(ncx, route, on_result, true);
        let id = entry.id;
        let reference = entry.reference();
        ncx.focus_after_build(entry.focus);
        self.entries.push(entry);
        self.insert_overlay_entries(ncx, overlay_entries);
        self.mark_all(ncx);
        ncx.notify(move |o, cx| o.did_push(cx, &reference, previous.as_ref()));
        id
    }

    fn pop(&mut self, ncx: &mut NavCx<'_>, result: RouteResult) -> Option<RouteId> {
        let index = self.top_active()?;
        if self.active_count() < 2 {
            return None;
        }
        let entry = &mut self.entries[index];
        entry.lifecycle = Lifecycle::Popping;
        entry.controller.reverse(None);
        let popped = entry.reference();
        let id = entry.id;
        let barrier = entry.barrier;
        let callback = entry.on_result.take();
        if let Some(overlay) = ncx.overlay(self) {
            overlay.set_opaque(ncx.owner, barrier, false);
        }
        ncx.deliver(callback, result);
        let below = self
            .top_active()
            .map(|i| (self.entries[i].reference(), self.entries[i].focus));
        if let Some((_, focus)) = &below {
            ncx.focus_after_build(*focus);
        }
        self.mark_all(ncx);
        let previous = below.map(|(r, _)| r);
        ncx.notify(move |o, cx| o.did_pop(cx, &popped, previous.as_ref()));
        Some(id)
    }

    /// Marks the route at `index` doomed: it stays visible until the route
    /// `until` finished pushing, then it is disposed. Its callback gets
    /// `result` now.
    fn doom(&mut self, ncx: &mut NavCx<'_>, index: usize, until: RouteId, result: RouteResult) {
        let entry = &mut self.entries[index];
        entry.lifecycle = Lifecycle::Doomed;
        entry.dispose_after = Some(until);
        let callback = entry.on_result.take();
        ncx.deliver(callback, result);
    }

    fn push_replacement(
        &mut self,
        ncx: &mut NavCx<'_>,
        route: Rc<dyn Route>,
        on_result: Option<RouteResultCallback>,
        result: RouteResult,
    ) -> RouteId {
        let Some(old_index) = self.top_active() else {
            return self.push(ncx, route, on_result);
        };
        let old = self.entries[old_index].reference();
        let (entry, overlay_entries) = Self::new_entry(ncx, route, on_result, true);
        let id = entry.id;
        let reference = entry.reference();
        ncx.focus_after_build(entry.focus);
        self.doom(ncx, old_index, id, result);
        self.entries.push(entry);
        self.insert_overlay_entries(ncx, overlay_entries);
        self.mark_all(ncx);
        ncx.notify(move |o, cx| o.did_replace(cx, Some(&reference), Some(&old)));
        id
    }

    fn push_and_remove_until(
        &mut self,
        ncx: &mut NavCx<'_>,
        route: Rc<dyn Route>,
        on_result: Option<RouteResultCallback>,
        predicate: &dyn Fn(&RouteRef) -> bool,
    ) -> RouteId {
        let id = self.push(ncx, route, on_result);
        let mut index = self.entries.len() - 1;
        while index > 0 {
            index -= 1;
            let entry = &self.entries[index];
            if !entry.is_active() {
                continue;
            }
            let reference = entry.reference();
            if predicate(&reference) {
                break;
            }
            self.doom(ncx, index, id, None);
            let previous = self.entries[..index]
                .iter()
                .rev()
                .find(|e| e.is_active())
                .map(RouteEntry::reference);
            ncx.notify(move |o, cx| o.did_remove(cx, &reference, previous.as_ref()));
        }
        id
    }

    fn remove_route(&mut self, ncx: &mut NavCx<'_>, id: RouteId) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        if !self.entries[index].is_active() || self.active_count() < 2 {
            return false;
        }
        let was_current = self.top_active() == Some(index);
        let reference = self.entries[index].reference();
        let callback = self.entries[index].on_result.take();
        ncx.deliver(callback, None);
        self.dispose(ncx, index);
        let previous = self.entries[..index]
            .iter()
            .rev()
            .find(|e| e.is_active())
            .map(|e| (e.reference(), e.focus));
        if was_current && let Some((_, focus)) = &previous {
            ncx.focus_after_build(*focus);
        }
        self.mark_all(ncx);
        let previous = previous.map(|(r, _)| r);
        ncx.notify(move |o, cx| o.did_remove(cx, &reference, previous.as_ref()));
        true
    }

    /// Removes the route at `index` and its overlay entries now.
    fn dispose(&mut self, ncx: &mut NavCx<'_>, index: usize) {
        let entry = self.entries.remove(index);
        if let Some(overlay) = ncx.overlay(self) {
            overlay.remove(ncx.owner, entry.barrier);
            overlay.remove(ncx.owner, entry.scope);
        } else {
            self.initial_overlay
                .retain(|e| e.id() != entry.barrier && e.id() != entry.scope);
        }
        // The focus node goes once the scope widget is unmounted.
        let focus = entry.focus;
        ncx.owner.add_post_build_callback(move |cx| {
            cx.owner_mut().focus.remove(focus.0);
        });
    }

    /// Advances every route animation to `elapsed` and finishes the routes
    /// that completed. Returns whether any animation still runs.
    fn tick(&mut self, ncx: &mut NavCx<'_>, elapsed: Duration) -> bool {
        let mut animating = false;
        let mut changed = Vec::new();
        for (i, entry) in self.entries.iter_mut().enumerate() {
            if !entry.controller.is_animating() {
                continue;
            }
            let result = entry.controller.tick(elapsed);
            animating |= result.animating;
            if result.changed || result.status_changed.is_some() {
                changed.push(i);
            }
        }
        // Routes whose value changed rebuild, and so does the route below
        // each (its secondary animation).
        let mut marked: Vec<usize> = changed.iter().flat_map(|&i| [i.saturating_sub(1), i]).collect();
        marked.dedup();
        self.mark_routes(ncx, marked);
        self.finish_transitions(ncx);
        if crate::heroes::has_flights(ncx.owner, ncx.nav) {
            let nav = ncx.nav;
            ncx.effect(move |cx| crate::heroes::tick_flights(cx.owner_mut(), nav));
        }
        animating
    }

    /// Settles routes whose push or pop animation ended.
    fn finish_transitions(&mut self, ncx: &mut NavCx<'_>) {
        let overlay = ncx.overlay(self);
        let mut pushed = Vec::new();
        for entry in &mut self.entries {
            if entry.lifecycle == Lifecycle::Pushing && entry.controller.is_completed() {
                entry.lifecycle = Lifecycle::Idle;
                pushed.push(entry.id);
                if let Some(overlay) = overlay {
                    overlay.set_opaque(ncx.owner, entry.barrier, entry.route.opaque());
                }
            }
        }
        let mut index = self.entries.len();
        while index > 0 {
            index -= 1;
            let entry = &self.entries[index];
            let done_popping = entry.lifecycle == Lifecycle::Popping && entry.controller.is_dismissed();
            let replaced = entry.lifecycle == Lifecycle::Doomed
                && entry
                    .dispose_after
                    .is_none_or(|id| pushed.contains(&id) || self.index_of(id).is_none());
            if done_popping || replaced {
                self.dispose(ncx, index);
            }
        }
    }
}

impl StatefulWidget for Navigator {
    type State = NavigatorState;

    fn create_state(&self) -> NavigatorState {
        NavigatorState {
            entries: Vec::new(),
            overlay_key: GlobalKey::new(),
            initial_overlay: Vec::new(),
            user_gesture: false,
        }
    }
}

impl State<Navigator> for NavigatorState {
    fn init_state(&mut self, widget: &Navigator, cx: &mut BuildCx<'_>) {
        let mut routes = widget.initial_routes.clone();
        if routes.is_empty() {
            let name = widget
                .initial_route_name
                .clone()
                .unwrap_or_else(|| "/".to_owned());
            if let Some(route) = widget.resolve(&RouteSettings::named(name)) {
                routes.push(route);
            }
        }
        let nav = cx.element();
        let mut ncx = NavCx {
            owner: owner_of_mut(cx),
            nav,
            effects: Vec::new(),
        };
        let mut last_focus = None;
        for route in routes {
            let (entry, overlay_entries) = Self::new_entry(&mut ncx, route, None, false);
            let previous = self.entries.last().map(RouteEntry::reference);
            let reference = entry.reference();
            ncx.notify(move |o, cx| o.did_push(cx, &reference, previous.as_ref()));
            last_focus = Some(entry.focus);
            self.entries.push(entry);
            self.initial_overlay.extend(overlay_entries);
        }
        if let Some(focus) = last_focus {
            ncx.focus_after_build(focus);
        }
        for effect in std::mem::take(&mut ncx.effects) {
            ncx.owner.add_post_build_callback(effect);
        }
    }

    fn on_tick(&mut self, _widget: &Navigator, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let nav = cx.element();
        let owner = owner_of_mut(cx);
        let mut ncx = NavCx {
            owner,
            nav,
            effects: Vec::new(),
        };
        let animating = self.tick(&mut ncx, elapsed);
        let effects = std::mem::take(&mut ncx.effects);
        if !animating {
            ncx.owner.stop_ticker(nav);
        }
        for effect in effects {
            ncx.owner.add_post_build_callback(effect);
        }
    }

    fn build(&mut self, _widget: &Navigator, _cx: &mut BuildCx<'_>) -> Widget {
        Overlay::new(self.initial_overlay.clone()).with_key(self.overlay_key)
    }
}

// ---------------------------------------------------------------------------
// The handle.

/// A copyable handle to a mounted [`Navigator`]: Flutter's
/// `NavigatorState` API. Get one with [`Navigator::of`].
///
/// Operations run at once (callbacks and observers included) and show from
/// the next frame. They do nothing when the navigator is gone, or while
/// its own state is in use (inside a navigator observer or result callback
/// they work, since those run after the operation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NavigatorHandle {
    element: ElementId,
}

impl NavigatorHandle {
    /// The navigator's element.
    pub fn element(&self) -> ElementId {
        self.element
    }

    /// Notes that a user gesture (a back swipe) started driving the
    /// routes, Flutter's `NavigatorState.didStartUserGesture`. Hero flights
    /// of pops made meanwhile only fly heroes with
    /// `transition_on_user_gestures`.
    pub fn did_start_user_gesture(&self, cx: &mut impl OwnerContext) {
        owner_of_mut(cx).with_state_mut::<NavigatorState, _>(self.element, |s| s.user_gesture = true);
    }

    /// Notes that the user gesture ended, Flutter's
    /// `NavigatorState.didStopUserGesture`.
    pub fn did_stop_user_gesture(&self, cx: &mut impl OwnerContext) {
        owner_of_mut(cx).with_state_mut::<NavigatorState, _>(self.element, |s| s.user_gesture = false);
    }

    /// Whether a user gesture drives the routes.
    pub fn is_user_gesture_in_progress(&self, cx: &impl OwnerContext) -> bool {
        user_gesture_in_progress(owner_of(cx), self.element)
    }

    fn run<R>(
        self,
        cx: &mut impl OwnerContext,
        f: impl FnOnce(&mut NavigatorState, &mut NavCx<'_>) -> R,
    ) -> Option<R> {
        with_navigator(owner_of_mut(cx), self.element, f)
    }

    fn read<R>(self, cx: &impl OwnerContext, f: impl FnOnce(&NavigatorState) -> R) -> Option<R> {
        owner_of(cx).with_state::<NavigatorState, _>(self.element, f)
    }

    /// Pushes `route` on top, animating it in. `on_result` gets the result
    /// when the route is popped. Flutter's `push`.
    pub fn push(
        &self,
        cx: &mut impl OwnerContext,
        route: impl Route,
        on_result: Option<RouteResultCallback>,
    ) -> Option<RouteId> {
        self.push_rc(cx, Rc::new(route), on_result)
    }

    /// [`push`](Self::push) for a shared route.
    pub fn push_rc(
        &self,
        cx: &mut impl OwnerContext,
        route: Rc<dyn Route>,
        on_result: Option<RouteResultCallback>,
    ) -> Option<RouteId> {
        self.run(cx, |s, ncx| s.push(ncx, route, on_result))
    }

    /// Pushes the named route `name` with `arguments`. `None` when no
    /// factory makes it. Flutter's `pushNamed`.
    pub fn push_named(
        &self,
        cx: &mut impl OwnerContext,
        name: &str,
        arguments: Option<Rc<dyn Any>>,
        on_result: Option<RouteResultCallback>,
    ) -> Option<RouteId> {
        let route = self.resolve(cx, name, arguments)?;
        self.push_rc(cx, route, on_result)
    }

    fn resolve(
        self,
        cx: &impl OwnerContext,
        name: &str,
        arguments: Option<Rc<dyn Any>>,
    ) -> Option<Rc<dyn Route>> {
        let navigator = owner_of(cx).widget(self.element)?.downcast_ref::<Navigator>()?;
        let settings = RouteSettings {
            name: Some(name.to_owned()),
            arguments,
        };
        navigator.resolve(&settings)
    }

    /// Replaces the top route with `route`: the new route animates in, and
    /// the old one, whose callback gets `result` now, goes once it is
    /// covered. Flutter's `pushReplacement`.
    pub fn push_replacement(
        &self,
        cx: &mut impl OwnerContext,
        route: impl Route,
        on_result: Option<RouteResultCallback>,
        result: RouteResult,
    ) -> Option<RouteId> {
        let route: Rc<dyn Route> = Rc::new(route);
        self.run(cx, |s, ncx| s.push_replacement(ncx, route, on_result, result))
    }

    /// [`push_replacement`](Self::push_replacement) of a named route.
    pub fn push_replacement_named(
        &self,
        cx: &mut impl OwnerContext,
        name: &str,
        arguments: Option<Rc<dyn Any>>,
        on_result: Option<RouteResultCallback>,
    ) -> Option<RouteId> {
        let route = self.resolve(cx, name, arguments)?;
        self.run(cx, |s, ncx| s.push_replacement(ncx, route, on_result, None))
    }

    /// Pushes `route`, then removes the routes below it down to the first
    /// one `predicate` accepts. Flutter's `pushAndRemoveUntil`.
    pub fn push_and_remove_until(
        &self,
        cx: &mut impl OwnerContext,
        route: impl Route,
        on_result: Option<RouteResultCallback>,
        predicate: impl Fn(&RouteRef) -> bool,
    ) -> Option<RouteId> {
        let route: Rc<dyn Route> = Rc::new(route);
        self.run(cx, |s, ncx| {
            s.push_and_remove_until(ncx, route, on_result, &predicate)
        })
    }

    /// Pops the top route with no result. See [`pop_with`](Self::pop_with).
    pub fn pop(&self, cx: &mut impl OwnerContext) -> bool {
        self.pop_result(cx, None)
    }

    /// Pops the top route, handing `result` to its callback. Refuses (and
    /// returns false) when it is the only route, where Flutter would leave
    /// the navigator empty. Ignores [`PopScope`] vetoes, as Flutter's
    /// `pop` does, but tells them with `on_pop_invoked(true)`.
    pub fn pop_with(&self, cx: &mut impl OwnerContext, result: impl Any) -> bool {
        self.pop_result(cx, Some(Rc::new(result)))
    }

    /// [`pop_with`](Self::pop_with) taking the result as a [`RouteResult`].
    pub fn pop_result(&self, cx: &mut impl OwnerContext, result: RouteResult) -> bool {
        let scope = self.current_scope(cx);
        let popped = self.run(cx, |s, ncx| s.pop(ncx, result)).flatten().is_some();
        if popped && let Some(scope) = scope {
            for pop_scope in pop_scopes(owner_of(cx), scope) {
                if let Some(f) = &pop_scope.on_pop_invoked {
                    f(&mut EventCx::new(owner_of_mut(cx)), true);
                }
            }
        }
        popped
    }

    /// Pops the top route unless something vetoes it. Flutter's
    /// `maybePop`. A [`PopScope`] with `can_pop` false in the top route, or
    /// a [`WillPopScope`] answering false, vetoes: `on_pop_invoked(false)`
    /// runs and this returns true (handled). With a single route and no
    /// veto it returns false, so an enclosing handler may act.
    pub fn maybe_pop(&self, cx: &mut impl OwnerContext) -> bool {
        if let Some(scope) = self.current_scope(cx) {
            let scopes = pop_scopes(owner_of(cx), scope);
            if scopes.iter().any(|p| !p.can_pop) {
                for pop_scope in &scopes {
                    if let Some(f) = &pop_scope.on_pop_invoked {
                        f(&mut EventCx::new(owner_of_mut(cx)), false);
                    }
                }
                return true;
            }
            for will_pop in will_pop_scopes(owner_of(cx), scope) {
                if !(will_pop.on_will_pop)(&mut EventCx::new(owner_of_mut(cx))) {
                    return true;
                }
            }
        }
        if !self.can_pop(cx) {
            return false;
        }
        self.pop(cx);
        true
    }

    /// Pops routes until `predicate` accepts the top one (or one route is
    /// left). Flutter's `popUntil`.
    pub fn pop_until(&self, cx: &mut impl OwnerContext, predicate: impl Fn(&RouteRef) -> bool) {
        loop {
            let top = self
                .read(cx, |s| s.top_active().map(|i| s.entries[i].reference()))
                .flatten();
            match top {
                Some(top) if !predicate(&top) => {
                    if !self.pop(cx) {
                        return;
                    }
                }
                _ => return,
            }
        }
    }

    /// Removes the route `id` at once, without animation. Flutter's
    /// `removeRoute`. Refuses to remove the last route.
    pub fn remove_route(&self, cx: &mut impl OwnerContext, id: RouteId) -> bool {
        self.run(cx, |s, ncx| s.remove_route(ncx, id)).unwrap_or(false)
    }

    /// Whether a pop would succeed: more than one route is active.
    pub fn can_pop(&self, cx: &impl OwnerContext) -> bool {
        self.read(cx, |s| s.active_count() > 1).unwrap_or(false)
    }

    /// The active routes, bottom first (popping and replaced routes left
    /// out).
    pub fn routes(&self, cx: &impl OwnerContext) -> Vec<RouteRef> {
        self.read(cx, |s| {
            s.entries
                .iter()
                .filter(|e| e.is_active())
                .map(RouteEntry::reference)
                .collect()
        })
        .unwrap_or_default()
    }

    /// The top active route.
    pub fn current(&self, cx: &impl OwnerContext) -> Option<RouteRef> {
        self.routes(cx).pop()
    }

    /// The overlay the navigator shows its routes in.
    pub fn overlay(&self, cx: &impl OwnerContext) -> Option<OverlayHandle> {
        let owner = owner_of(cx);
        let key = owner.with_state::<NavigatorState, _>(self.element, |s| s.overlay_key)?;
        Overlay::of_element(owner, owner.element_for(&key)?)
    }

    /// The scope element of the top active route.
    fn current_scope(self, cx: &impl OwnerContext) -> Option<ElementId> {
        let scope = self
            .read(cx, |s| s.top_active().map(|i| s.entries[i].scope))
            .flatten()?;
        let overlay = self.overlay(cx)?;
        crate::overlay::entry_element(owner_of(cx), overlay.element(), scope)
    }
}

/// The [`PopScope`]s inside the element `scope`.
fn pop_scopes(owner: &BuildOwner, scope: ElementId) -> Vec<PopScope> {
    owner
        .descendants(scope)
        .into_iter()
        .filter_map(|e| owner.widget(e)?.downcast_ref::<PopScope>().cloned())
        .collect()
}

/// The [`WillPopScope`]s inside the element `scope`.
fn will_pop_scopes(owner: &BuildOwner, scope: ElementId) -> Vec<WillPopScope> {
    owner
        .descendants(scope)
        .into_iter()
        .filter_map(|e| owner.widget(e)?.downcast_ref::<WillPopScope>().cloned())
        .collect()
}

// ---------------------------------------------------------------------------
// PopScope and WillPopScope.

/// Called with whether a pop happened.
pub type PopInvokedCallback = Rc<dyn Fn(&mut EventCx<'_>, bool)>;

/// Lets its route veto [`NavigatorHandle::maybe_pop`] (the Escape key and
/// barrier taps go through it). Flutter's `PopScope`.
#[derive(Clone)]
pub struct PopScope {
    /// Whether the route may be popped by `maybe_pop`.
    pub can_pop: bool,
    /// Called after a pop attempt with whether the route was popped.
    pub on_pop_invoked: Option<PopInvokedCallback>,
    /// The child.
    pub child: Widget,
}

impl PopScope {
    /// A pop scope around `child`.
    pub fn new<M>(can_pop: bool, child: impl IntoWidget<M>) -> Self {
        Self {
            can_pop,
            on_pop_invoked: None,
            child: child.into_widget(),
        }
    }

    /// Sets the pop callback.
    #[must_use]
    pub fn on_pop_invoked(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_pop_invoked = Some(Rc::new(f));
        self
    }
}

impl fmt::Debug for PopScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopScope")
            .field("can_pop", &self.can_pop)
            .finish_non_exhaustive()
    }
}

impl StatelessWidget for PopScope {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.child.clone()
    }
}

/// Asks before [`NavigatorHandle::maybe_pop`] pops its route: a false
/// answer vetoes. Flutter's deprecated `WillPopScope`, answering at once
/// instead of with a `Future`.
#[derive(Clone)]
pub struct WillPopScope {
    /// Returns whether the route may pop.
    pub on_will_pop: Rc<dyn Fn(&mut EventCx<'_>) -> bool>,
    /// The child.
    pub child: Widget,
}

impl WillPopScope {
    /// A will-pop scope around `child`.
    pub fn new<M>(
        on_will_pop: impl Fn(&mut EventCx<'_>) -> bool + 'static,
        child: impl IntoWidget<M>,
    ) -> Self {
        Self {
            on_will_pop: Rc::new(on_will_pop),
            child: child.into_widget(),
        }
    }
}

impl fmt::Debug for WillPopScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WillPopScope").finish_non_exhaustive()
    }
}

impl StatelessWidget for WillPopScope {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.child.clone()
    }
}

// ---------------------------------------------------------------------------
// What heroes read.

/// The element of the scope overlay entry of `route` in the navigator
/// `nav`.
pub(crate) fn route_scope_element(owner: &BuildOwner, nav: ElementId, route: RouteId) -> Option<ElementId> {
    let (scope, overlay_key) = owner
        .with_state::<NavigatorState, _>(nav, |s| {
            s.index_of(route).map(|i| (s.entries[i].scope, s.overlay_key))
        })
        .flatten()?;
    let overlay = owner.element_for(&overlay_key)?;
    crate::overlay::entry_element(owner, overlay, scope)
}

/// The page render object (inside the transitions) of a route's scope
/// element.
pub(crate) fn route_page_render(owner: &BuildOwner, scope: ElementId) -> Option<RenderId> {
    // The entry's element holds the scope a few levels down.
    let mut current = Some(scope);
    for _ in 0..8 {
        let e = current?;
        if let Some(key) = owner.with_state::<ModalScopeState, _>(e, |s| s.page_key) {
            return owner.render_object_for(&key);
        }
        current = owner.children(e).first().copied();
    }
    None
}

/// The overlay of the navigator `nav`.
pub(crate) fn navigator_overlay(owner: &BuildOwner, nav: ElementId) -> Option<OverlayHandle> {
    let key = owner.with_state::<NavigatorState, _>(nav, |s| s.overlay_key)?;
    let element = owner.element_for(&key)?;
    Overlay::of_element(owner, element)
}

/// The animation value of `route` and whether it is popping.
pub(crate) fn route_animation(owner: &BuildOwner, nav: ElementId, route: RouteId) -> Option<(f64, bool)> {
    owner
        .with_state::<NavigatorState, _>(nav, |s| {
            s.index_of(route).map(|i| {
                let entry = &s.entries[i];
                (entry.controller.value(), entry.lifecycle == Lifecycle::Popping)
            })
        })
        .flatten()
}

/// Whether a user gesture drives the routes of `nav`.
pub(crate) fn user_gesture_in_progress(owner: &BuildOwner, nav: ElementId) -> bool {
    owner
        .with_state::<NavigatorState, _>(nav, |s| s.user_gesture)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// ModalRoute::of.

/// What a widget inside a route can read about it. See [`ModalRoute::of`].
#[derive(Clone, Debug)]
pub struct ModalRouteData {
    /// The navigator holding the route.
    pub navigator: NavigatorHandle,
    /// The route.
    pub route: RouteId,
    /// The route's settings.
    pub settings: RouteSettings,
    /// The route's animation, 0 to 1.
    pub animation: f64,
    /// The animation of the route above, 0 to 1.
    pub secondary_animation: f64,
    /// Whether the route is the top active route.
    pub is_current: bool,
    /// Whether the route is in the history (not popping or removed).
    pub is_active: bool,
}

impl ModalRouteData {
    fn same_values(&self, other: &Self) -> bool {
        self.route == other.route
            && self.animation == other.animation
            && self.secondary_animation == other.secondary_animation
            && self.is_current == other.is_current
            && self.is_active == other.is_active
    }
}

/// Reads the enclosing route. Flutter's `ModalRoute.of`.
#[derive(Debug)]
pub struct ModalRoute;

impl ModalRoute {
    /// The route around the element being built, rebuilding it when the
    /// route's animation or status changes.
    pub fn of(cx: &mut BuildCx<'_>) -> Option<ModalRouteData> {
        cx.depend_on::<ModalRouteMarker>().map(|m| m.data.clone())
    }
}

/// Carries [`ModalRouteData`] down a route's scope.
#[derive(Debug)]
struct ModalRouteMarker {
    data: ModalRouteData,
    child: Widget,
}

impl InheritedWidget for ModalRouteMarker {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        !self.data.same_values(&old.data)
    }
}

// ---------------------------------------------------------------------------
// The route's overlay widgets.

/// Reads the snapshot of `route` from the navigator `nav`.
fn snapshot(cx: &BuildCx<'_>, nav: ElementId, route: RouteId) -> Option<RouteSnapshot> {
    owner_of(cx)
        .with_state::<NavigatorState, _>(nav, |s| s.snapshot(route))
        .flatten()
}

/// The barrier entry of a route.
#[derive(Debug)]
struct RouteBarrier {
    navigator: ElementId,
    route: RouteId,
}

impl StatelessWidget for RouteBarrier {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let Some(snap) = snapshot(cx, self.navigator, self.route) else {
            return SizedBox::shrink().into_widget();
        };
        let color = snap.route.barrier_color().map(|c| {
            #[allow(clippy::cast_possible_truncation)] // A 0..1 animation value.
            let t = molt_animation::Curve::transform(&molt_animation::curves::EASE, snap.animation) as f32;
            Color::lerp(Color::TRANSPARENT, c, t)
        });
        let barrier = ModalBarrier {
            color,
            dismissible: snap.route.barrier_dismissible(),
            semantics_label: snap.route.barrier_label(),
            on_dismiss: None,
        };
        // Flutter: the barrier lets taps through while the route animates
        // out.
        IgnorePointer {
            ignoring: snap.popping,
            child: Some(barrier.into_widget()),
        }
        .into_widget()
    }
}

/// The scope entry of a route: Flutter's `_ModalScope`.
#[derive(Debug)]
struct ModalScope {
    navigator: ElementId,
    route: RouteId,
}

/// The state of a [`ModalScope`]: the cached page.
#[derive(Debug)]
struct ModalScopeState {
    page: Option<Widget>,
    last: Option<Widget>,
    /// On the page's repaint boundary, inside the transitions: heroes are
    /// measured against it (Flutter's `subtreeContext`).
    page_key: GlobalKey,
}

impl StatefulWidget for ModalScope {
    type State = ModalScopeState;

    fn create_state(&self) -> ModalScopeState {
        ModalScopeState {
            page: None,
            last: None,
            page_key: GlobalKey::new(),
        }
    }
}

impl State<ModalScope> for ModalScopeState {
    fn build(&mut self, widget: &ModalScope, cx: &mut BuildCx<'_>) -> Widget {
        let Some(snap) = snapshot(cx, widget.navigator, widget.route) else {
            return self
                .last
                .clone()
                .unwrap_or_else(|| SizedBox::shrink().into_widget());
        };
        let page = self
            .page
            .get_or_insert_with(|| {
                RoutePage {
                    route: Rc::clone(&snap.route),
                }
                .into_widget()
            })
            .clone();
        let content = IgnorePointer {
            ignoring: snap.popping,
            child: Some(RepaintBoundary::new(page).into_widget().with_key(self.page_key)),
        };
        let transitions =
            snap.route
                .build_transitions(cx, snap.animation, snap.secondary, content.into_widget());
        // Tab stays inside the route, however the scopes around it traverse.
        let focus = FocusScope::new(transitions)
            .focus_node(snap.focus)
            .traversal_edge_behavior(crate::traversal::TraversalEdgeBehavior::ClosedLoop);
        let navigator = NavigatorHandle {
            element: widget.navigator,
        };
        let dismissible = snap.route.barrier_dismissible() && snap.is_current;
        let actions = Actions::new(focus).action::<DismissIntent>(
            CallbackAction::new(move |cx: &mut EventCx<'_>, _: &DismissIntent| {
                navigator.maybe_pop(cx);
            })
            .enabled(dismissible),
        );
        let built = ModalRouteMarker {
            data: ModalRouteData {
                navigator,
                route: widget.route,
                settings: snap.route.settings(),
                animation: snap.animation,
                secondary_animation: snap.secondary,
                is_current: snap.is_current,
                is_active: snap.is_active,
            },
            child: actions.into_widget(),
        }
        .into_widget();
        self.last = Some(built.clone());
        built
    }
}

/// Builds a route's page once.
struct RoutePage {
    route: Rc<dyn Route>,
}

impl fmt::Debug for RoutePage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoutePage").finish_non_exhaustive()
    }
}

impl StatelessWidget for RoutePage {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        self.route.build_page(cx)
    }
}
