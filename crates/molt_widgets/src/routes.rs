//! Popup routes: [`ModalBarrier`], [`RawDialogRoute`],
//! [`show_general_dialog`], and the popup menu positioning of Flutter's
//! `_PopupMenuRouteLayout` ([`PopupMenuLayout`]).

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_core::{BoxConstraints, Color, EdgeInsets, Offset, Size, TextDirection};

use crate::basic::{ColoredBox, SizedBox};
use crate::context::{BuildCx, Callback, EventCx, OwnerContext};
use crate::custom::SingleChildLayoutDelegate;
use crate::gesture_detector::GestureDetector;
use crate::listener::HitTestBehavior;
use crate::navigator::{Navigator, NavigatorHandle, Route, RouteId, RouteResultCallback, RouteSettings};
use crate::pages::RouteTransitionBuilder;
use crate::semantics::Semantics;
use crate::transitions::FadeTransition;
use crate::widget::{IntoWidget, StatelessWidget, Widget};

/// A full-size box that stops pointer events from reaching what is behind
/// it, optionally painted with `color`. Tapping it pops the enclosing
/// navigator's route when `dismissible` (or calls `on_dismiss` instead).
/// Flutter's `ModalBarrier`.
#[derive(Clone, Default)]
pub struct ModalBarrier {
    /// The fill color, if any.
    pub color: Option<Color>,
    /// Whether a tap dismisses.
    pub dismissible: bool,
    /// The semantics label of a dismissible barrier.
    pub semantics_label: Option<String>,
    /// Called on a dismissing tap instead of `maybe_pop`.
    pub on_dismiss: Option<Callback>,
}

impl fmt::Debug for ModalBarrier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModalBarrier")
            .field("color", &self.color)
            .field("dismissible", &self.dismissible)
            .field("semantics_label", &self.semantics_label)
            .finish_non_exhaustive()
    }
}

impl ModalBarrier {
    /// A barrier with `color` that does not dismiss.
    pub fn new(color: Option<Color>) -> Self {
        Self {
            color,
            ..Self::default()
        }
    }
}

impl StatelessWidget for ModalBarrier {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        let dismissible = self.dismissible;
        let on_dismiss = self.on_dismiss.clone();
        let fill = match self.color {
            Some(color) => ColoredBox::new(color).child(SizedBox::expand()).into_widget(),
            None => SizedBox::expand().into_widget(),
        };
        let detector = GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move |cx: &mut EventCx<'_>| {
                if !dismissible {
                    return;
                }
                match &on_dismiss {
                    Some(f) => f(cx),
                    None => {
                        if let Some(navigator) = Navigator::of_element(cx, element) {
                            navigator.maybe_pop(cx);
                        }
                    }
                }
            })
            .child(fill);
        match (&self.semantics_label, dismissible) {
            (Some(label), true) => Semantics::label(label.clone(), detector).into_widget(),
            _ => detector.into_widget(),
        }
    }
}

/// A route that shows a page above the current one, behind a barrier:
/// Flutter's `RawDialogRoute` (and the `PopupRoute` it builds on). Not
/// opaque, so the route below stays painted.
#[derive(Clone)]
pub struct RawDialogRoute {
    page_builder: Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>,
    settings: RouteSettings,
    barrier_color: Option<Color>,
    barrier_dismissible: bool,
    barrier_label: Option<String>,
    duration: Duration,
    transition: Option<RouteTransitionBuilder>,
}

/// Flutter's `PopupRoute`: here the same as [`RawDialogRoute`].
pub type PopupRoute = RawDialogRoute;

impl fmt::Debug for RawDialogRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawDialogRoute")
            .field("settings", &self.settings)
            .field("barrier_color", &self.barrier_color)
            .field("barrier_dismissible", &self.barrier_dismissible)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

/// The barrier color of [`show_general_dialog`]: black at 50 %.
pub const DEFAULT_DIALOG_BARRIER_COLOR: Color = Color::from_argb32(0x8000_0000);

impl RawDialogRoute {
    /// A dialog route with Flutter's `showGeneralDialog` defaults: a 50 %
    /// black barrier that does not dismiss, 200 ms, a linear fade.
    pub fn new(page_builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self {
            page_builder: Rc::new(page_builder),
            settings: RouteSettings::default(),
            barrier_color: Some(DEFAULT_DIALOG_BARRIER_COLOR),
            barrier_dismissible: false,
            barrier_label: None,
            duration: Duration::from_millis(200),
            transition: None,
        }
    }

    /// Sets the settings.
    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.settings = settings;
        self
    }

    /// Sets the barrier color.
    #[must_use]
    pub fn barrier_color(mut self, color: Option<Color>) -> Self {
        self.barrier_color = color;
        self
    }

    /// Sets whether tapping the barrier or Escape pops the route.
    #[must_use]
    pub fn barrier_dismissible(mut self, dismissible: bool) -> Self {
        self.barrier_dismissible = dismissible;
        self
    }

    /// Sets the barrier's semantics label.
    #[must_use]
    pub fn barrier_label(mut self, label: impl Into<String>) -> Self {
        self.barrier_label = Some(label.into());
        self
    }

    /// Sets the transition duration (both ways).
    #[must_use]
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Sets the transition.
    #[must_use]
    pub fn transition(mut self, f: impl Fn(&mut BuildCx<'_>, f64, f64, Widget) -> Widget + 'static) -> Self {
        self.transition = Some(Rc::new(f));
        self
    }
}

impl Route for RawDialogRoute {
    fn settings(&self) -> RouteSettings {
        self.settings.clone()
    }

    fn opaque(&self) -> bool {
        false
    }

    fn transition_duration(&self) -> Duration {
        self.duration
    }

    fn barrier_color(&self) -> Option<Color> {
        self.barrier_color
    }

    fn barrier_dismissible(&self) -> bool {
        self.barrier_dismissible
    }

    fn barrier_label(&self) -> Option<String> {
        self.barrier_label.clone()
    }

    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget {
        (self.page_builder)(cx)
    }

    fn build_transitions(
        &self,
        cx: &mut BuildCx<'_>,
        animation: f64,
        secondary: f64,
        child: Widget,
    ) -> Widget {
        match &self.transition {
            Some(f) => f(cx, animation, secondary, child),
            None => FadeTransition::new(animation).child(child).into_widget(),
        }
    }
}

/// Pushes `dialog` on `navigator`. Flutter's `showGeneralDialog`; build
/// the route with [`RawDialogRoute::new`] and its setters for the page
/// builder, barrier options and transition. `on_result` gets the value the
/// dialog is popped with.
pub fn show_general_dialog(
    cx: &mut impl OwnerContext,
    navigator: NavigatorHandle,
    dialog: RawDialogRoute,
    on_result: Option<RouteResultCallback>,
) -> Option<RouteId> {
    navigator.push(cx, dialog, on_result)
}

// ---------------------------------------------------------------------------
// Popup menu positioning.

/// Distance a popup menu keeps from the screen edges. Flutter's
/// `_kMenuScreenPadding`.
pub const MENU_SCREEN_PADDING: f64 = 8.0;

/// Vertical padding above the first item of a popup menu. Flutter's
/// `_kMenuVerticalPadding`.
pub const MENU_VERTICAL_PADDING: f64 = 8.0;

/// A rectangle given by its distances to the edges of a container.
/// Flutter's `RelativeRect`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RelativeRect {
    /// Distance from the container's left edge.
    pub left: f64,
    /// Distance from the container's top edge.
    pub top: f64,
    /// Distance from the container's right edge.
    pub right: f64,
    /// Distance from the container's bottom edge.
    pub bottom: f64,
}

impl RelativeRect {
    /// A relative rectangle from its four distances.
    pub const fn from_ltrb(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// Places a popup menu next to the button that opened it. A port of
/// Flutter's `_PopupMenuRouteLayout`, without display features (the whole
/// container is one screen).
///
/// `position` is the button's rectangle relative to the overlay.
/// `item_heights` are the menu items' heights, used with
/// `selected_index` to put the selected item over the button.
#[derive(Clone, Debug, PartialEq)]
pub struct PopupMenuLayout {
    /// The button's rectangle within the overlay.
    pub position: RelativeRect,
    /// The heights of the menu items.
    pub item_heights: Vec<f64>,
    /// The item to center on the button, if any.
    pub selected_index: Option<usize>,
    /// Which way a menu grows when the button is centered.
    pub text_direction: TextDirection,
    /// Extra padding to keep from the edges (the media padding).
    pub padding: EdgeInsets,
}

impl PopupMenuLayout {
    /// A layout for a menu opened at `position`, nothing selected.
    pub fn new(position: RelativeRect) -> Self {
        Self {
            position,
            item_heights: Vec::new(),
            selected_index: None,
            text_direction: TextDirection::Ltr,
            padding: EdgeInsets::ZERO,
        }
    }

    /// The menu's constraints: at most the overlay minus 8 pixels and the
    /// padding on each side.
    pub fn constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        let p = self.padding;
        let s = MENU_SCREEN_PADDING;
        BoxConstraints::loose(constraints.biggest()).deflate(EdgeInsets {
            left: s + p.left,
            top: s + p.top,
            right: s + p.right,
            bottom: s + p.bottom,
        })
    }

    /// Where the menu of `child_size` goes in an overlay of `size`.
    pub fn position_for_child(&self, size: Size, child_size: Size) -> Offset {
        let position = self.position;
        let mut y = position.top;
        if let Some(selected) = self.selected_index {
            let button_height = size.height - position.top - position.bottom;
            let mut selected_offset = MENU_VERTICAL_PADDING;
            selected_offset += self.item_heights.iter().take(selected).sum::<f64>();
            selected_offset += self.item_heights.get(selected).copied().unwrap_or(0.0) / 2.0;
            y = y + button_height / 2.0 - selected_offset;
        }
        let grow_left = size.width - position.right - child_size.width;
        let x = if position.left > position.right {
            grow_left
        } else if position.left < position.right {
            position.left
        } else {
            match self.text_direction {
                TextDirection::Rtl => grow_left,
                TextDirection::Ltr => position.left,
            }
        };
        self.fit_inside_screen(size, child_size, Offset::new(x, y))
    }

    /// Flutter's `_fitInsideScreen` for a screen covering the overlay,
    /// with its quirk kept: a menu above the top edge goes to the padding
    /// without the screen's top.
    fn fit_inside_screen(&self, size: Size, child_size: Size, wanted: Offset) -> Offset {
        let p = self.padding;
        let s = MENU_SCREEN_PADDING;
        let (left, top, right, bottom) = (0.0, 0.0, size.width, size.height);
        let mut x = wanted.dx;
        let mut y = wanted.dy;
        if x < left + s + p.left {
            x = left + s + p.left;
        } else if x + child_size.width > right - s - p.right {
            x = right - child_size.width - s - p.right;
        }
        if y < top + s + p.top {
            y = s + p.top;
        } else if y + child_size.height > bottom - s - p.bottom {
            y = bottom - child_size.height - s - p.bottom;
        }
        Offset::new(x, y)
    }
}

impl SingleChildLayoutDelegate for PopupMenuLayout {
    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        self.constraints_for_child(constraints)
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        self.position_for_child(size, child_size)
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}
