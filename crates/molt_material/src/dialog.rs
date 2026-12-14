//! Flutter's `Dialog`, `AlertDialog`, `SimpleDialog`, `DialogRoute` and
//! `showDialog`, Material 3.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{Curve, curves};
use molt_core::{
    Alignment, BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, MainAxisAlignment, MainAxisSize,
};
use molt_text::TextAlign;
use molt_widgets::{
    Align, BuildCx, Callback, Column, ConstrainedBox, DefaultTextStyle, EventCx, FadeTransition, Flexible,
    IntoWidget, IntrinsicWidth, MediaQuery, NavigatorHandle, OwnerContext, Padding, Route, RouteId,
    RouteResultCallback, RouteSettings, Row, SafeArea, ScaleTransition, SingleChildScrollView,
    StatelessWidget, Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::material::Material;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// How long a dialog takes to come in and to go, Flutter's `DialogRoute`
/// duration.
pub const DIALOG_TRANSITION_DURATION: Duration = Duration::from_millis(150);
/// The narrowest a dialog gets.
pub const DIALOG_MIN_WIDTH: f64 = 280.0;
/// The widest a dialog gets.
pub const DIALOG_MAX_WIDTH: f64 = 560.0;
/// The space a dialog keeps from the screen edges, Flutter's
/// `_defaultInsetPadding`.
pub const DIALOG_INSET_PADDING: EdgeInsets = EdgeInsets {
    left: 40.0,
    top: 24.0,
    right: 40.0,
    bottom: 24.0,
};
/// The barrier behind a dialog: black at 54 %.
pub const DIALOG_BARRIER_COLOR: Color = Color::from_argb32(0x8A00_0000);

/// Overrides for dialogs. Flutter's `DialogThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct DialogThemeData {
    pub background_color: Option<Color>,
    pub elevation: Option<f64>,
    pub shadow_color: Option<Color>,
    pub shape: Option<MaterialShape>,
    pub alignment: Option<Alignment>,
    pub icon_color: Option<Color>,
    pub title_text_style: Option<molt_text::TextStyle>,
    pub content_text_style: Option<molt_text::TextStyle>,
    pub actions_padding: Option<EdgeInsets>,
    pub barrier_color: Option<Color>,
    pub inset_padding: Option<EdgeInsets>,
}

/// The scale and opacity of a dialog at animation value `t`: it fades in
/// (ease out) while it grows from 90 % (ease out). Flutter's Material 3
/// dialog only fades; the scale is an approximation of the Material 3
/// motion spec.
pub fn dialog_transition_values(t: f64) -> (f64, f64) {
    let eased = curves::EASE_OUT.transform(t);
    (0.9 + 0.1 * eased, eased)
}

/// A Material 3 dialog box: rounded by 28 on the surface container high
/// color, elevation 6 without shadow, 280 to 560 wide, kept 40 and 24 from
/// the screen edges and above the keyboard. Flutter's `Dialog`.
#[derive(Clone, Debug, Default)]
pub struct Dialog {
    /// The content.
    pub child: Option<Widget>,
    /// Fill; the theme's surface container high when unset.
    pub background_color: Option<Color>,
    /// Elevation; 6 when unset.
    pub elevation: Option<f64>,
    /// Space from the screen edges; 40 and 24 when unset.
    pub inset_padding: Option<EdgeInsets>,
    /// Shape; rounded by 28 when unset.
    pub shape: Option<MaterialShape>,
    /// Where the dialog sits; centered when unset.
    pub alignment: Option<Alignment>,
}

impl Dialog {
    /// An empty dialog.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the content.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Sets the inset padding.
    #[must_use]
    pub fn inset_padding(mut self, padding: EdgeInsets) -> Self {
        self.inset_padding = Some(padding);
        self
    }
}

impl StatelessWidget for Dialog {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let dt = &theme.dialog_theme;
        let inset = self
            .inset_padding
            .or(dt.inset_padding)
            .unwrap_or(DIALOG_INSET_PADDING);
        let view = MediaQuery::maybe_of(cx).map_or(EdgeInsets::ZERO, |m| m.view_insets);
        let padding = EdgeInsets::ltrb(
            inset.left + view.left,
            inset.top + view.top,
            inset.right + view.right,
            inset.bottom + view.bottom,
        );
        let material = Material::new()
            .color(
                self.background_color
                    .or(dt.background_color)
                    .unwrap_or(theme.color_scheme.surface_container_high),
            )
            .elevation(self.elevation.or(dt.elevation).unwrap_or(6.0))
            .shadow_color(dt.shadow_color.unwrap_or(Color::TRANSPARENT))
            .shape(self.shape.or(dt.shape).unwrap_or(MaterialShape::rounded(28.0)))
            .child(
                self.child
                    .clone()
                    .unwrap_or_else(|| molt_widgets::SizedBox::shrink().into_widget()),
            );
        Padding::new(padding)
            .child(
                Align::new(self.alignment.or(dt.alignment).unwrap_or(Alignment::CENTER)).child(
                    ConstrainedBox::new(BoxConstraints::new(
                        DIALOG_MIN_WIDTH,
                        DIALOG_MAX_WIDTH,
                        0.0,
                        f64::INFINITY,
                    ))
                    .child(material),
                ),
            )
            .into_widget()
    }
}

/// A dialog with an optional icon, a title, content and actions. Flutter's
/// `AlertDialog` with Material 3 paddings: 24 around; 16 between icon and
/// title; 16 between title and content; 24 between content and the
/// actions, which sit at the end with 8 between them. With an icon, the
/// icon and title are centered.
#[derive(Clone, Debug, Default)]
pub struct AlertDialog {
    /// Above the title, usually an icon.
    pub icon: Option<Widget>,
    /// The title, usually a `Text`.
    pub title: Option<Widget>,
    /// The body, usually a `Text`; it gets the height left.
    pub content: Option<Widget>,
    /// The buttons, usually `TextButton`s.
    pub actions: Vec<Widget>,
    /// Padding around the icon; computed from what follows when unset.
    pub icon_padding: Option<EdgeInsets>,
    /// Padding around the title; computed from what is around when unset.
    pub title_padding: Option<EdgeInsets>,
    /// Padding around the content; computed when unset.
    pub content_padding: Option<EdgeInsets>,
    /// Padding around the actions; 24 on the sides and bottom when unset.
    pub actions_padding: Option<EdgeInsets>,
    /// How the actions are placed along the row; at the end when unset.
    pub actions_alignment: Option<MainAxisAlignment>,
    /// Fill; the dialog's when unset.
    pub background_color: Option<Color>,
    /// Shape; the dialog's when unset.
    pub shape: Option<MaterialShape>,
    /// Space from the screen edges; the dialog's when unset.
    pub inset_padding: Option<EdgeInsets>,
}

impl AlertDialog {
    /// An empty alert dialog.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the icon.
    #[must_use]
    pub fn icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.icon = Some(icon.into_widget());
        self
    }

    /// Sets the title.
    #[must_use]
    pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
        self.title = Some(title.into_widget());
        self
    }

    /// Sets the content.
    #[must_use]
    pub fn content<M>(mut self, content: impl IntoWidget<M>) -> Self {
        self.content = Some(content.into_widget());
        self
    }

    /// Sets the actions.
    #[must_use]
    pub fn actions(mut self, actions: impl IntoIterator<Item = Widget>) -> Self {
        self.actions = actions.into_iter().collect();
        self
    }

    /// The paddings in effect: icon, title, content, actions. Flutter's
    /// Material 3 `AlertDialog` defaults.
    pub fn effective_paddings(&self) -> (EdgeInsets, EdgeInsets, EdgeInsets, EdgeInsets) {
        let has_title = self.title.is_some();
        let has_content = self.content.is_some();
        let icon = self.icon_padding.unwrap_or_else(|| {
            let bottom = if has_title {
                16.0
            } else if has_content {
                0.0
            } else {
                24.0
            };
            EdgeInsets::ltrb(24.0, 24.0, 24.0, bottom)
        });
        let title = self.title_padding.unwrap_or_else(|| {
            let top = if self.icon.is_some() { 0.0 } else { 24.0 };
            let bottom = if has_content { 0.0 } else { 20.0 };
            EdgeInsets::ltrb(24.0, top, 24.0, bottom)
        });
        let content = self.content_padding.unwrap_or_else(|| {
            let top = if has_title || self.icon.is_some() {
                16.0
            } else {
                24.0
            };
            EdgeInsets::ltrb(24.0, top, 24.0, 24.0)
        });
        let actions = self
            .actions_padding
            .unwrap_or(EdgeInsets::ltrb(24.0, 0.0, 24.0, 24.0));
        (icon, title, content, actions)
    }
}

impl StatelessWidget for AlertDialog {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let dt = &theme.dialog_theme;
        let (icon_pad, title_pad, content_pad, actions_pad) = self.effective_paddings();
        let centered = self.icon.is_some();
        let mut children = Vec::new();
        if let Some(icon) = &self.icon {
            let color = dt.icon_color.unwrap_or(scheme.secondary);
            children.push(
                Padding::new(icon_pad)
                    .child(Align::new(Alignment::CENTER).child(IconTheme::merge(
                        IconThemeData::new().with_color(color).with_size(24.0),
                        icon.clone(),
                    )))
                    .into_widget(),
            );
        }
        if let Some(title) = &self.title {
            let style = dt.title_text_style.clone().unwrap_or_else(|| {
                theme
                    .text_theme
                    .headline_small
                    .clone()
                    .with_color(scheme.on_surface)
            });
            let (alignment, text_align) = if centered {
                (Alignment::CENTER, TextAlign::Center)
            } else {
                (Alignment::CENTER_LEFT, TextAlign::Start)
            };
            let text = DefaultTextStyle::new(style, title.clone()).text_align(text_align);
            let aligned = Align::new(alignment);
            children.push(
                Padding::new(title_pad)
                    .child(aligned.factors(None, Some(1.0)).child(text))
                    .into_widget(),
            );
        }
        if let Some(content) = &self.content {
            let style = dt.content_text_style.clone().unwrap_or_else(|| {
                theme
                    .text_theme
                    .body_medium
                    .clone()
                    .with_color(scheme.on_surface_variant)
            });
            children.push(
                Flexible::new(Padding::new(content_pad).child(DefaultTextStyle::new(style, content.clone())))
                    .into_widget(),
            );
        }
        if !self.actions.is_empty() {
            children.push(
                Padding::new(dt.actions_padding.unwrap_or(actions_pad))
                    .child(
                        Row::new(self.actions.clone())
                            .main_axis_alignment(self.actions_alignment.unwrap_or(MainAxisAlignment::End))
                            .spacing(8.0),
                    )
                    .into_widget(),
            );
        }
        let body = IntrinsicWidth::new().child(
            Column::new(children)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
        );
        Dialog {
            child: Some(body.into_widget()),
            background_color: self.background_color,
            elevation: None,
            inset_padding: self.inset_padding,
            shape: self.shape,
            alignment: None,
        }
        .into_widget()
    }
}

/// A dialog offering a list of choices. Flutter's `SimpleDialog`: the
/// title padded 24, 24, 24, 0 and the options padded 0, 12, 0, 16 in a
/// scrolling column.
#[derive(Clone, Debug, Default)]
pub struct SimpleDialog {
    /// The title, usually a `Text`.
    pub title: Option<Widget>,
    /// The options, usually [`SimpleDialogOption`]s.
    pub children: Vec<Widget>,
    /// Padding around the title.
    pub title_padding: Option<EdgeInsets>,
    /// Padding around the options.
    pub content_padding: Option<EdgeInsets>,
}

impl SimpleDialog {
    /// A dialog listing `children`.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            children: children.into_iter().collect(),
            ..Self::default()
        }
    }

    /// Sets the title.
    #[must_use]
    pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
        self.title = Some(title.into_widget());
        self
    }
}

impl StatelessWidget for SimpleDialog {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let mut children = Vec::new();
        if let Some(title) = &self.title {
            let style = theme
                .text_theme
                .headline_small
                .clone()
                .with_color(scheme.on_surface);
            children.push(
                Padding::new(
                    self.title_padding
                        .unwrap_or(EdgeInsets::ltrb(24.0, 24.0, 24.0, 0.0)),
                )
                .child(DefaultTextStyle::new(style, title.clone()))
                .into_widget(),
            );
        }
        let content_padding = self.content_padding.unwrap_or(EdgeInsets::ltrb(
            0.0,
            if self.title.is_some() { 12.0 } else { 24.0 },
            0.0,
            16.0,
        ));
        children.push(
            Flexible::new(SingleChildScrollView::new(
                Padding::new(content_padding).child(
                    Column::new(self.children.clone())
                        .main_axis_size(MainAxisSize::Min)
                        .cross_axis_alignment(CrossAxisAlignment::Stretch),
                ),
            ))
            .into_widget(),
        );
        Dialog::new()
            .child(
                IntrinsicWidth::new().child(
                    Column::new(children)
                        .main_axis_size(MainAxisSize::Min)
                        .cross_axis_alignment(CrossAxisAlignment::Stretch),
                ),
            )
            .into_widget()
    }
}

/// A choice in a [`SimpleDialog`]. Flutter's `SimpleDialogOption`: padded
/// 24 across and 8 down, tappable.
#[derive(Clone)]
pub struct SimpleDialogOption {
    /// The content, usually a `Text`.
    pub child: Widget,
    /// Called when tapped.
    pub on_pressed: Option<Callback>,
    /// Padding; 24 across and 8 down when unset.
    pub padding: Option<EdgeInsets>,
}

impl fmt::Debug for SimpleDialogOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SimpleDialogOption")
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl SimpleDialogOption {
    /// An option showing `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
            on_pressed: None,
            padding: None,
        }
    }

    /// Sets the tap callback.
    #[must_use]
    pub fn on_pressed(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_pressed = Some(Rc::new(f));
        self
    }
}

impl StatelessWidget for SimpleDialogOption {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let style = theme
            .text_theme
            .body_large
            .clone()
            .with_color(theme.color_scheme.on_surface);
        let mut ink = InkWell::new().child(
            Padding::new(self.padding.unwrap_or(EdgeInsets::symmetric(24.0, 8.0)))
                .child(DefaultTextStyle::new(style, self.child.clone())),
        );
        if let Some(f) = self.on_pressed.clone() {
            ink = ink.on_tap(move |cx| f(cx));
        }
        ink.into_widget()
    }
}

/// The route of a Material dialog. Flutter's `DialogRoute`: a 54 % black
/// barrier that dismisses it when tapped, Escape dismissing it, focus kept
/// inside while it is up, and the [`dialog_transition_values`] transition
/// over 150 ms.
#[derive(Clone)]
pub struct DialogRoute {
    builder: Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>,
    settings: RouteSettings,
    barrier_color: Option<Color>,
    barrier_dismissible: bool,
    barrier_label: Option<String>,
    use_safe_area: bool,
}

impl fmt::Debug for DialogRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DialogRoute")
            .field("settings", &self.settings)
            .field("barrier_dismissible", &self.barrier_dismissible)
            .finish_non_exhaustive()
    }
}

impl DialogRoute {
    /// A dialog route whose page `builder` builds.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
            settings: RouteSettings::default(),
            barrier_color: None,
            barrier_dismissible: true,
            barrier_label: Some("Dismiss".to_owned()),
            use_safe_area: true,
        }
    }

    /// Sets the settings.
    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.settings = settings;
        self
    }

    /// Sets the barrier color; 54 % black when unset.
    #[must_use]
    pub fn barrier_color(mut self, color: Color) -> Self {
        self.barrier_color = Some(color);
        self
    }

    /// Sets whether tapping the barrier or Escape dismisses the dialog.
    #[must_use]
    pub fn barrier_dismissible(mut self, dismissible: bool) -> Self {
        self.barrier_dismissible = dismissible;
        self
    }

    /// Sets whether the dialog stays inside the safe area.
    #[must_use]
    pub fn use_safe_area(mut self, use_safe_area: bool) -> Self {
        self.use_safe_area = use_safe_area;
        self
    }
}

impl Route for DialogRoute {
    fn settings(&self) -> RouteSettings {
        self.settings.clone()
    }

    fn opaque(&self) -> bool {
        false
    }

    fn maintain_state(&self) -> bool {
        true
    }

    fn transition_duration(&self) -> Duration {
        DIALOG_TRANSITION_DURATION
    }

    fn barrier_color(&self) -> Option<Color> {
        Some(self.barrier_color.unwrap_or(DIALOG_BARRIER_COLOR))
    }

    fn barrier_dismissible(&self) -> bool {
        self.barrier_dismissible
    }

    fn barrier_label(&self) -> Option<String> {
        self.barrier_label.clone()
    }

    fn build_page(&self, cx: &mut BuildCx<'_>) -> Widget {
        let page = (self.builder)(cx);
        if self.use_safe_area {
            SafeArea::new(page).into_widget()
        } else {
            page
        }
    }

    fn build_transitions(
        &self,
        _cx: &mut BuildCx<'_>,
        animation: f64,
        _secondary: f64,
        child: Widget,
    ) -> Widget {
        let (scale, opacity) = dialog_transition_values(animation);
        FadeTransition::new(opacity)
            .child(ScaleTransition::new(scale).child(child))
            .into_widget()
    }
}

/// Shows the dialog `builder` builds above the current route of
/// `navigator`. Flutter's `showDialog`. `on_result` gets the value the
/// dialog is popped with (`None` when dismissed). Get the navigator with
/// [`Navigator::of`](molt_widgets::Navigator::of) in a build, or
/// [`Navigator::of_element`](molt_widgets::Navigator::of_element) in a
/// callback.
pub fn show_dialog(
    cx: &mut impl OwnerContext,
    navigator: NavigatorHandle,
    builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static,
    on_result: Option<RouteResultCallback>,
) -> Option<RouteId> {
    navigator.push(cx, DialogRoute::new(builder), on_result)
}
