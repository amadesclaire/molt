//! Material page routes. Flutter's `MaterialPageRoute`,
//! `PageTransitionsTheme` and the zoom transition of
//! `ZoomPageTransitionsBuilder`.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Curve, Interval, curves};
use molt_core::Color;
use molt_widgets::{
    BuildCx, EventCx, GlobalKey, InheritedWidget, IntoWidget, ModalRoute, NamedPageBuilder, Navigator,
    NavigatorObserver, PageTransition, Route, RouteFactory, RouteRef, RouteSettings, ScaleTransition,
    SizedBox, State, StatefulWidget, TargetPlatform, Widget,
};

use crate::theme::Theme;

/// How long a [`MaterialPageRoute`] takes to come in and to go, Flutter's
/// `MaterialRouteTransitionMixin.transitionDuration`.
pub const MATERIAL_PAGE_TRANSITION_DURATION: Duration = Duration::from_millis(300);

/// The transitions a [`MaterialPageRoute`] can use. Flutter's
/// `PageTransitionsBuilder` subclasses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaterialPageTransition {
    /// The page zooms and fades in over the old one, which zooms out a
    /// little. Flutter's `ZoomPageTransitionsBuilder`, the Material default
    /// on Android, Fuchsia, Linux and Windows.
    #[default]
    Zoom,
    /// The page slides up a quarter of its height and fades in. Flutter's
    /// `FadeUpwardsPageTransitionsBuilder`.
    FadeUpwards,
    /// The page slides in from the end while the old one slides a third of
    /// the way out. Flutter's `CupertinoPageTransitionsBuilder`, the
    /// default on iOS and macOS.
    Cupertino,
    /// No animation.
    None,
}

/// Which page transition each platform uses. Flutter's
/// `PageTransitionsTheme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub struct PageTransitionsTheme {
    pub android: MaterialPageTransition,
    pub fuchsia: MaterialPageTransition,
    pub ios: MaterialPageTransition,
    pub linux: MaterialPageTransition,
    pub macos: MaterialPageTransition,
    pub windows: MaterialPageTransition,
}

impl Default for PageTransitionsTheme {
    /// Zoom everywhere but on Apple platforms, which slide (Flutter's
    /// defaults).
    fn default() -> Self {
        Self {
            android: MaterialPageTransition::Zoom,
            fuchsia: MaterialPageTransition::Zoom,
            ios: MaterialPageTransition::Cupertino,
            linux: MaterialPageTransition::Zoom,
            macos: MaterialPageTransition::Cupertino,
            windows: MaterialPageTransition::Zoom,
        }
    }
}

impl PageTransitionsTheme {
    /// The same transition on every platform.
    pub const fn all(transition: MaterialPageTransition) -> Self {
        Self {
            android: transition,
            fuchsia: transition,
            ios: transition,
            linux: transition,
            macos: transition,
            windows: transition,
        }
    }

    /// The transition for `platform`.
    pub const fn transition_for(&self, platform: TargetPlatform) -> MaterialPageTransition {
        match platform {
            TargetPlatform::Android => self.android,
            TargetPlatform::Fuchsia => self.fuchsia,
            TargetPlatform::IOS => self.ios,
            TargetPlatform::Linux => self.linux,
            TargetPlatform::MacOS => self.macos,
            TargetPlatform::Windows => self.windows,
        }
    }
}

/// The scale and opacity of the zoom transition for a page coming in
/// (`reverse` false: pushed, `t` its animation) or coming back
/// (`reverse` true: the page above is popped, `t` is one minus that page's
/// animation). Flutter's `_ZoomEnterTransition`.
pub fn zoom_enter_values(t: f64, reverse: bool) -> (f64, f64) {
    let eased = curves::FAST_EASE_IN_TO_SLOW_EASE_OUT.transform(t);
    if reverse {
        (1.10 + (1.0 - 1.10) * eased, 1.0)
    } else {
        (
            0.85 + (1.0 - 0.85) * eased,
            Interval::new(0.125, 0.250).transform(t),
        )
    }
}

/// The scale and opacity of the zoom transition for a page going away
/// (`reverse` true: popped, `t` is one minus its animation) or being
/// covered (`reverse` false: `t` is the animation of the page pushed above
/// it). Flutter's `_ZoomExitTransition`.
pub fn zoom_exit_values(t: f64, reverse: bool) -> (f64, f64) {
    let eased = curves::FAST_EASE_IN_TO_SLOW_EASE_OUT.transform(t);
    if reverse {
        (
            1.0 + (0.90 - 1.0) * eased,
            1.0 - Interval::new(0.0825, 0.2075).transform(t),
        )
    } else {
        (1.0 + (1.05 - 1.0) * eased, 1.0)
    }
}

/// The zoom page transition: [`zoom_enter_values`] and
/// [`zoom_exit_values`] for the route's own animation, then for the
/// animation of the route above. Flutter's `_ZoomPageTransition`, without
/// the scrim and the raster snapshots.
///
/// Flutter picks the enter or exit half from the animation status. Here
/// the route's own direction comes from [`ModalRoute::of`] (a route that
/// is popping is no longer active) and the direction of the route above
/// from how its animation value changed since the last build.
#[derive(Clone, Debug)]
pub struct ZoomPageTransition {
    /// The route's animation.
    pub animation: f64,
    /// The animation of the route above.
    pub secondary: f64,
    /// The page.
    pub child: Widget,
}

/// The state of a [`ZoomPageTransition`]: the last secondary value and the
/// direction it moved in.
#[derive(Debug)]
pub struct ZoomPageTransitionState {
    last_secondary: f64,
    secondary_forward: bool,
}

impl StatefulWidget for ZoomPageTransition {
    type State = ZoomPageTransitionState;

    fn create_state(&self) -> ZoomPageTransitionState {
        ZoomPageTransitionState {
            last_secondary: self.secondary,
            secondary_forward: self.secondary > 0.0,
        }
    }
}

impl ZoomPageTransitionState {
    /// Whether the route above was last seen coming in (true) or going
    /// away (false).
    pub fn secondary_forward(&self) -> bool {
        self.secondary_forward
    }
}

/// The (scale, opacity) of the primary half and the scale of the
/// secondary half of the zoom transition.
fn zoom_values(animation: f64, popping: bool, secondary: f64, secondary_forward: bool) -> ((f64, f64), f64) {
    let primary = if popping {
        zoom_exit_values(1.0 - animation, true)
    } else {
        zoom_enter_values(animation, false)
    };
    let outer = if secondary_forward {
        zoom_exit_values(secondary, false).0
    } else {
        zoom_enter_values(1.0 - secondary, true).0
    };
    (primary, outer)
}

impl State<ZoomPageTransition> for ZoomPageTransitionState {
    fn build(&mut self, widget: &ZoomPageTransition, cx: &mut BuildCx<'_>) -> Widget {
        if widget.secondary > self.last_secondary {
            self.secondary_forward = true;
        } else if widget.secondary < self.last_secondary {
            self.secondary_forward = false;
        }
        self.last_secondary = widget.secondary;
        let popping = ModalRoute::of(cx).is_some_and(|r| !r.is_active);
        let ((scale, opacity), outer) = zoom_values(
            widget.animation,
            popping,
            widget.secondary,
            self.secondary_forward,
        );
        ScaleTransition::new(outer)
            .child(
                ScaleTransition::new(scale)
                    .child(molt_widgets::FadeTransition::new(opacity).child(widget.child.clone())),
            )
            .into_widget()
    }
}

/// Wraps `child` in `transition` for `animation` and `secondary`.
pub fn build_page_transition(
    transition: MaterialPageTransition,
    cx: &mut BuildCx<'_>,
    animation: f64,
    secondary: f64,
    child: Widget,
) -> Widget {
    match transition {
        MaterialPageTransition::Zoom => ZoomPageTransition {
            animation,
            secondary,
            child,
        }
        .into_widget(),
        MaterialPageTransition::FadeUpwards => {
            PageTransition::FadeUpwards.build(cx, animation, secondary, child)
        }
        MaterialPageTransition::Cupertino => PageTransition::Cupertino.build(cx, animation, secondary, child),
        MaterialPageTransition::None => child,
    }
}

/// A full-screen route with the Material page transition of the platform.
/// Flutter's `MaterialPageRoute`.
///
/// The transition comes from the theme's
/// [`page_transitions_theme`](crate::ThemeData::page_transitions_theme)
/// for the [`TargetPlatform`] in effect, unless one is set with
/// [`transition`](Self::transition). Both directions take 300 ms whatever
/// the transition (Flutter's classic `MaterialPageRoute` duration).
#[derive(Clone)]
pub struct MaterialPageRoute {
    builder: Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>,
    settings: RouteSettings,
    maintain_state: bool,
    fullscreen_dialog: bool,
    transition: Option<MaterialPageTransition>,
}

impl fmt::Debug for MaterialPageRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MaterialPageRoute")
            .field("settings", &self.settings)
            .field("maintain_state", &self.maintain_state)
            .field("fullscreen_dialog", &self.fullscreen_dialog)
            .field("transition", &self.transition)
            .finish_non_exhaustive()
    }
}

impl MaterialPageRoute {
    /// A route whose page `builder` builds.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
            settings: RouteSettings::default(),
            maintain_state: true,
            fullscreen_dialog: false,
            transition: None,
        }
    }

    /// Sets the settings.
    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.settings = settings;
        self
    }

    /// Sets the route's name.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.settings.name = Some(name.into());
        self
    }

    /// Sets whether the page stays built while covered.
    #[must_use]
    pub fn maintain_state(mut self, maintain_state: bool) -> Self {
        self.maintain_state = maintain_state;
        self
    }

    /// Marks the page as a full-screen dialog: an implied app bar button
    /// closes it (a cross) instead of going back (an arrow).
    #[must_use]
    pub fn fullscreen_dialog(mut self, fullscreen_dialog: bool) -> Self {
        self.fullscreen_dialog = fullscreen_dialog;
        self
    }

    /// Whether the page is a full-screen dialog.
    pub fn is_fullscreen_dialog(&self) -> bool {
        self.fullscreen_dialog
    }

    /// Forces a transition instead of the theme's.
    #[must_use]
    pub fn transition(mut self, transition: MaterialPageTransition) -> Self {
        self.transition = Some(transition);
        self
    }
}

impl Route for MaterialPageRoute {
    fn settings(&self) -> RouteSettings {
        self.settings.clone()
    }

    fn opaque(&self) -> bool {
        true
    }

    fn maintain_state(&self) -> bool {
        self.maintain_state
    }

    fn transition_duration(&self) -> Duration {
        MATERIAL_PAGE_TRANSITION_DURATION
    }

    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget {
        let page = (self.builder)(cx);
        if self.fullscreen_dialog {
            FullscreenDialogMarker { child: page }.into_widget()
        } else {
            page
        }
    }

    fn build_transitions(
        &self,
        cx: &mut BuildCx<'_>,
        animation: f64,
        secondary: f64,
        child: Widget,
    ) -> Widget {
        let transition = self.transition.unwrap_or_else(|| {
            let platform = TargetPlatform::of(cx);
            Theme::of(cx).page_transitions_theme.transition_for(platform)
        });
        build_page_transition(transition, cx, animation, secondary, child)
    }

    fn is_page_route(&self) -> bool {
        true
    }

    fn can_transition_to(&self, next: &dyn Route) -> bool {
        next.is_page_route()
    }

    fn can_transition_from(&self, previous: &dyn Route) -> bool {
        previous.is_page_route()
    }
}

/// Tells an [`AppBar`](crate::AppBar) inside that its route is a
/// full-screen dialog.
#[derive(Debug)]
pub(crate) struct FullscreenDialogMarker {
    pub(crate) child: Widget,
}

impl molt_widgets::InheritedWidget for FullscreenDialogMarker {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, _old: &Self) -> bool {
        false
    }
}

/// Whether the element being built is inside a full-screen dialog page.
pub(crate) fn in_fullscreen_dialog(cx: &BuildCx<'_>) -> bool {
    cx.get_inherited::<FullscreenDialogMarker>().is_some()
}

/// A route shared through an `Rc`, so a resolved route can be handed to
/// [`Navigator::initial_route`].
struct SharedRoute(Rc<dyn Route>);

impl Route for SharedRoute {
    fn settings(&self) -> RouteSettings {
        self.0.settings()
    }

    fn opaque(&self) -> bool {
        self.0.opaque()
    }

    fn maintain_state(&self) -> bool {
        self.0.maintain_state()
    }

    fn transition_duration(&self) -> Duration {
        self.0.transition_duration()
    }

    fn reverse_transition_duration(&self) -> Duration {
        self.0.reverse_transition_duration()
    }

    fn barrier_color(&self) -> Option<Color> {
        self.0.barrier_color()
    }

    fn barrier_dismissible(&self) -> bool {
        self.0.barrier_dismissible()
    }

    fn barrier_label(&self) -> Option<String> {
        self.0.barrier_label()
    }

    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget {
        self.0.build_page(cx)
    }

    fn build_transitions(
        &self,
        cx: &mut BuildCx<'_>,
        animation: f64,
        secondary: f64,
        child: Widget,
    ) -> Widget {
        self.0.build_transitions(cx, animation, secondary, child)
    }

    fn is_page_route(&self) -> bool {
        self.0.is_page_route()
    }

    fn can_transition_to(&self, next: &dyn Route) -> bool {
        self.0.can_transition_to(next)
    }

    fn can_transition_from(&self, previous: &dyn Route) -> bool {
        self.0.can_transition_from(previous)
    }
}

/// An observer shared through an `Rc`.
struct SharedObserver(Rc<dyn NavigatorObserver>);

impl NavigatorObserver for SharedObserver {
    fn did_push(&self, cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        self.0.did_push(cx, route, previous);
    }

    fn did_pop(&self, cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        self.0.did_pop(cx, route, previous);
    }

    fn did_remove(&self, cx: &mut EventCx<'_>, route: &RouteRef, previous: Option<&RouteRef>) {
        self.0.did_remove(cx, route, previous);
    }

    fn did_replace(&self, cx: &mut EventCx<'_>, new_route: Option<&RouteRef>, old_route: Option<&RouteRef>) {
        self.0.did_replace(cx, new_route, old_route);
    }
}

/// The app's home and routes table, read by the pages of the routes made
/// from them, so a rebuilt app with a new home rebuilds the page.
struct AppPages {
    home: Option<Widget>,
    routes: Vec<(String, NamedPageBuilder)>,
    child: Widget,
}

impl fmt::Debug for AppPages {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppPages").finish_non_exhaustive()
    }
}

impl InheritedWidget for AppPages {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        let home_same = match (&self.home, &old.home) {
            (Some(a), Some(b)) => Widget::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        !home_same
            || self.routes.len() != old.routes.len()
            || self
                .routes
                .iter()
                .zip(&old.routes)
                .any(|(a, b)| a.0 != b.0 || !Rc::ptr_eq(&a.1, &b.1))
    }
}

/// Builds the page of the app route `name` from the nearest [`AppPages`].
fn app_page(cx: &mut BuildCx<'_>, name: &str) -> Widget {
    let Some(pages) = cx.depend_on::<AppPages>() else {
        return SizedBox::shrink().into_widget();
    };
    if name == "/"
        && let Some(home) = &pages.home
    {
        return home.clone();
    }
    match pages.routes.iter().find(|(n, _)| n == name) {
        Some((_, builder)) => builder(cx),
        None => SizedBox::shrink().into_widget(),
    }
}

/// What a [`MaterialApp`](crate::MaterialApp) gives its navigator.
pub(crate) struct AppRoutes {
    pub(crate) home: Option<Widget>,
    pub(crate) routes: Vec<(String, NamedPageBuilder)>,
    pub(crate) initial_route: Option<String>,
    pub(crate) on_generate_route: Option<RouteFactory>,
    pub(crate) on_unknown_route: Option<RouteFactory>,
    pub(crate) observers: Vec<Rc<dyn NavigatorObserver>>,
    pub(crate) navigator_key: Option<GlobalKey>,
}

/// The splits of an initial route name, Flutter's
/// `defaultGenerateInitialRoutes`: `/a/b` gives `/`, `/a`, `/a/b`.
pub fn initial_route_names(name: &str) -> Vec<String> {
    let mut names = vec!["/".to_owned()];
    if name.starts_with('/') && name.len() > 1 {
        let mut current = String::new();
        for part in name[1..].split('/') {
            current.push('/');
            current.push_str(part);
            names.push(current.clone());
        }
    } else if name != "/" {
        names.push(name.to_owned());
    }
    names
}

/// The navigator of a [`MaterialApp`](crate::MaterialApp): `/` is the home
/// page, table routes are [`MaterialPageRoute`]s, then
/// `on_generate_route` and `on_unknown_route`.
pub(crate) fn app_navigator(app: AppRoutes) -> Widget {
    let names: Rc<Vec<String>> = Rc::new(app.routes.iter().map(|(n, _)| n.clone()).collect());
    let has_home = app.home.is_some();
    let generate = app.on_generate_route.clone();
    let resolve: RouteFactory = Rc::new(move |settings: &RouteSettings| {
        let name = settings.name.clone()?;
        if (name == "/" && has_home) || names.contains(&name) {
            let page_name = name.clone();
            let route = MaterialPageRoute::new(move |cx| app_page(cx, &page_name)).settings(settings.clone());
            return Some(Rc::new(route) as Rc<dyn Route>);
        }
        generate.as_ref().and_then(|g| g(settings))
    });
    let mut navigator = Navigator::new();
    let initial = app.initial_route.unwrap_or_else(|| "/".to_owned());
    let mut routes: Vec<Rc<dyn Route>> = Vec::new();
    let names = initial_route_names(&initial);
    let last = names.len() - 1;
    for (i, name) in names.into_iter().enumerate() {
        if let Some(route) = resolve(&RouteSettings::named(name)) {
            routes.push(route);
        } else if i == last {
            // The full route does not exist: start at `/` alone.
            routes.truncate(1);
        }
    }
    if routes.is_empty()
        && let Some(unknown) = &app.on_unknown_route
        && let Some(route) = unknown(&RouteSettings::named(initial))
    {
        routes.push(route);
    }
    for route in routes {
        navigator = navigator.initial_route(SharedRoute(route));
    }
    let resolve_for_nav = Rc::clone(&resolve);
    navigator = navigator.on_generate_route(move |s| resolve_for_nav(s));
    if let Some(unknown) = app.on_unknown_route {
        navigator = navigator.on_unknown_route(move |s| unknown(s));
    }
    for observer in app.observers {
        navigator = navigator.observer(SharedObserver(observer));
    }
    let mut navigator = navigator.into_widget();
    if let Some(key) = app.navigator_key {
        navigator = navigator.with_key(key);
    }
    AppPages {
        home: app.home,
        routes: app.routes,
        child: navigator,
    }
    .into_widget()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_values_at_the_ends() {
        assert_eq!(zoom_enter_values(0.0, false), (0.85, 0.0));
        assert_eq!(zoom_enter_values(1.0, false), (1.0, 1.0));
        let (scale, opacity) = zoom_exit_values(1.0, true);
        assert!((scale - 0.9).abs() < 1e-9 && opacity.abs() < 1e-9);
        assert_eq!(zoom_exit_values(1.0, false), (1.05, 1.0));
        assert_eq!(zoom_enter_values(1.0, true), (1.0, 1.0));
    }

    #[test]
    fn initial_route_splits() {
        assert_eq!(initial_route_names("/"), ["/"]);
        assert_eq!(initial_route_names("/a/b"), ["/", "/a", "/a/b"]);
    }

    #[test]
    fn platform_defaults() {
        let theme = PageTransitionsTheme::default();
        assert_eq!(
            theme.transition_for(TargetPlatform::IOS),
            MaterialPageTransition::Cupertino
        );
        assert_eq!(
            theme.transition_for(TargetPlatform::Linux),
            MaterialPageTransition::Zoom
        );
    }
}
