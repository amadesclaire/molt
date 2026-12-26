//! Flutter's `ListTile`, with Material 3 defaults.

use std::rc::Rc;

use molt_core::{BoxConstraints, Color, CrossAxisAlignment, EdgeInsetsDirectional, MainAxisSize};
use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, Callback, Column, ConstrainedBox, DefaultTextStyle, EventCx, Expanded, IntoWidget,
    PaddingDirectional, Row, StatelessWidget, Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::ink::InkWell;
use crate::material::{Material, MaterialType};
use crate::state::WidgetStateProperty;
use crate::theme::Theme;

/// Default padding of a tile's content.
pub const LIST_TILE_PADDING: EdgeInsetsDirectional = EdgeInsetsDirectional::from_steb(16.0, 0.0, 24.0, 0.0);
/// Minimum vertical padding of a tile's content (Material 3).
pub const LIST_TILE_MIN_VERTICAL_PADDING: f64 = 8.0;
/// Minimum width of the leading widget (Material 3).
pub const LIST_TILE_MIN_LEADING_WIDTH: f64 = 24.0;
/// Gap between the title and the leading and trailing widgets.
pub const LIST_TILE_TITLE_GAP: f64 = 16.0;

/// One fixed-height row with an optional leading widget, a title, an
/// optional subtitle and an optional trailing widget. Flutter's `ListTile`.
///
/// Heights: 56 for one line, 72 with a subtitle, 88 three-line; dense
/// tiles are 48, 64 and 76.
#[derive(Clone, Default)]
pub struct ListTile {
    /// Before the title, usually an icon.
    pub leading: Option<Widget>,
    /// The main text.
    pub title: Option<Widget>,
    /// Text below the title.
    pub subtitle: Option<Widget>,
    /// After the title.
    pub trailing: Option<Widget>,
    /// Whether the subtitle may take two lines.
    pub is_three_line: bool,
    /// Smaller heights.
    pub dense: Option<bool>,
    /// Shown in the selected color.
    pub selected: bool,
    /// Whether the tile reacts to input.
    pub enabled: bool,
    /// Called on a tap.
    pub on_tap: Option<Callback>,
    /// Called on a long press.
    pub on_long_press: Option<Callback>,
    /// Background.
    pub tile_color: Option<Color>,
    /// Background when selected.
    pub selected_tile_color: Option<Color>,
    /// Text and icon color when selected.
    pub selected_color: Option<Color>,
    /// Icon color.
    pub icon_color: Option<Color>,
    /// Text color.
    pub text_color: Option<Color>,
    /// Content padding.
    pub content_padding: Option<EdgeInsetsDirectional>,
}

impl std::fmt::Debug for ListTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListTile")
            .field("is_three_line", &self.is_three_line)
            .field("dense", &self.dense)
            .field("selected", &self.selected)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

impl ListTile {
    /// An enabled tile with nothing in it.
    pub fn new() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }

    /// Sets the leading widget.
    pub fn leading<M>(mut self, leading: impl IntoWidget<M>) -> Self {
        self.leading = Some(leading.into_widget());
        self
    }

    /// Sets the title.
    pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
        self.title = Some(title.into_widget());
        self
    }

    /// Sets the subtitle.
    pub fn subtitle<M>(mut self, subtitle: impl IntoWidget<M>) -> Self {
        self.subtitle = Some(subtitle.into_widget());
        self
    }

    /// Sets the trailing widget.
    pub fn trailing<M>(mut self, trailing: impl IntoWidget<M>) -> Self {
        self.trailing = Some(trailing.into_widget());
        self
    }

    /// Makes the tile three lines high.
    pub fn three_line(mut self, three_line: bool) -> Self {
        self.is_three_line = three_line;
        self
    }

    /// Makes the tile dense.
    pub fn dense(mut self, dense: bool) -> Self {
        self.dense = Some(dense);
        self
    }

    /// Marks the tile selected.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Enables or disables the tile.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Sets the tap callback.
    pub fn on_tap(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_tap = Some(Rc::new(f));
        self
    }

    /// Sets the long press callback.
    pub fn on_long_press(mut self, f: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        self.on_long_press = Some(Rc::new(f));
        self
    }

    /// Sets the background.
    pub fn tile_color(mut self, color: Color) -> Self {
        self.tile_color = Some(color);
        self
    }

    /// The height for the given line count and density.
    pub fn default_height(dense: bool, has_subtitle: bool, three_line: bool) -> f64 {
        match (dense, has_subtitle || three_line, three_line) {
            (false, _, true) => 88.0,
            (false, true, false) => 72.0,
            (false, false, false) => 56.0,
            (true, _, true) => 76.0,
            (true, true, false) => 64.0,
            (true, false, false) => 48.0,
        }
    }
}

impl StatelessWidget for ListTile {
    #[allow(clippy::too_many_lines)]
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let lt = &theme.list_tile_theme;
        let dense = self.dense.or(lt.dense).unwrap_or(false);
        let disabled = scheme.on_surface.scale_alpha(0.38);
        let selected_color = self
            .selected_color
            .or(lt.selected_color)
            .unwrap_or(scheme.primary);
        let (title_color, subtitle_color, icon_color) = if !self.enabled {
            (disabled, disabled, disabled)
        } else if self.selected {
            (selected_color, selected_color, selected_color)
        } else {
            (
                self.text_color.or(lt.text_color).unwrap_or(scheme.on_surface),
                self.text_color
                    .or(lt.text_color)
                    .unwrap_or(scheme.on_surface_variant),
                self.icon_color
                    .or(lt.icon_color)
                    .unwrap_or(scheme.on_surface_variant),
            )
        };
        let text = &theme.text_theme;
        let title_style: TextStyle = lt
            .title_text_style
            .clone()
            .unwrap_or_else(|| {
                if dense {
                    text.body_medium.clone()
                } else {
                    text.body_large.clone()
                }
            })
            .with_color(title_color);
        let subtitle_style: TextStyle = lt
            .subtitle_text_style
            .clone()
            .unwrap_or_else(|| text.body_medium.clone())
            .with_color(subtitle_color);
        let trailing_style = text.label_small.clone().with_color(subtitle_color);
        let icons = |child: Widget| {
            IconTheme::merge(IconThemeData::new().with_color(icon_color), child).into_widget()
        };

        let mut row = Vec::new();
        if let Some(leading) = &self.leading {
            let min = lt.min_leading_width.unwrap_or(LIST_TILE_MIN_LEADING_WIDTH);
            row.push(
                ConstrainedBox::new(BoxConstraints::new(min, f64::INFINITY, 0.0, f64::INFINITY))
                    .child(icons(leading.clone()))
                    .into_widget(),
            );
        }
        let mut lines = Vec::new();
        if let Some(title) = &self.title {
            lines.push(DefaultTextStyle::new(title_style, title.clone()).into_widget());
        }
        if let Some(subtitle) = &self.subtitle {
            let mut style = DefaultTextStyle::new(subtitle_style, subtitle.clone());
            style = style.max_lines(if self.is_three_line { 2 } else { 1 });
            lines.push(style.into_widget());
        }
        row.push(
            Expanded::new(
                Column::new(lines)
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Start),
            )
            .into_widget(),
        );
        if let Some(trailing) = &self.trailing {
            row.push(DefaultTextStyle::new(trailing_style, icons(trailing.clone())).into_widget());
        }
        let gap = lt.horizontal_title_gap.unwrap_or(LIST_TILE_TITLE_GAP);
        let height = Self::default_height(dense, self.subtitle.is_some(), self.is_three_line);
        let padding = self
            .content_padding
            .or(lt.content_padding)
            .unwrap_or(LIST_TILE_PADDING);
        let padding = EdgeInsetsDirectional {
            top: padding.top.max(LIST_TILE_MIN_VERTICAL_PADDING),
            bottom: padding.bottom.max(LIST_TILE_MIN_VERTICAL_PADDING),
            ..padding
        };
        let cross = if self.is_three_line {
            CrossAxisAlignment::Start
        } else {
            CrossAxisAlignment::Center
        };
        let content = ConstrainedBox::new(BoxConstraints::new(0.0, f64::INFINITY, height, f64::INFINITY))
            .child(
                PaddingDirectional::new(padding)
                    .child(Row::new(row).spacing(gap).cross_axis_alignment(cross)),
            );

        let mut ink = InkWell::new().child(content);
        if self.enabled {
            ink.on_tap.clone_from(&self.on_tap);
            ink.on_long_press.clone_from(&self.on_long_press);
        }
        let on_surface = scheme.on_surface;
        ink.overlay_color = Some(WidgetStateProperty::resolve_with(move |s| {
            if s.is_pressed() {
                on_surface.scale_alpha(0.1)
            } else if s.is_hovered() {
                on_surface.scale_alpha(0.08)
            } else if s.is_focused() {
                on_surface.scale_alpha(0.1)
            } else {
                Color::TRANSPARENT
            }
        }));
        ink.can_request_focus = self.enabled && (self.on_tap.is_some() || self.on_long_press.is_some());
        let background = if self.selected {
            self.selected_tile_color.or(lt.selected_tile_color)
        } else {
            self.tile_color.or(lt.tile_color)
        }
        .unwrap_or(Color::TRANSPARENT);
        if background.a > 0.0 {
            Material::new().color(background).child(ink).into_widget()
        } else {
            Material::of_type(MaterialType::Transparency)
                .child(ink)
                .into_widget()
        }
    }
}
