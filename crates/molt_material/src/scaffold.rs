//! Flutter's `Scaffold`: the basic Material page layout.

use molt_core::{BoxConstraints, Color, Offset, Size, TextDirection};
use molt_widgets::{
    BuildCx, CustomMultiChildLayout, Directionality, IntoWidget, LayoutId, MultiChildLayoutCx,
    MultiChildLayoutDelegate, StatelessWidget, Widget,
};

use crate::material::Material;
use crate::theme::Theme;

/// Margin between a floating action button and the edges of the body,
/// Flutter's `kFloatingActionButtonMargin`.
pub const FAB_MARGIN: f64 = 16.0;

/// Where a [`Scaffold`] puts its floating action button. Flutter's
/// `FloatingActionButtonLocation` (the float variants).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatingActionButtonLocation {
    /// Bottom end corner of the body.
    #[default]
    EndFloat,
    /// Bottom center of the body.
    CenterFloat,
    /// Bottom start corner of the body.
    StartFloat,
}

/// Places the parts of a [`Scaffold`]: the app bar at the top, the bottom
/// navigation bar at the bottom, the body in between and the floating
/// action button over the body. Flutter's `_ScaffoldLayout`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaffoldLayout {
    /// Where the button floats.
    pub fab_location: FloatingActionButtonLocation,
    /// Reading direction (start and end).
    pub text_direction: TextDirection,
}

impl MultiChildLayoutDelegate for ScaffoldLayout {
    fn perform_layout(&self, cx: &mut MultiChildLayoutCx<'_, '_>, size: Size) {
        let full_width = BoxConstraints::new(size.width, size.width, 0.0, size.height);
        let mut content_top = 0.0;
        if cx.has_child("app_bar") {
            content_top = cx.layout_child("app_bar", full_width).height;
            cx.position_child("app_bar", Offset::ZERO);
        }
        let mut content_bottom = size.height;
        if cx.has_child("bottom_navigation_bar") {
            let h = cx.layout_child("bottom_navigation_bar", full_width).height;
            content_bottom = (size.height - h).max(content_top);
            cx.position_child("bottom_navigation_bar", Offset::new(0.0, content_bottom));
        }
        if cx.has_child("body") {
            let c = BoxConstraints::new(
                size.width,
                size.width,
                0.0,
                (content_bottom - content_top).max(0.0),
            );
            cx.layout_child("body", c);
            cx.position_child("body", Offset::new(0.0, content_top));
        }
        if cx.has_child("fab") {
            let s = cx.layout_child("fab", BoxConstraints::loose(size));
            let rtl = self.text_direction == TextDirection::Rtl;
            let start = FAB_MARGIN;
            let end = size.width - FAB_MARGIN - s.width;
            let x = match self.fab_location {
                FloatingActionButtonLocation::EndFloat => {
                    if rtl {
                        start
                    } else {
                        end
                    }
                }
                FloatingActionButtonLocation::StartFloat => {
                    if rtl {
                        end
                    } else {
                        start
                    }
                }
                FloatingActionButtonLocation::CenterFloat => (size.width - s.width) / 2.0,
            };
            let y = content_bottom - FAB_MARGIN - s.height;
            cx.position_child("fab", Offset::new(x, y));
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// The basic Material page: an app bar, a body, a floating action button
/// and a bottom navigation bar on the theme's background. Flutter's
/// `Scaffold`, without drawers, snack bars or bottom sheets.
#[derive(Clone, Debug, Default)]
pub struct Scaffold {
    /// At the top, usually an [`AppBar`](crate::AppBar).
    pub app_bar: Option<Widget>,
    /// The content, given the full width and the height between the bars.
    pub body: Option<Widget>,
    /// Floats over the body, usually a
    /// [`FloatingActionButton`](crate::FloatingActionButton).
    pub floating_action_button: Option<Widget>,
    /// Where the button floats.
    pub floating_action_button_location: FloatingActionButtonLocation,
    /// At the bottom, usually a [`NavigationBar`](crate::NavigationBar).
    pub bottom_navigation_bar: Option<Widget>,
    /// Background; the theme's scaffold background when unset.
    pub background_color: Option<Color>,
}

impl Scaffold {
    /// An empty scaffold.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the app bar.
    pub fn app_bar<M>(mut self, app_bar: impl IntoWidget<M>) -> Self {
        self.app_bar = Some(app_bar.into_widget());
        self
    }

    /// Sets the body.
    pub fn body<M>(mut self, body: impl IntoWidget<M>) -> Self {
        self.body = Some(body.into_widget());
        self
    }

    /// Sets the floating action button.
    pub fn floating_action_button<M>(mut self, fab: impl IntoWidget<M>) -> Self {
        self.floating_action_button = Some(fab.into_widget());
        self
    }

    /// Sets where the floating action button floats.
    pub fn floating_action_button_location(mut self, location: FloatingActionButtonLocation) -> Self {
        self.floating_action_button_location = location;
        self
    }

    /// Sets the bottom navigation bar.
    pub fn bottom_navigation_bar<M>(mut self, bar: impl IntoWidget<M>) -> Self {
        self.bottom_navigation_bar = Some(bar.into_widget());
        self
    }

    /// Sets the background color.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }
}

impl StatelessWidget for Scaffold {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let text_direction = Directionality::maybe_of(cx).unwrap_or(TextDirection::Ltr);
        // Paint order: body, bars, then the button on top.
        let slots = [
            ("body", &self.body),
            ("app_bar", &self.app_bar),
            ("bottom_navigation_bar", &self.bottom_navigation_bar),
            ("fab", &self.floating_action_button),
        ];
        let children = slots
            .into_iter()
            .filter_map(|(id, w)| w.as_ref().map(|w| LayoutId::new(id, w.clone()).into_widget()));
        let layout = CustomMultiChildLayout::new(
            ScaffoldLayout {
                fab_location: self.floating_action_button_location,
                text_direction,
            },
            children,
        );
        Material::new()
            .color(self.background_color.unwrap_or(theme.scaffold_background_color))
            .child(layout)
            .into_widget()
    }
}
