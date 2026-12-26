//! [`PageRoute`]: a full-screen route with a pluggable [`PageTransition`].

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Curve, curves};
use molt_core::{Color, Offset};

use crate::context::BuildCx;
use crate::navigator::{Route, RouteSettings};
use crate::transitions::{FadeTransition, SlideTransition};
use crate::widget::{IntoWidget, Widget};

/// Wraps a route's page in its transitions: `(cx, animation, secondary,
/// child)`. Must return the same widget structure for every value.
pub type RouteTransitionBuilder = Rc<dyn Fn(&mut BuildCx<'_>, f64, f64, Widget) -> Widget>;

/// How a [`PageRoute`] animates in and out.
#[derive(Clone, Default)]
pub enum PageTransition {
    /// Material's default before Android Q: the page slides up a quarter of
    /// its height and fades in. Flutter's `FadeUpwardsPageTransitionsBuilder`.
    #[default]
    FadeUpwards,
    /// iOS style: the page slides in from the right and the page below
    /// slides a third of the way out to the left. Flutter's
    /// `CupertinoPageTransition`, without the shadow and with the forward
    /// curve both ways.
    Cupertino,
    /// No animation.
    None,
    /// A custom transition.
    Custom(RouteTransitionBuilder),
}

impl fmt::Debug for PageTransition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FadeUpwards => f.write_str("FadeUpwards"),
            Self::Cupertino => f.write_str("Cupertino"),
            Self::None => f.write_str("None"),
            Self::Custom(_) => f.write_str("Custom(..)"),
        }
    }
}

impl PageTransition {
    /// A custom transition.
    pub fn custom(f: impl Fn(&mut BuildCx<'_>, f64, f64, Widget) -> Widget + 'static) -> Self {
        Self::Custom(Rc::new(f))
    }

    /// The duration Flutter uses with this transition: 300 ms for material
    /// and custom ones, 500 ms for Cupertino, zero for none.
    pub fn default_duration(&self) -> Duration {
        match self {
            Self::FadeUpwards | Self::Custom(_) => Duration::from_millis(300),
            Self::Cupertino => Duration::from_millis(500),
            Self::None => Duration::ZERO,
        }
    }

    /// Wraps `child` for `animation` and `secondary`.
    pub fn build(&self, cx: &mut BuildCx<'_>, animation: f64, secondary: f64, child: Widget) -> Widget {
        match self {
            Self::FadeUpwards => fade_upwards(animation, child),
            Self::Cupertino => cupertino(animation, secondary, child),
            Self::None => child,
            Self::Custom(f) => f(cx, animation, secondary, child),
        }
    }
}

/// The offset (in child sizes) and opacity of the fade-upwards transition
/// at `animation`.
pub fn fade_upwards_values(animation: f64) -> (Offset, f64) {
    let y = 0.25 * (1.0 - curves::FAST_OUT_SLOW_IN.transform(animation));
    (Offset::new(0.0, y), curves::EASE_IN.transform(animation))
}

fn fade_upwards(animation: f64, child: Widget) -> Widget {
    let (position, opacity) = fade_upwards_values(animation);
    SlideTransition::new(position)
        .child(FadeTransition::new(opacity).child(child))
        .into_widget()
}

/// The primary and secondary offsets (in child sizes) of the Cupertino
/// transition.
pub fn cupertino_values(animation: f64, secondary: f64) -> (Offset, Offset) {
    let primary = 1.0 - curves::LINEAR_TO_EASE_OUT.transform(animation);
    let secondary = -curves::LINEAR_TO_EASE_OUT.transform(secondary) / 3.0;
    (Offset::new(primary, 0.0), Offset::new(secondary, 0.0))
}

fn cupertino(animation: f64, secondary: f64, child: Widget) -> Widget {
    let (primary, secondary) = cupertino_values(animation, secondary);
    let mut outer = SlideTransition::new(secondary).child(SlideTransition::new(primary).child(child));
    outer.transform_hit_tests = false;
    outer.into_widget()
}

/// A full-screen, opaque route. Flutter's `MaterialPageRoute` and
/// `CupertinoPageRoute` (pick with [`transition`](Self::transition)), or
/// `PageRouteBuilder` with a custom transition.
#[derive(Clone)]
pub struct PageRoute {
    builder: Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>,
    settings: RouteSettings,
    transition: PageTransition,
    duration: Option<Duration>,
    reverse_duration: Option<Duration>,
    maintain_state: bool,
    opaque: bool,
    barrier_color: Option<Color>,
}

impl fmt::Debug for PageRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageRoute")
            .field("settings", &self.settings)
            .field("transition", &self.transition)
            .finish_non_exhaustive()
    }
}

impl PageRoute {
    /// A page route building its page with `builder`, fading upwards.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
            settings: RouteSettings::default(),
            transition: PageTransition::default(),
            duration: None,
            reverse_duration: None,
            maintain_state: true,
            opaque: true,
            barrier_color: None,
        }
    }

    /// Sets the settings.
    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.settings = settings;
        self
    }

    /// Sets the name.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.settings.name = Some(name.into());
        self
    }

    /// Sets the transition.
    #[must_use]
    pub fn transition(mut self, transition: PageTransition) -> Self {
        self.transition = transition;
        self
    }

    /// Sets the push duration (and the pop duration unless set apart).
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// Sets the pop duration.
    #[must_use]
    pub fn reverse_duration(mut self, duration: Duration) -> Self {
        self.reverse_duration = Some(duration);
        self
    }

    /// Sets whether the page stays built while covered.
    #[must_use]
    pub fn maintain_state(mut self, maintain_state: bool) -> Self {
        self.maintain_state = maintain_state;
        self
    }

    /// Sets whether the route is opaque (true by default).
    #[must_use]
    pub fn opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    /// Sets the barrier color (none by default).
    #[must_use]
    pub fn barrier_color(mut self, color: Option<Color>) -> Self {
        self.barrier_color = color;
        self
    }
}

impl Route for PageRoute {
    fn settings(&self) -> RouteSettings {
        self.settings.clone()
    }

    fn opaque(&self) -> bool {
        self.opaque
    }

    fn maintain_state(&self) -> bool {
        self.maintain_state
    }

    fn transition_duration(&self) -> Duration {
        self.duration
            .unwrap_or_else(|| self.transition.default_duration())
    }

    fn reverse_transition_duration(&self) -> Duration {
        self.reverse_duration
            .unwrap_or_else(|| self.transition_duration())
    }

    fn barrier_color(&self) -> Option<Color> {
        self.barrier_color
    }

    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget {
        (self.builder)(cx)
    }

    fn build_transitions(
        &self,
        cx: &mut BuildCx<'_>,
        animation: f64,
        secondary: f64,
        child: Widget,
    ) -> Widget {
        self.transition.build(cx, animation, secondary, child)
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
