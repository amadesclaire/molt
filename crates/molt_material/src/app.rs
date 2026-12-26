//! `MaterialApp`: theme, text defaults, direction, keyboard wiring, a
//! scaffold messenger and a navigator with Material page routes. No
//! localizations.

use std::fmt;
use std::rc::Rc;

use molt_core::TextDirection;
use molt_widgets::{
    BuildCx, Builder, DefaultKeyboardActions, DefaultTextStyle, Directionality, GlobalKey, IntoWidget,
    NamedPageBuilder, NavigatorObserver, RouteFactory, RouteSettings, StatelessWidget, Widget,
};

use crate::color_scheme::Brightness;
use crate::theme::{AnimatedTheme, ThemeData};

/// Wraps the navigator of a [`MaterialApp`].
pub type AppBuilder = Rc<dyn Fn(&mut BuildCx<'_>, Widget) -> Widget>;

/// Which theme a [`MaterialApp`] uses. Flutter's `ThemeMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    /// The platform's setting. There is no platform brightness here, so
    /// this means light.
    #[default]
    System,
    /// Always the light theme.
    Light,
    /// Always the dark theme (when one is given).
    Dark,
}

/// The root of a Material app. Flutter's `MaterialApp`, cut down to what
/// molt has: it installs [`Directionality`], an [`AnimatedTheme`], a
/// [`DefaultTextStyle`] from the theme's `body_medium`,
/// [`DefaultKeyboardActions`] (Enter and Space activate, Tab moves focus,
/// Escape dismisses), a [`ScaffoldMessenger`](crate::ScaffoldMessenger)
/// and a [`Navigator`](molt_widgets::Navigator) whose `/` route shows
/// `home`.
///
/// Named routes come from [`route`](Self::route) (each a
/// [`MaterialPageRoute`](crate::MaterialPageRoute)), then
/// [`on_generate_route`](Self::on_generate_route), then
/// [`on_unknown_route`](Self::on_unknown_route). An
/// [`initial_route`](Self::initial_route) such as `/a/b` starts with `/`,
/// `/a` and `/a/b` stacked, as in Flutter. The app does not install a
/// `MediaQuery`: the shell (or the test) gives one, and it passes through.
///
/// Flutter's `MaterialApp` leaves the default text style as an error style
/// and expects a `Material` (such as a `Scaffold`) to set one; this one
/// sets `body_medium` in `on_surface`, so bare text is readable.
#[derive(Clone)]
pub struct MaterialApp {
    /// The light theme; the Material 3 baseline when unset.
    pub theme: Option<Rc<ThemeData>>,
    /// The dark theme, used with [`ThemeMode::Dark`].
    pub dark_theme: Option<Rc<ThemeData>>,
    /// Which of the two themes to use.
    pub theme_mode: ThemeMode,
    /// Reading direction of the app.
    pub text_direction: TextDirection,
    /// A title for the app (for the platform; unused by the widget tree).
    pub title: String,
    /// The page of the `/` route.
    pub home: Option<Widget>,
    /// The named routes table.
    pub routes: Vec<(String, NamedPageBuilder)>,
    /// The route to start with; `/` when unset.
    pub initial_route: Option<String>,
    /// Makes routes not in the table.
    pub on_generate_route: Option<RouteFactory>,
    /// Makes routes no other factory makes.
    pub on_unknown_route: Option<RouteFactory>,
    /// Observers of the navigator.
    pub navigator_observers: Vec<Rc<dyn NavigatorObserver>>,
    /// A key for the navigator, to reach it from outside.
    pub navigator_key: Option<GlobalKey>,
    /// Wraps the navigator (inside the theme and the scaffold messenger).
    pub builder: Option<AppBuilder>,
}

impl fmt::Debug for MaterialApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MaterialApp")
            .field("theme_mode", &self.theme_mode)
            .field("text_direction", &self.text_direction)
            .field("title", &self.title)
            .field("home", &self.home)
            .field("routes", &self.routes.iter().map(|r| &r.0).collect::<Vec<_>>())
            .field("initial_route", &self.initial_route)
            .finish_non_exhaustive()
    }
}

impl MaterialApp {
    /// An app showing `home` with the baseline light theme.
    pub fn new<M>(home: impl IntoWidget<M>) -> Self {
        Self {
            home: Some(home.into_widget()),
            ..Self::routed()
        }
    }

    /// An app without a home page: its routes come from the table and the
    /// factories.
    pub fn routed() -> Self {
        Self {
            theme: None,
            dark_theme: None,
            theme_mode: ThemeMode::System,
            text_direction: TextDirection::Ltr,
            title: String::new(),
            home: None,
            routes: Vec::new(),
            initial_route: None,
            on_generate_route: None,
            on_unknown_route: None,
            navigator_observers: Vec::new(),
            navigator_key: None,
            builder: None,
        }
    }

    /// Sets the page of the `/` route (for an app made with
    /// [`routed`](Self::routed)).
    #[must_use]
    pub fn home<M>(mut self, home: impl IntoWidget<M>) -> Self {
        self.home = Some(home.into_widget());
        self
    }

    /// Adds a named route whose page `builder` builds.
    #[must_use]
    pub fn route(
        mut self,
        name: impl Into<String>,
        builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static,
    ) -> Self {
        self.routes.push((name.into(), Rc::new(builder)));
        self
    }

    /// Sets the initial route.
    #[must_use]
    pub fn initial_route(mut self, name: impl Into<String>) -> Self {
        self.initial_route = Some(name.into());
        self
    }

    /// Sets the factory for routes not in the table.
    #[must_use]
    pub fn on_generate_route(
        mut self,
        f: impl Fn(&RouteSettings) -> Option<Rc<dyn molt_widgets::Route>> + 'static,
    ) -> Self {
        self.on_generate_route = Some(Rc::new(f));
        self
    }

    /// Sets the factory used when no other one makes the route.
    #[must_use]
    pub fn on_unknown_route(
        mut self,
        f: impl Fn(&RouteSettings) -> Option<Rc<dyn molt_widgets::Route>> + 'static,
    ) -> Self {
        self.on_unknown_route = Some(Rc::new(f));
        self
    }

    /// Adds a navigator observer.
    #[must_use]
    pub fn navigator_observer(mut self, observer: impl NavigatorObserver + 'static) -> Self {
        self.navigator_observers.push(Rc::new(observer));
        self
    }

    /// Sets the navigator's key.
    #[must_use]
    pub fn navigator_key(mut self, key: GlobalKey) -> Self {
        self.navigator_key = Some(key);
        self
    }

    /// Wraps the navigator with `builder`.
    #[must_use]
    pub fn builder(mut self, builder: impl Fn(&mut BuildCx<'_>, Widget) -> Widget + 'static) -> Self {
        self.builder = Some(Rc::new(builder));
        self
    }

    /// Sets the light theme.
    #[must_use]
    pub fn theme(mut self, theme: ThemeData) -> Self {
        self.theme = Some(Rc::new(theme));
        self
    }

    /// Sets the dark theme.
    #[must_use]
    pub fn dark_theme(mut self, theme: ThemeData) -> Self {
        self.dark_theme = Some(Rc::new(theme));
        self
    }

    /// Sets the theme mode.
    #[must_use]
    pub fn theme_mode(mut self, mode: ThemeMode) -> Self {
        self.theme_mode = mode;
        self
    }

    /// Sets the reading direction.
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = direction;
        self
    }

    /// Sets the title.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// The theme in effect.
    pub fn effective_theme(&self) -> Rc<ThemeData> {
        let light = || self.theme.clone().unwrap_or_else(|| Rc::new(ThemeData::light()));
        match self.theme_mode {
            ThemeMode::Dark => self
                .dark_theme
                .clone()
                .or_else(|| self.theme.clone().filter(|t| t.brightness == Brightness::Dark))
                .unwrap_or_else(|| Rc::new(ThemeData::dark())),
            ThemeMode::Light | ThemeMode::System => light(),
        }
    }
}

impl StatelessWidget for MaterialApp {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let theme = self.effective_theme();
        let navigator = crate::page_transitions::app_navigator(crate::page_transitions::AppRoutes {
            home: self.home.clone(),
            routes: self.routes.clone(),
            initial_route: self.initial_route.clone(),
            on_generate_route: self.on_generate_route.clone(),
            on_unknown_route: self.on_unknown_route.clone(),
            observers: self.navigator_observers.clone(),
            navigator_key: self.navigator_key,
        });
        let content = match &self.builder {
            Some(builder) => {
                let builder = Rc::clone(builder);
                Builder::new(move |cx| builder(cx, navigator.clone())).into_widget()
            }
            None => navigator,
        };
        let text = DefaultTextStyle::new(
            theme.text_theme.body_medium.clone(),
            DefaultKeyboardActions::new(crate::scaffold_messenger::ScaffoldMessenger::new(content)),
        );
        Directionality::new(self.text_direction, AnimatedTheme::new(theme, text)).into_widget()
    }
}
