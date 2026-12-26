//! [`SafeArea`], [`Placeholder`] and [`PrimaryScrollController`].

use molt_core::{Color, EdgeInsets, Offset, Rect, Size};
use molt_paint::{Canvas, Paint};

use crate::actions::{Actions, CallbackAction, ScrollIntent};
use crate::basic::{LimitedBox, Padding};
use crate::context::{BuildCx, EventCx};
use crate::custom::{CustomPaint, CustomPainter};
use crate::media_query::MediaQuery;
use crate::scrollable::{ScrollController, scroll_action};
use crate::widget::{InheritedWidget, IntoWidget, StatelessWidget, Widget};

/// The padding a safe area applies: per side, the media `padding` when the
/// side is enabled (`sides`: left, top, right, bottom), and at least
/// `minimum`.
pub fn safe_insets(padding: EdgeInsets, minimum: EdgeInsets, sides: [bool; 4]) -> EdgeInsets {
    let side = |enabled: bool, value: f64, min: f64| if enabled { value } else { 0.0 }.max(min);
    EdgeInsets {
        left: side(sides[0], padding.left, minimum.left),
        top: side(sides[1], padding.top, minimum.top),
        right: side(sides[2], padding.right, minimum.right),
        bottom: side(sides[3], padding.bottom, minimum.bottom),
    }
}

/// Insets its child by the [`MediaQuery`] padding (the parts of the view
/// covered by system UI), at least `minimum` on each side, and removes the
/// padding it used from the child's media query. Flutter's `SafeArea`
/// (without `maintainBottomViewPadding`).
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)] // Flutter's four side flags.
pub struct SafeArea {
    /// Pad the left side.
    pub left: bool,
    /// Pad the top side.
    pub top: bool,
    /// Pad the right side.
    pub right: bool,
    /// Pad the bottom side.
    pub bottom: bool,
    /// The smallest padding on each side.
    pub minimum: EdgeInsets,
    /// The child.
    pub child: Widget,
}

impl SafeArea {
    /// A safe area padding every side.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            left: true,
            top: true,
            right: true,
            bottom: true,
            minimum: EdgeInsets::ZERO,
            child: child.into_widget(),
        }
    }

    /// Sets which sides are padded.
    #[must_use]
    #[allow(clippy::fn_params_excessive_bools)] // Flutter's four side flags.
    pub fn sides(mut self, left: bool, top: bool, right: bool, bottom: bool) -> Self {
        self.left = left;
        self.top = top;
        self.right = right;
        self.bottom = bottom;
        self
    }

    /// Sets the minimum padding.
    #[must_use]
    pub fn minimum(mut self, minimum: EdgeInsets) -> Self {
        self.minimum = minimum;
        self
    }
}

impl StatelessWidget for SafeArea {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let sides = [self.left, self.top, self.right, self.bottom];
        let Some(data) = MediaQuery::maybe_of(cx) else {
            return Padding::new(safe_insets(EdgeInsets::ZERO, self.minimum, sides))
                .child(self.child.clone())
                .into_widget();
        };
        let insets = safe_insets(data.padding, self.minimum, sides);
        let p = data.padding;
        let remaining = EdgeInsets {
            left: if self.left { 0.0 } else { p.left },
            top: if self.top { 0.0 } else { p.top },
            right: if self.right { 0.0 } else { p.right },
            bottom: if self.bottom { 0.0 } else { p.bottom },
        };
        let inner = MediaQuery::new(data.with_padding(remaining), self.child.clone());
        Padding::new(insets).child(inner).into_widget()
    }
}

/// The default color of a [`Placeholder`]: blue grey 700.
pub const PLACEHOLDER_COLOR: Color = Color::from_argb32(0xFF45_5A64);

/// A box with a cross through it, standing in for a widget yet to be
/// written. Flutter's `Placeholder`: fills its constraints, or 400 by 400
/// where they are unbounded.
#[derive(Clone, Debug)]
pub struct Placeholder {
    /// The line color.
    pub color: Color,
    /// The line width.
    pub stroke_width: f64,
    /// The width where the constraints are unbounded.
    pub fallback_width: f64,
    /// The height where the constraints are unbounded.
    pub fallback_height: f64,
}

impl Default for Placeholder {
    fn default() -> Self {
        Self::new()
    }
}

impl Placeholder {
    /// A placeholder with Flutter's defaults.
    pub fn new() -> Self {
        Self {
            color: PLACEHOLDER_COLOR,
            stroke_width: 2.0,
            fallback_width: 400.0,
            fallback_height: 400.0,
        }
    }
}

/// Paints the placeholder's box and diagonals.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlaceholderPainter {
    color: Color,
    stroke_width: f64,
}

impl CustomPainter for PlaceholderPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let paint = Paint::stroke(self.color, self.stroke_width);
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        canvas.draw_rect(rect, &paint);
        canvas.draw_line(
            Offset::new(rect.right, rect.top),
            Offset::new(rect.left, rect.bottom),
            &paint,
        );
        canvas.draw_line(
            Offset::new(rect.left, rect.top),
            Offset::new(rect.right, rect.bottom),
            &paint,
        );
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

impl StatelessWidget for Placeholder {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let painter = PlaceholderPainter {
            color: self.color,
            stroke_width: self.stroke_width,
        };
        LimitedBox::new(self.fallback_width, self.fallback_height)
            .child(CustomPaint::new(painter).size(Size::new(f64::INFINITY, f64::INFINITY)))
            .into_widget()
    }
}

/// Makes `controller` the primary scroll controller of its subtree.
/// Flutter's `PrimaryScrollController`.
///
/// Besides [`of`](Self::of), it handles [`ScrollIntent`] (Page Up and Page
/// Down) for focused widgets below it that are not inside a scrollable,
/// scrolling the controller's scrollable, the way Flutter's `ScrollAction`
/// falls back to the primary scroll controller. Scroll views do not adopt
/// the controller on their own (Flutter's desktop default); pass it to the
/// scroll view.
#[derive(Clone, Debug)]
pub struct PrimaryScrollController {
    /// The controller.
    pub controller: ScrollController,
    /// The child.
    pub child: Widget,
}

impl PrimaryScrollController {
    /// Makes `controller` primary for `child`.
    pub fn new<M>(controller: ScrollController, child: impl IntoWidget<M>) -> Self {
        Self {
            controller,
            child: child.into_widget(),
        }
    }

    /// The nearest primary scroll controller.
    pub fn of(cx: &mut BuildCx<'_>) -> Option<ScrollController> {
        cx.depend_on::<PrimaryScrollMarker>().map(|m| m.controller)
    }
}

impl StatelessWidget for PrimaryScrollController {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let controller = self.controller;
        let actions = Actions::new(self.child.clone()).action::<ScrollIntent>(
            CallbackAction::new(move |cx: &mut EventCx<'_>, intent: &ScrollIntent| {
                if let Some(scrollable) = controller.scrollable(cx) {
                    scroll_action(cx, scrollable.element(), *intent);
                }
            })
            // Without a scrollable attached the keys go on to other handlers,
            // as Flutter's `ScrollAction.isEnabled` lets them.
            .enabled_when(move |owner, _| controller.has_clients(owner)),
        );
        PrimaryScrollMarker {
            controller,
            child: actions.into_widget(),
        }
        .into_widget()
    }
}

#[derive(Debug)]
struct PrimaryScrollMarker {
    controller: ScrollController,
    child: Widget,
}

impl InheritedWidget for PrimaryScrollMarker {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.controller != old.controller
    }
}
