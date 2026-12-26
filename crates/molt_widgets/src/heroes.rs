//! [`Hero`] and [`HeroController`]: Flutter's `heroes.dart`.
//!
//! A [`Hero`] marks a widget with a tag. When a route is pushed or popped
//! and both the route going away and the route coming in have a hero with
//! the same tag, the [`HeroController`] flies the hero from its place in
//! one route to its place in the other: an overlay entry on top of the
//! navigator's overlay shows the flight's shuttle (by default the
//! destination hero's child) in a rect that goes from the source hero's
//! rect to the destination hero's rect, while both heroes keep their place
//! in their routes as invisible placeholders of their size.
//!
//! # Installing
//!
//! The controller is a [`NavigatorObserver`]. Either add it to a navigator
//! with [`Navigator::observer`](crate::Navigator::observer), or put a
//! [`HeroControllerScope`] above the navigator: the navigator adds the
//! scope's controller to its observers. As in Flutter, a scope serves only
//! the nearest navigator below it (a navigator nested inside that one does
//! not use it). There is no automatic controller: without one of the two,
//! heroes do not fly (Flutter's `MaterialApp` adds the scope; a design
//! layer's app widget should do the same).
//!
//! # Flights
//!
//! The rects are measured once, when the flight starts, after the frame in
//! which the new route was first laid out: each hero's bounding box
//! relative to its route's page (inside the route's transitions, so a page
//! that slides in does not move the rect), placed in the navigator's
//! overlay as if the page filled it, as Flutter does. The flight's value
//! is the route animation's progress (the pushed route's for a push, the
//! popping route's run backwards for a pop) through
//! [`FAST_OUT_SLOW_IN`](molt_animation::curves::FAST_OUT_SLOW_IN), and the
//! rect is `create_rect_tween(from, to)` at that value, a linear
//! interpolation by default (Flutter's `RectTween`; Material uses a
//! `MaterialRectArcTween`, which a design layer can pass).
//!
//! When the animation finishes, the overlay entry goes away and the hero
//! now on top shows again; the hero underneath keeps its placeholder until
//! the next flight, as in Flutter.
//!
//! # Differences from Flutter
//!
//! - A new push or pop on a navigator ends the flights in progress there
//!   at once instead of diverting them mid-air.
//! - Pops made by a user gesture (between
//!   [`NavigatorHandle::did_start_user_gesture`](crate::NavigatorHandle::did_start_user_gesture)
//!   and its stop) fly only heroes with `transition_on_user_gestures`, and
//!   still follow the route's own animation.
//! - Heroes of nested navigators are not looked into.
//! - Duplicate tags in one route: the first hero in tree order wins
//!   (Flutter asserts).

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use molt_animation::Curve;
use molt_core::{Rect, Size};

use crate::context::{BuildCx, EventCx};
use crate::element::ElementId;
use crate::key::Key;
use crate::navigator::{NavigatorObserver, RouteId, RouteRef};
use crate::overlay::{OverlayEntry, OverlayEntryId};
use crate::owner::BuildOwner;
use crate::widget::{InheritedWidget, IntoWidget, State, StatefulWidget, StatelessWidget, Widget};
use crate::{IgnorePointer, Offstage, Positioned, SizedBox};

/// A rect at a flight value from 0 (the source hero's rect) to 1 (the
/// destination's). Flutter's `Tween<Rect?>`.
pub type RectTween = Rc<dyn Fn(f64) -> Rect>;

/// Makes the rect tween of a flight from the source rect to the destination
/// rect. Flutter's `CreateRectTween`.
pub type CreateRectTween = Rc<dyn Fn(Rect, Rect) -> RectTween>;

/// Which way a hero flies. Flutter's `HeroFlightDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeroFlightDirection {
    /// A route was pushed: from the route below to the new one.
    Push,
    /// A route was popped: from it to the route below.
    Pop,
}

/// Builds what flies: the flight value (curved, 0 to 1), the direction, the
/// source hero's child and the destination hero's child. Flutter's
/// `HeroFlightShuttleBuilder`.
pub type HeroFlightShuttleBuilder =
    Rc<dyn Fn(&mut BuildCx<'_>, f64, HeroFlightDirection, &Widget, &Widget) -> Widget>;

/// Builds what a hero shows in its place while it flies, given its size
/// and child. Flutter's `HeroPlaceholderBuilder`.
pub type HeroPlaceholderBuilder = Rc<dyn Fn(&mut BuildCx<'_>, Size, &Widget) -> Widget>;

/// The linear rect tween, Flutter's default `RectTween`.
pub fn linear_rect_tween(from: Rect, to: Rect) -> RectTween {
    Rc::new(move |t| Rect::lerp(from, to, t))
}

/// Marks its child as a candidate for a hero flight between routes.
/// Flutter's `Hero`. See the [module docs](crate::heroes).
#[derive(Clone)]
pub struct Hero {
    tag: Key,
    child: Widget,
    create_rect_tween: Option<CreateRectTween>,
    flight_shuttle_builder: Option<HeroFlightShuttleBuilder>,
    placeholder_builder: Option<HeroPlaceholderBuilder>,
    transition_on_user_gestures: bool,
}

impl fmt::Debug for Hero {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hero")
            .field("tag", &self.tag)
            .finish_non_exhaustive()
    }
}

impl Hero {
    /// A hero tagged `tag` around `child`.
    pub fn new<M>(tag: Key, child: impl IntoWidget<M>) -> Self {
        Self {
            tag,
            child: child.into_widget(),
            create_rect_tween: None,
            flight_shuttle_builder: None,
            placeholder_builder: None,
            transition_on_user_gestures: false,
        }
    }

    /// The tag.
    pub fn tag(&self) -> &Key {
        &self.tag
    }

    /// The rect tween of flights to this hero (wins over the controller's).
    pub fn create_rect_tween(mut self, f: impl Fn(Rect, Rect) -> RectTween + 'static) -> Self {
        self.create_rect_tween = Some(Rc::new(f));
        self
    }

    /// What flies when this hero is the destination (or the source of a
    /// flight whose destination has none).
    pub fn flight_shuttle_builder(
        mut self,
        f: impl Fn(&mut BuildCx<'_>, f64, HeroFlightDirection, &Widget, &Widget) -> Widget + 'static,
    ) -> Self {
        self.flight_shuttle_builder = Some(Rc::new(f));
        self
    }

    /// What this hero shows in its place during a flight. Default nothing.
    pub fn placeholder_builder(
        mut self,
        f: impl Fn(&mut BuildCx<'_>, Size, &Widget) -> Widget + 'static,
    ) -> Self {
        self.placeholder_builder = Some(Rc::new(f));
        self
    }

    /// Whether the hero flies on pops made by a user gesture.
    pub fn transition_on_user_gestures(mut self, transition: bool) -> Self {
        self.transition_on_user_gestures = transition;
        self
    }
}

/// The state of a [`Hero`]: its placeholder while it flies.
#[derive(Debug, Default)]
pub struct HeroState {
    /// The size kept in place, and whether the child stays mounted
    /// (offstage) meanwhile.
    placeholder: Option<(Size, bool)>,
}

impl HeroState {
    /// Whether the hero is replaced by its placeholder.
    pub fn is_in_flight(&self) -> bool {
        self.placeholder.is_some()
    }
}

impl StatefulWidget for Hero {
    type State = HeroState;

    fn create_state(&self) -> HeroState {
        HeroState::default()
    }
}

impl State<Hero> for HeroState {
    fn build(&mut self, widget: &Hero, cx: &mut BuildCx<'_>) -> Widget {
        // One structure throughout, so the child keeps its state when it
        // stays mounted: a box (the placeholder size), an offstage, the
        // child.
        let Some((size, include_child)) = self.placeholder else {
            return SizedBox::from_options(None, None)
                .child(Offstage::new(false).child(widget.child.clone()))
                .into_widget();
        };
        let inner = match &widget.placeholder_builder {
            Some(builder) => Offstage::new(false).child(builder(cx, size, &widget.child)),
            None if include_child => Offstage::new(true).child(widget.child.clone()),
            None => Offstage::new(true).child(SizedBox::shrink()),
        };
        SizedBox::from_options(Some(size.width), Some(size.height))
            .child(inner)
            .into_widget()
    }
}

/// Flies heroes between routes. Flutter's `HeroController`. Add it to a
/// navigator's observers or put it in a [`HeroControllerScope`].
#[derive(Clone, Default)]
pub struct HeroController {
    create_rect_tween: Option<CreateRectTween>,
}

impl fmt::Debug for HeroController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeroController")
            .field("create_rect_tween", &self.create_rect_tween.is_some())
            .finish()
    }
}

impl HeroController {
    /// A controller flying heroes along straight lines.
    pub fn new() -> Self {
        Self::default()
    }

    /// A controller whose flights use `f` for their rect tween (unless the
    /// destination hero has its own).
    pub fn with_create_rect_tween(f: impl Fn(Rect, Rect) -> RectTween + 'static) -> Self {
        Self {
            create_rect_tween: Some(Rc::new(f)),
        }
    }

    fn record(
        &self,
        cx: &mut EventCx<'_>,
        from: Option<&RouteRef>,
        to: &RouteRef,
        direction: HeroFlightDirection,
    ) {
        let owner = cx.owner_mut();
        let Some(nav) = owner.heroes.notifying else {
            return;
        };
        let Some(from) = from else {
            return;
        };
        end_flights(owner, nav);
        let user_gesture = crate::navigator::user_gesture_in_progress(owner, nav);
        let (from_route, to_route) = (from.id, to.id);
        owner.heroes.pending.push(PendingTransition {
            nav,
            from_route,
            to_route,
            direction,
            user_gesture,
            create_rect_tween: self.create_rect_tween.clone(),
            attempts: 0,
        });
    }
}

impl NavigatorObserver for HeroController {
    fn did_push(&self, cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        self.record(cx, previous, route, HeroFlightDirection::Push);
    }

    fn did_pop(&self, cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        // `route` is the popped one, flying to `previous`.
        if let Some(previous) = previous {
            self.record(cx, Some(route), previous, HeroFlightDirection::Pop);
        }
    }
}

/// Provides a [`HeroController`] to the nearest [`Navigator`](crate::Navigator)
/// below. Flutter's `HeroControllerScope`.
#[derive(Clone, Debug)]
pub struct HeroControllerScope {
    controller: Option<HeroController>,
    child: Widget,
}

impl HeroControllerScope {
    /// Gives `controller` to the navigator below.
    pub fn new<M>(controller: HeroController, child: impl IntoWidget<M>) -> Self {
        Self {
            controller: Some(controller),
            child: child.into_widget(),
        }
    }

    /// Gives no controller to the navigator below (Flutter's
    /// `HeroControllerScope.none`), shadowing one further up.
    pub fn none<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            controller: None,
            child: child.into_widget(),
        }
    }

    /// The controller the scope nearest above `nav` gives it, if that
    /// scope is not above another navigator first.
    pub(crate) fn for_navigator(owner: &BuildOwner, nav: ElementId) -> Option<HeroController> {
        let mut current = owner.parent(nav);
        while let Some(e) = current {
            let widget = owner.widget(e)?;
            if widget.downcast_ref::<crate::Navigator>().is_some() {
                return None;
            }
            if let Some(scope) = widget.downcast_ref::<Self>() {
                return scope.controller.clone();
            }
            current = owner.parent(e);
        }
        None
    }
}

impl InheritedWidget for HeroControllerScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, _old: &Self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// The registry.

/// A push or pop waiting for the new layout to measure its heroes.
struct PendingTransition {
    nav: ElementId,
    from_route: RouteId,
    to_route: RouteId,
    direction: HeroFlightDirection,
    user_gesture: bool,
    create_rect_tween: Option<CreateRectTween>,
    attempts: u32,
}

/// A hero in the air.
struct Flight {
    nav: ElementId,
    /// The route whose animation drives the flight.
    route: RouteId,
    direction: HeroFlightDirection,
    from_hero: ElementId,
    to_hero: ElementId,
    tween: RectTween,
    shuttle: Option<HeroFlightShuttleBuilder>,
    from_child: Widget,
    to_child: Widget,
    entry: OverlayEntryId,
}

/// The owner's hero flights.
#[derive(Default)]
pub(crate) struct HeroRegistry {
    /// The navigator whose observers are being notified.
    pub(crate) notifying: Option<ElementId>,
    pending: Vec<PendingTransition>,
    flights: HashMap<u64, Flight>,
    next_flight: u64,
}

impl fmt::Debug for HeroRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeroRegistry")
            .field("pending", &self.pending.len())
            .field("flights", &self.flights.len())
            .finish_non_exhaustive()
    }
}

/// How many frames a transition waits for its routes to be laid out.
const MAX_ATTEMPTS: u32 = 4;

impl BuildOwner {
    /// Starts the flights of transitions whose routes are laid out. Runs
    /// after each layout round; returns whether it changed anything.
    pub(crate) fn heroes_after_layout(&mut self) -> bool {
        if self.heroes.pending.is_empty() {
            return false;
        }
        let pending = std::mem::take(&mut self.heroes.pending);
        let mut work = false;
        for mut transition in pending {
            match start_transition(self, &transition) {
                Some(started) => work |= started,
                None if transition.attempts < MAX_ATTEMPTS => {
                    transition.attempts += 1;
                    self.heroes.pending.push(transition);
                }
                None => {}
            }
        }
        work
    }

    /// Whether heroes are in flight on any navigator.
    pub fn has_hero_flights(&self) -> bool {
        !self.heroes.flights.is_empty()
    }
}

/// The heroes under `root` by tag, not looking into nested navigators.
fn heroes_under(owner: &BuildOwner, root: ElementId) -> Vec<(Key, ElementId)> {
    let mut found: Vec<(Key, ElementId)> = Vec::new();
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if let Some(widget) = owner.widget(e) {
            if e != root && widget.downcast_ref::<crate::Navigator>().is_some() {
                continue;
            }
            if let Some(hero) = widget.downcast_ref::<Hero>()
                && !found.iter().any(|(t, _)| t == &hero.tag)
            {
                found.push((hero.tag.clone(), e));
            }
        }
        let mut children = owner.children(e);
        children.reverse();
        stack.extend(children);
    }
    found
}

/// The rect of `hero` relative to the page render object `page`.
fn rect_in_page(owner: &BuildOwner, hero: ElementId, page: molt_render::RenderId) -> Option<Rect> {
    let id = owner.render_object_of(hero)?;
    let size = owner.render.size(id)?;
    let transform = owner.render.transform_to_ancestor(id, Some(page));
    Some(transform.transform_rect_bbox(Rect::from_origin_size(molt_core::Offset::ZERO, size)))
}

/// Starts the flights of `transition`. `None` while its routes are not laid
/// out yet; otherwise whether any flight started.
fn start_transition(owner: &mut BuildOwner, transition: &PendingTransition) -> Option<bool> {
    let nav = transition.nav;
    let from_scope = crate::navigator::route_scope_element(owner, nav, transition.from_route)?;
    let to_scope = crate::navigator::route_scope_element(owner, nav, transition.to_route)?;
    let from_page = crate::navigator::route_page_render(owner, from_scope)?;
    let to_page = crate::navigator::route_page_render(owner, to_scope)?;
    owner.render.size(from_page)?;
    owner.render.size(to_page)?;
    let overlay = crate::navigator::navigator_overlay(owner, nav)?;
    let from_heroes = heroes_under(owner, from_scope);
    let to_heroes = heroes_under(owner, to_scope);
    let driver = match transition.direction {
        HeroFlightDirection::Push => transition.to_route,
        HeroFlightDirection::Pop => transition.from_route,
    };
    let mut started = false;
    for (tag, from_hero) in from_heroes {
        let Some(&(_, to_hero)) = to_heroes.iter().find(|(t, _)| *t == tag) else {
            continue;
        };
        let hero_widget = |e: ElementId| owner.widget(e).and_then(|w| w.downcast_ref::<Hero>()).cloned();
        let (Some(from_widget), Some(to_widget)) = (hero_widget(from_hero), hero_widget(to_hero)) else {
            continue;
        };
        if transition.user_gesture
            && !(from_widget.transition_on_user_gestures && to_widget.transition_on_user_gestures)
        {
            continue;
        }
        let (Some(from_rect), Some(to_rect)) = (
            rect_in_page(owner, from_hero, from_page),
            rect_in_page(owner, to_hero, to_page),
        ) else {
            continue;
        };
        let create = to_widget
            .create_rect_tween
            .clone()
            .or_else(|| transition.create_rect_tween.clone());
        let tween = match create {
            Some(create) => create(from_rect, to_rect),
            None => linear_rect_tween(from_rect, to_rect),
        };
        let id = owner.heroes.next_flight;
        owner.heroes.next_flight += 1;
        let entry = OverlayEntry::new(move |_| HeroFlightWidget { flight: id }.into_widget());
        let entry_id = overlay.insert(owner, entry);
        set_placeholder(
            owner,
            from_hero,
            Some((
                from_rect.size(),
                transition.direction == HeroFlightDirection::Push,
            )),
        );
        set_placeholder(owner, to_hero, Some((to_rect.size(), false)));
        owner.heroes.flights.insert(
            id,
            Flight {
                nav,
                route: driver,
                direction: transition.direction,
                from_hero,
                to_hero,
                tween,
                shuttle: to_widget
                    .flight_shuttle_builder
                    .clone()
                    .or_else(|| from_widget.flight_shuttle_builder.clone()),
                from_child: from_widget.child.clone(),
                to_child: to_widget.child.clone(),
                entry: entry_id,
            },
        );
        started = true;
    }
    if started {
        owner.start_ticker(nav);
    }
    Some(started)
}

fn set_placeholder(owner: &mut BuildOwner, hero: ElementId, placeholder: Option<(Size, bool)>) {
    let changed = owner
        .with_state_mut::<HeroState, _>(hero, |s| {
            let changed = s.placeholder != placeholder;
            s.placeholder = placeholder;
            changed
        })
        .unwrap_or(false);
    if changed {
        owner.mark_needs_build(hero);
    }
}

/// The flight value of a flight now: its route's progress, curved. `None`
/// once the route is gone.
fn flight_progress(owner: &BuildOwner, flight: &Flight) -> Option<(f64, bool)> {
    let (value, popping) = crate::navigator::route_animation(owner, flight.nav, flight.route)?;
    let progress = match flight.direction {
        HeroFlightDirection::Push => value,
        HeroFlightDirection::Pop => 1.0 - value,
    };
    Some((progress, popping))
}

/// Rebuilds the flights of `nav` after its routes ticked and ends those
/// whose animation finished.
pub(crate) fn tick_flights(owner: &mut BuildOwner, nav: ElementId) {
    let ids: Vec<u64> = owner
        .heroes
        .flights
        .iter()
        .filter(|(_, f)| f.nav == nav)
        .map(|(&id, _)| id)
        .collect();
    for id in ids {
        let Some(flight) = owner.heroes.flights.get(&id) else {
            continue;
        };
        let status = flight_progress(owner, flight);
        let ended = match (flight.direction, status) {
            // Completed: the destination shows, the source stays hidden.
            (HeroFlightDirection::Push, Some((p, false))) if p >= 1.0 => Some(true),
            // The pushed route went away mid-flight: dismissed.
            (HeroFlightDirection::Push, None | Some((_, true))) => Some(false),
            (HeroFlightDirection::Pop, None) => Some(true),
            (HeroFlightDirection::Pop, Some((p, _))) if p >= 1.0 => Some(true),
            _ => None,
        };
        if let Some(completed) = ended {
            end_flight(owner, id, completed);
        } else {
            let entry = flight.entry;
            if let Some(overlay) = crate::navigator::navigator_overlay(owner, nav) {
                overlay.mark_needs_build(owner, entry);
            }
        }
    }
}

/// Whether any flight runs on `nav`.
pub(crate) fn has_flights(owner: &BuildOwner, nav: ElementId) -> bool {
    owner.heroes.flights.values().any(|f| f.nav == nav)
}

/// Ends every flight of `nav` (a new transition starts), as completed.
fn end_flights(owner: &mut BuildOwner, nav: ElementId) {
    let ids: Vec<u64> = owner
        .heroes
        .flights
        .iter()
        .filter(|(_, f)| f.nav == nav)
        .map(|(&id, _)| id)
        .collect();
    for id in ids {
        end_flight(owner, id, true);
    }
    owner.heroes.pending.retain(|p| p.nav != nav);
}

/// Removes a flight's overlay entry and shows the hero now on top:
/// completed, the source keeps its placeholder; dismissed, the destination
/// does. Flutter's `_HeroFlight._performAnimationUpdate`.
fn end_flight(owner: &mut BuildOwner, id: u64, completed: bool) {
    let Some(flight) = owner.heroes.flights.remove(&id) else {
        return;
    };
    if let Some(overlay) = crate::navigator::navigator_overlay(owner, flight.nav) {
        overlay.remove(owner, flight.entry);
    }
    if completed {
        set_placeholder(owner, flight.to_hero, None);
    } else {
        set_placeholder(owner, flight.from_hero, None);
    }
}

/// The overlay entry of a flight: the shuttle at the flight's rect.
#[derive(Debug)]
pub(crate) struct HeroFlightWidget {
    flight: u64,
}

impl StatelessWidget for HeroFlightWidget {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let owner = crate::context::owner_of(cx);
        let Some(flight) = owner.heroes.flights.get(&self.flight) else {
            return SizedBox::shrink().into_widget();
        };
        let progress = flight_progress(owner, flight).map_or(1.0, |(p, _)| p.clamp(0.0, 1.0));
        let t = molt_animation::curves::FAST_OUT_SLOW_IN.transform(progress);
        let rect = (flight.tween)(t);
        let shuttle_builder = flight.shuttle.clone();
        let direction = flight.direction;
        let (from_child, to_child) = (flight.from_child.clone(), flight.to_child.clone());
        let shuttle = match shuttle_builder {
            Some(builder) => builder(cx, t, direction, &from_child, &to_child),
            None => to_child,
        };
        Positioned::new(IgnorePointer::new().child(shuttle))
            .left(rect.left)
            .top(rect.top)
            .width(rect.width())
            .height(rect.height())
            .into_widget()
    }
}
