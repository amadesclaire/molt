//! A small `MaterialApp`: theme, text defaults, direction and keyboard
//! wiring around a home widget. No navigator, routes or localizations.

use std::rc::Rc;

use molt_core::TextDirection;
use molt_widgets::{
    BuildCx, DefaultKeyboardActions, DefaultTextStyle, Directionality, IntoWidget, StatelessWidget, Widget,
};

use crate::color_scheme::Brightness;
use crate::theme::{AnimatedTheme, ThemeData};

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
/// [`DefaultTextStyle`] from the theme's `body_medium`, and
/// [`DefaultKeyboardActions`] (Enter and Space activate, Tab moves focus),
/// around `home`.
///
/// Flutter's `MaterialApp` leaves the default text style as an error style
/// and expects a `Material` (such as a `Scaffold`) to set one; this one
/// sets `body_medium` in `on_surface`, so bare text is readable.
#[derive(Clone, Debug)]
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
    /// The app's content.
    pub home: Widget,
}

impl MaterialApp {
    /// An app showing `home` with the baseline light theme.
    pub fn new<M>(home: impl IntoWidget<M>) -> Self {
        Self {
            theme: None,
            dark_theme: None,
            theme_mode: ThemeMode::System,
            text_direction: TextDirection::Ltr,
            title: String::new(),
            home: home.into_widget(),
        }
    }

    /// Sets the light theme.
    pub fn theme(mut self, theme: ThemeData) -> Self {
        self.theme = Some(Rc::new(theme));
        self
    }

    /// Sets the dark theme.
    pub fn dark_theme(mut self, theme: ThemeData) -> Self {
        self.dark_theme = Some(Rc::new(theme));
        self
    }

    /// Sets the theme mode.
    pub fn theme_mode(mut self, mode: ThemeMode) -> Self {
        self.theme_mode = mode;
        self
    }

    /// Sets the reading direction.
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = direction;
        self
    }

    /// Sets the title.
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
        let text = DefaultTextStyle::new(
            theme.text_theme.body_medium.clone(),
            DefaultKeyboardActions::new(self.home.clone()),
        );
        Directionality::new(self.text_direction, AnimatedTheme::new(theme, text)).into_widget()
    }
}
