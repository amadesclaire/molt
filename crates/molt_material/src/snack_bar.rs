//! Flutter's `SnackBar` and `SnackBarAction`, Material 3. Show one with
//! [`ScaffoldMessengerHandle::show_snack_bar`](crate::ScaffoldMessengerHandle::show_snack_bar).

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Curve, Interval, curves};
use molt_core::{Alignment, BoxConstraints, Color, EdgeInsets, TextDirection};
use molt_widgets::{
    Align, BuildCx, Callback, ConstrainedBox, DefaultTextStyle, Directionality, DismissDirection,
    Dismissible, EventCx, Expanded, FadeTransition, HitTestBehavior, IntoWidget, Key, Padding, Row,
    SafeArea, StatelessWidget, Widget,
};

use crate::buttons::TextButton;
use crate::icon_button::IconButton;
use crate::icons::{Icon, Icons};
use crate::material::Material;
use crate::scaffold_messenger::ScaffoldMessengerHandle;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// How long a snack bar stays up once shown, Flutter's
/// `_snackBarDisplayDuration`.
pub const SNACK_BAR_DISPLAY_DURATION: Duration = Duration::from_secs(4);
/// How long a snack bar takes to come in and to go, Flutter's
/// `_snackBarTransitionDuration`.
pub const SNACK_BAR_TRANSITION_DURATION: Duration = Duration::from_millis(250);
/// Vertical padding of a snack bar's content, Flutter's
/// `_singleLineVerticalPadding`.
pub const SNACK_BAR_VERTICAL_PADDING: f64 = 14.0;
/// Margin around a floating snack bar, Material 3's `insetPadding`.
pub const SNACK_BAR_FLOATING_MARGIN: EdgeInsets = EdgeInsets {
    left: 15.0,
    top: 5.0,
    right: 15.0,
    bottom: 10.0,
};

/// Where a snack bar shows. Flutter's `SnackBarBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SnackBarBehavior {
    /// Full width at the bottom of the body, above the bottom navigation
    /// bar; the floating action button moves up above it.
    #[default]
    Fixed,
    /// A rounded card with margins, above the floating action button.
    Floating,
}

/// Why a snack bar went away. Flutter's `SnackBarClosedReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SnackBarClosedReason {
    /// Its action was pressed.
    Action,
    /// Its close icon was pressed, or it was dismissed another way.
    Dismiss,
    /// It was swiped away.
    Swipe,
    /// It was hidden with an animation.
    Hide,
    /// It was removed without animation.
    Remove,
    /// Its display duration ran out.
    Timeout,
}

/// Overrides for [`SnackBar`]s. Flutter's `SnackBarThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct SnackBarThemeData {
    pub background_color: Option<Color>,
    pub action_text_color: Option<Color>,
    pub content_text_style: Option<molt_text::TextStyle>,
    pub elevation: Option<f64>,
    pub shape: Option<MaterialShape>,
    pub behavior: Option<SnackBarBehavior>,
    pub width: Option<f64>,
    pub inset_padding: Option<EdgeInsets>,
    pub close_icon_color: Option<Color>,
    pub dismiss_direction: Option<DismissDirection>,
}

/// The button at the end of a [`SnackBar`]. Flutter's `SnackBarAction`.
/// Pressing it calls `on_pressed` and hides the snack bar.
#[derive(Clone)]
pub struct SnackBarAction {
    /// The button text.
    pub label: String,
    /// Called when pressed.
    pub on_pressed: Callback,
    /// Text color; the theme's inverse primary when unset.
    pub text_color: Option<Color>,
}

impl fmt::Debug for SnackBarAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SnackBarAction")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl SnackBarAction {
    /// An action labelled `label`.
    pub fn new(label: impl Into<String>, on_pressed: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        Self {
            label: label.into(),
            on_pressed: Rc::new(on_pressed),
            text_color: None,
        }
    }
}

/// A short message at the bottom of the screen, with an optional action.
/// Flutter's `SnackBar` with Material 3 defaults.
///
/// Show it with a [`ScaffoldMessengerHandle`]: the nearest
/// [`Scaffold`](crate::Scaffold) places it and animates it. Built anywhere
/// else it shows as it looks fully shown. A shown snack bar can be swiped
/// away (down by default), which removes it with
/// [`SnackBarClosedReason::Swipe`]. A fixed snack bar keeps its content
/// out of the bottom safe area padding, extending its fill under it. Not
/// ported: the action moving to its own line when it is long.
#[derive(Clone, Debug)]
pub struct SnackBar {
    /// The message, usually a `Text`.
    pub content: Widget,
    /// The action button.
    pub action: Option<SnackBarAction>,
    /// Fixed or floating; the theme's, else fixed, when unset.
    pub behavior: Option<SnackBarBehavior>,
    /// How long it stays up once shown.
    pub duration: Duration,
    /// Fill; the theme's inverse surface when unset.
    pub background_color: Option<Color>,
    /// Elevation; 6 when unset.
    pub elevation: Option<f64>,
    /// Margin of a floating snack bar; 15, 5, 15, 10 when unset.
    pub margin: Option<EdgeInsets>,
    /// Width of a floating snack bar (instead of horizontal margins).
    pub width: Option<f64>,
    /// Shape; floating ones are rounded by 4 when unset.
    pub shape: Option<MaterialShape>,
    /// Whether a close button is shown.
    pub show_close_icon: bool,
    /// Which way it can be swiped away; the theme's, else down, when unset.
    pub dismiss_direction: Option<DismissDirection>,
}

impl SnackBar {
    /// A snack bar showing `content` for four seconds.
    pub fn new<M>(content: impl IntoWidget<M>) -> Self {
        Self {
            content: content.into_widget(),
            action: None,
            behavior: None,
            duration: SNACK_BAR_DISPLAY_DURATION,
            background_color: None,
            elevation: None,
            margin: None,
            width: None,
            shape: None,
            show_close_icon: false,
            dismiss_direction: None,
        }
    }

    /// Sets which way it can be swiped away.
    #[must_use]
    pub fn dismiss_direction(mut self, direction: DismissDirection) -> Self {
        self.dismiss_direction = Some(direction);
        self
    }

    /// Sets the action.
    #[must_use]
    pub fn action(mut self, action: SnackBarAction) -> Self {
        self.action = Some(action);
        self
    }

    /// Sets the behavior.
    #[must_use]
    pub fn behavior(mut self, behavior: SnackBarBehavior) -> Self {
        self.behavior = Some(behavior);
        self
    }

    /// Sets the display duration.
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Sets the background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the width of a floating snack bar.
    #[must_use]
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    /// Shows a close button.
    #[must_use]
    pub fn show_close_icon(mut self, show: bool) -> Self {
        self.show_close_icon = show;
        self
    }

    /// The behavior in effect under `theme`.
    pub fn effective_behavior(&self, theme: &SnackBarThemeData) -> SnackBarBehavior {
        self.behavior.or(theme.behavior).unwrap_or_default()
    }
}

/// How a snack bar shown by a messenger is animated: set by the
/// [`Scaffold`](crate::Scaffold) around the snack bar it places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SnackBarPresentation {
    /// The snack bar's animation, 0 to 1.
    pub(crate) animation: f64,
    /// Whether it is going away.
    pub(crate) hiding: bool,
    /// The messenger that shows it.
    pub(crate) messenger: ScaffoldMessengerHandle,
}

#[derive(Debug)]
pub(crate) struct SnackBarPresentationScope {
    pub(crate) data: SnackBarPresentation,
    pub(crate) child: Widget,
}

impl molt_widgets::InheritedWidget for SnackBarPresentationScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.data != old.data
    }
}

/// The height factor and opacity of a snack bar at `animation`. Fixed
/// snack bars grow from the bottom (fast out, slow in) at full opacity;
/// floating ones grow (ease in out quart, gone at once on the way out) and
/// fade in (an ease-in-circ interval from 0.4 to 0.6). Flutter's Material 3
/// snack bar curves.
pub fn snack_bar_transition_values(behavior: SnackBarBehavior, animation: f64, hiding: bool) -> (f64, f64) {
    match behavior {
        SnackBarBehavior::Fixed => (curves::FAST_OUT_SLOW_IN.transform(animation), 1.0),
        SnackBarBehavior::Floating => {
            let height = if hiding {
                if animation > 0.0 { 1.0 } else { 0.0 }
            } else {
                curves::EASE_IN_OUT_QUART.transform(animation)
            };
            let opacity = Interval::with_curve(0.4, 0.6, curves::EASE_IN_CIRC).transform(animation);
            (height, opacity)
        }
    }
}

impl StatelessWidget for SnackBar {
    #[allow(clippy::too_many_lines, reason = "one table of defaults or one widget tree")]
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let st = &theme.snack_bar_theme;
        let presentation = cx.depend_on::<SnackBarPresentationScope>().map(|s| s.data);
        let behavior = self.effective_behavior(st);
        let floating = behavior == SnackBarBehavior::Floating;
        let direction = Directionality::maybe_of(cx).unwrap_or(TextDirection::Ltr);
        let content_style = st.content_text_style.clone().unwrap_or_else(|| {
            theme
                .text_theme
                .body_medium
                .clone()
                .with_color(scheme.on_inverse_surface)
        });
        let mut row = vec![
            Expanded::new(
                Padding::new(EdgeInsets::symmetric(0.0, SNACK_BAR_VERTICAL_PADDING))
                    .child(DefaultTextStyle::new(content_style, self.content.clone())),
            )
            .into_widget(),
        ];
        let messenger = presentation.map(|p| p.messenger);
        if let Some(action) = &self.action {
            let color = action
                .text_color
                .or(st.action_text_color)
                .unwrap_or(scheme.inverse_primary);
            let on_pressed = Rc::clone(&action.on_pressed);
            let button = TextButton::new(molt_widgets::Text::new(action.label.clone())).on_pressed(
                move |cx: &mut EventCx<'_>| {
                    on_pressed(cx);
                    if let Some(m) = messenger {
                        m.hide_current_snack_bar(cx, SnackBarClosedReason::Action);
                    }
                },
            );
            let button = button.style(
                crate::ButtonStyle::new()
                    .foreground_color(color)
                    .with_overlay_color(crate::WidgetStateProperty::resolve_with(
                        move |s: crate::WidgetStates| {
                            if s.is_pressed() || s.is_focused() {
                                color.scale_alpha(0.1)
                            } else if s.is_hovered() {
                                color.scale_alpha(0.08)
                            } else {
                                Color::TRANSPARENT
                            }
                        },
                    )),
            );
            row.push(
                Padding::new(EdgeInsets::symmetric(8.0, 0.0))
                    .child(button)
                    .into_widget(),
            );
        }
        if self.show_close_icon {
            let color = st.close_icon_color.unwrap_or(scheme.on_inverse_surface);
            row.push(
                IconButton::new(Icon::new(Icons::close()).color(color))
                    .on_pressed(move |cx| {
                        if let Some(m) = messenger {
                            m.hide_current_snack_bar(cx, SnackBarClosedReason::Dismiss);
                        }
                    })
                    .into_widget(),
            );
        }
        let end = if self.action.is_some() || self.show_close_icon {
            0.0
        } else {
            16.0
        };
        let (start_pad, end_pad) = match direction {
            TextDirection::Ltr => (16.0, end),
            TextDirection::Rtl => (end, 16.0),
        };
        let mut body = Padding::new(EdgeInsets::ltrb(start_pad, 0.0, end_pad, 0.0))
            .child(Row::new(row))
            .into_widget();
        if !floating {
            body = SafeArea::new(body).sides(true, false, true, true).into_widget();
        }
        let shape = self.shape.or(st.shape).unwrap_or(if floating {
            MaterialShape::rounded(4.0)
        } else {
            MaterialShape::Rectangle
        });
        let mut snack = Material::new()
            .color(
                self.background_color
                    .or(st.background_color)
                    .unwrap_or(scheme.inverse_surface),
            )
            .elevation(self.elevation.or(st.elevation).unwrap_or(6.0))
            .shadow_color(scheme.shadow)
            .shape(shape)
            .child(body)
            .into_widget();
        if floating {
            let margin = self
                .margin
                .or(st.inset_padding)
                .unwrap_or(SNACK_BAR_FLOATING_MARGIN);
            snack = match self.width.or(st.width) {
                Some(width) => Padding::new(EdgeInsets::ltrb(0.0, margin.top, 0.0, margin.bottom))
                    .child(Align::new(Alignment::CENTER).child(
                        ConstrainedBox::new(BoxConstraints::tight_for(Some(width), None)).child(snack),
                    ))
                    .into_widget(),
                None => Padding::new(margin).child(snack).into_widget(),
            };
        }
        let Some(p) = presentation else {
            return snack;
        };
        let direction = self
            .dismiss_direction
            .or(st.dismiss_direction)
            .unwrap_or(DismissDirection::Down);
        let messenger = p.messenger;
        let snack = Dismissible::new(snack)
            .direction(direction)
            .resize_duration(None)
            .behavior(HitTestBehavior::DeferToChild)
            .on_dismissed(move |cx, _| {
                messenger.remove_current_snack_bar_with_reason(cx, SnackBarClosedReason::Swipe);
            })
            .into_widget()
            .with_key(Key::value("dismissible"));
        let (height, opacity) = snack_bar_transition_values(behavior, p.animation, p.hiding);
        if floating {
            FadeTransition::new(opacity)
                .child(
                    Align::new(Alignment::BOTTOM_LEFT)
                        .factors(None, Some(height))
                        .child(snack),
                )
                .into_widget()
        } else {
            Align::new(Alignment::TOP_LEFT)
                .factors(None, Some(height))
                .child(snack)
                .into_widget()
        }
    }
}
