//! Flutter's `Divider` and `VerticalDivider`.

use molt_core::{Color, EdgeInsetsDirectional};
use molt_widgets::{
    BuildCx, Center, ColoredBox, IntoWidget, PaddingDirectional, SizedBox, StatelessWidget, Widget,
};

use crate::theme::Theme;

/// Default space a divider takes across its line.
pub const DIVIDER_SPACE: f64 = 16.0;
/// Default thickness of the line.
pub const DIVIDER_THICKNESS: f64 = 1.0;

/// A thin horizontal line with space above and below. Flutter's `Divider`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Divider {
    /// Height of the whole divider; 16 when unset.
    pub height: Option<f64>,
    /// Thickness of the line; 1 when unset.
    pub thickness: Option<f64>,
    /// Empty space at the start.
    pub indent: Option<f64>,
    /// Empty space at the end.
    pub end_indent: Option<f64>,
    /// Line color; the theme's outline variant when unset.
    pub color: Option<Color>,
}

impl Divider {
    /// A divider with the theme's settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the height.
    pub fn height(mut self, height: f64) -> Self {
        self.height = Some(height);
        self
    }

    /// Sets the thickness.
    pub fn thickness(mut self, thickness: f64) -> Self {
        self.thickness = Some(thickness);
        self
    }

    /// Sets the start indent.
    pub fn indent(mut self, indent: f64) -> Self {
        self.indent = Some(indent);
        self
    }

    /// Sets the end indent.
    pub fn end_indent(mut self, indent: f64) -> Self {
        self.end_indent = Some(indent);
        self
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

/// The resolved settings of either divider: space, thickness, indents,
/// color.
fn resolve(
    cx: &mut BuildCx<'_>,
    space: Option<f64>,
    thickness: Option<f64>,
    indent: Option<f64>,
    end_indent: Option<f64>,
    color: Option<Color>,
) -> (f64, f64, f64, f64, Color) {
    let theme = Theme::of(cx);
    let t = &theme.divider_theme;
    (
        space.or(t.space).unwrap_or(DIVIDER_SPACE),
        thickness.or(t.thickness).unwrap_or(DIVIDER_THICKNESS),
        indent.or(t.indent).unwrap_or(0.0),
        end_indent.or(t.end_indent).unwrap_or(0.0),
        color.or(t.color).unwrap_or(theme.color_scheme.outline_variant),
    )
}

impl StatelessWidget for Divider {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let (space, thickness, indent, end_indent, color) = resolve(
            cx,
            self.height,
            self.thickness,
            self.indent,
            self.end_indent,
            self.color,
        );
        SizedBox::new(f64::INFINITY, space)
            .child(
                Center::new().child(
                    PaddingDirectional::new(EdgeInsetsDirectional::from_steb(indent, 0.0, end_indent, 0.0))
                        .child(SizedBox::new(f64::INFINITY, thickness).child(ColoredBox::new(color))),
                ),
            )
            .into_widget()
    }
}

/// A thin vertical line with space on both sides. Flutter's
/// `VerticalDivider`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VerticalDivider {
    /// Width of the whole divider; 16 when unset.
    pub width: Option<f64>,
    /// Thickness of the line; 1 when unset.
    pub thickness: Option<f64>,
    /// Empty space at the top.
    pub indent: Option<f64>,
    /// Empty space at the bottom.
    pub end_indent: Option<f64>,
    /// Line color; the theme's outline variant when unset.
    pub color: Option<Color>,
}

impl VerticalDivider {
    /// A vertical divider with the theme's settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets the thickness.
    pub fn thickness(mut self, thickness: f64) -> Self {
        self.thickness = Some(thickness);
        self
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

impl StatelessWidget for VerticalDivider {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let (space, thickness, indent, end_indent, color) = resolve(
            cx,
            self.width,
            self.thickness,
            self.indent,
            self.end_indent,
            self.color,
        );
        SizedBox::new(space, f64::INFINITY)
            .child(
                Center::new().child(
                    PaddingDirectional::new(EdgeInsetsDirectional::from_steb(0.0, indent, 0.0, end_indent))
                        .child(SizedBox::new(thickness, f64::INFINITY).child(ColoredBox::new(color))),
                ),
            )
            .into_widget()
    }
}
