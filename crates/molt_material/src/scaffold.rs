//! Flutter's `Scaffold`: the basic Material page layout.

use molt_core::{BoxConstraints, Color, Offset, Size, TextDirection};
use molt_widgets::{IntoWidget, MultiChildLayoutCx, MultiChildLayoutDelegate, Widget};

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
/// navigation bar and persistent footer at the bottom, the body in
/// between, the banner under the app bar, the bottom sheet and snack bar
/// at the bottom of the body, the floating action button over the body
/// (moved up above a fixed snack bar and half over a bottom sheet) and the
/// drawers over everything. Flutter's `_ScaffoldLayout`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaffoldLayout {
    /// Where the button floats.
    pub fab_location: FloatingActionButtonLocation,
    /// Reading direction (start and end).
    pub text_direction: TextDirection,
    /// Whether the snack bar floats (above the button) rather than sitting
    /// at the bottom of the body.
    pub snack_bar_floating: bool,
    /// Whether the banner pushes the body down (a flat banner does).
    pub banner_pushes_body: bool,
    /// Space taken at the bottom by the on-screen keyboard, when the
    /// scaffold avoids it.
    pub bottom_view_inset: f64,
    /// The safe area padding at the bottom (a floating snack bar stays
    /// above it).
    pub bottom_padding: f64,
}

impl ScaffoldLayout {
    /// A layout with the button at `fab_location` and nothing else set.
    pub fn new(fab_location: FloatingActionButtonLocation, text_direction: TextDirection) -> Self {
        Self {
            fab_location,
            text_direction,
            snack_bar_floating: false,
            banner_pushes_body: false,
            bottom_view_inset: 0.0,
            bottom_padding: 0.0,
        }
    }
}

impl MultiChildLayoutDelegate for ScaffoldLayout {
    fn perform_layout(&self, cx: &mut MultiChildLayoutCx<'_, '_>, size: Size) {
        let full_width = BoxConstraints::new(size.width, size.width, 0.0, size.height);
        let mut content_top = 0.0;
        if cx.has_child("app_bar") {
            content_top = cx.layout_child("app_bar", full_width).height;
            cx.position_child("app_bar", Offset::ZERO);
        }
        let mut bottom_widgets = 0.0;
        if cx.has_child("bottom_navigation_bar") {
            let h = cx.layout_child("bottom_navigation_bar", full_width).height;
            bottom_widgets += h;
            cx.position_child(
                "bottom_navigation_bar",
                Offset::new(0.0, (size.height - h).max(0.0)),
            );
        }
        if cx.has_child("persistent_footer") {
            bottom_widgets += cx.layout_child("persistent_footer", full_width).height;
            let y = (size.height - bottom_widgets).max(0.0);
            cx.position_child("persistent_footer", Offset::new(0.0, y));
        }
        let content_bottom = (size.height - self.bottom_view_inset.max(bottom_widgets)).max(0.0);
        let mut body_top = content_top;
        if cx.has_child("banner") {
            let h = cx.layout_child("banner", full_width).height;
            cx.position_child("banner", Offset::new(0.0, content_top));
            if self.banner_pushes_body {
                body_top += h;
            }
        }
        if cx.has_child("body") {
            let c = BoxConstraints::new(size.width, size.width, 0.0, (content_bottom - body_top).max(0.0));
            cx.layout_child("body", c);
            cx.position_child("body", Offset::new(0.0, body_top));
        }
        let mut sheet_height = 0.0;
        if cx.has_child("bottom_sheet") {
            let c = BoxConstraints::new(0.0, size.width, 0.0, (content_bottom - content_top).max(0.0));
            let s = cx.layout_child("bottom_sheet", c);
            sheet_height = s.height;
            let x = (size.width - s.width) / 2.0;
            cx.position_child("bottom_sheet", Offset::new(x, content_bottom - s.height));
        }
        let snack_height = if cx.has_child("snack_bar") {
            cx.layout_child("snack_bar", full_width).height
        } else {
            0.0
        };
        let mut fab_top = None;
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
            let mut y = content_bottom - FAB_MARGIN - s.height;
            if snack_height > 0.0 && !self.snack_bar_floating {
                y = y.min(content_bottom - snack_height - s.height - FAB_MARGIN);
            }
            if sheet_height > 0.0 {
                y = y.min(content_bottom - sheet_height - s.height / 2.0);
            }
            if s.height > 0.0 {
                fab_top = Some(y);
            }
            cx.position_child("fab", Offset::new(x, y));
        }
        if cx.has_child("snack_bar") {
            let base = match (self.snack_bar_floating, fab_top) {
                (true, Some(top)) => top,
                (true, None) => content_bottom.min(size.height - self.bottom_padding),
                (false, _) => content_bottom,
            };
            cx.position_child("snack_bar", Offset::new(0.0, base - snack_height));
        }
        for id in ["drawer", "end_drawer"] {
            if cx.has_child(id) {
                cx.layout_child(id, BoxConstraints::tight(size));
                cx.position_child(id, Offset::ZERO);
            }
        }
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// The basic Material page: an app bar, a body, a floating action button,
/// a bottom navigation bar, drawers, a bottom sheet and the snack bars and
/// banners of the enclosing
/// [`ScaffoldMessenger`](crate::ScaffoldMessenger), on the theme's
/// background. Flutter's `Scaffold`. Get a handle to open the drawers
/// with [`Scaffold::of`].
#[derive(Clone, Debug)]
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
    /// Slides in from the start side, usually a [`Drawer`](crate::Drawer).
    pub drawer: Option<Widget>,
    /// Slides in from the end side.
    pub end_drawer: Option<Widget>,
    /// The scrim over the body while a drawer is open; black at 54 % when
    /// unset.
    pub drawer_scrim_color: Option<Color>,
    /// Width of the edge strip that opens a drawer by dragging; 20 plus
    /// the safe area padding when unset.
    pub drawer_edge_drag_width: Option<f64>,
    /// Whether dragging from the start edge opens the drawer.
    pub drawer_enable_open_drag_gesture: bool,
    /// Whether dragging from the end edge opens the end drawer.
    pub end_drawer_enable_open_drag_gesture: bool,
    /// A persistent sheet at the bottom of the body, centered.
    pub bottom_sheet: Option<Widget>,
    /// Buttons in a row above the bottom navigation bar.
    pub persistent_footer_buttons: Vec<Widget>,
    /// Whether the body shrinks to stay above the on-screen keyboard
    /// (the media query's bottom view inset).
    pub resize_to_avoid_bottom_inset: bool,
}

impl Default for Scaffold {
    fn default() -> Self {
        Self {
            app_bar: None,
            body: None,
            floating_action_button: None,
            floating_action_button_location: FloatingActionButtonLocation::default(),
            bottom_navigation_bar: None,
            background_color: None,
            drawer: None,
            end_drawer: None,
            drawer_scrim_color: None,
            drawer_edge_drag_width: None,
            drawer_enable_open_drag_gesture: true,
            end_drawer_enable_open_drag_gesture: true,
            bottom_sheet: None,
            persistent_footer_buttons: Vec::new(),
            resize_to_avoid_bottom_inset: true,
        }
    }
}

impl Scaffold {
    /// An empty scaffold.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the drawer.
    #[must_use]
    pub fn drawer<M>(mut self, drawer: impl IntoWidget<M>) -> Self {
        self.drawer = Some(drawer.into_widget());
        self
    }

    /// Sets the end drawer.
    #[must_use]
    pub fn end_drawer<M>(mut self, drawer: impl IntoWidget<M>) -> Self {
        self.end_drawer = Some(drawer.into_widget());
        self
    }

    /// Sets the drawer scrim color.
    #[must_use]
    pub fn drawer_scrim_color(mut self, color: Color) -> Self {
        self.drawer_scrim_color = Some(color);
        self
    }

    /// Sets whether dragging from the edges opens the drawers.
    #[must_use]
    pub fn drawer_enable_open_drag_gesture(mut self, enable: bool) -> Self {
        self.drawer_enable_open_drag_gesture = enable;
        self.end_drawer_enable_open_drag_gesture = enable;
        self
    }

    /// Sets the persistent bottom sheet.
    #[must_use]
    pub fn bottom_sheet<M>(mut self, sheet: impl IntoWidget<M>) -> Self {
        self.bottom_sheet = Some(sheet.into_widget());
        self
    }

    /// Sets the persistent footer buttons.
    #[must_use]
    pub fn persistent_footer_buttons(mut self, buttons: impl IntoIterator<Item = Widget>) -> Self {
        self.persistent_footer_buttons = buttons.into_iter().collect();
        self
    }

    /// Sets whether the body avoids the on-screen keyboard.
    #[must_use]
    pub fn resize_to_avoid_bottom_inset(mut self, resize: bool) -> Self {
        self.resize_to_avoid_bottom_inset = resize;
        self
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

// The scaffold's state and build live in `drawer.rs`.
