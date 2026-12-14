//! Material page routes. Flutter's `MaterialPageRoute`,
//! `PageTransitionsTheme` and the zoom transition of
//! `ZoomPageTransitionsBuilder`.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Curve, Interval, curves};
use molt_widgets::{
    BuildCx, IntoWidget, ModalRoute, PageTransition, Route, RouteSettings, ScaleTransition, State,
    StatefulWidget, TargetPlatform, Widget,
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
        (0.85 + (1.0 - 0.85) * eased, Interval::new(0.125, 0.250).transform(t))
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
        let ((scale, opacity), outer) =
            zoom_values(widget.animation, popping, widget.secondary, self.secondary_forward);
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
        MaterialPageTransition::FadeUpwards => PageTransition::FadeUpwards.build(cx, animation, secondary, child),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_values_at_the_ends() {
        assert_eq!(zoom_enter_values(0.0, false), (0.85, 0.0));
        assert_eq!(zoom_enter_values(1.0, false), (1.0, 1.0));
        assert_eq!(zoom_exit_values(1.0, true), (0.9, 0.0));
        assert_eq!(zoom_exit_values(1.0, false), (1.05, 1.0));
        assert_eq!(zoom_enter_values(1.0, true), (1.0, 1.0));
    }

    #[test]
    fn platform_defaults() {
        let theme = PageTransitionsTheme::default();
        assert_eq!(theme.transition_for(TargetPlatform::IOS), MaterialPageTransition::Cupertino);
        assert_eq!(theme.transition_for(TargetPlatform::Linux), MaterialPageTransition::Zoom);
    }
}
