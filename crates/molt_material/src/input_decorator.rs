//! Flutter's `InputDecoration`, `InputDecorator` and the input borders
//! (`UnderlineInputBorder`, `OutlineInputBorder`), with Material 3
//! defaults.
//!
//! The decorator lays out a field's pieces (label, hint, prefix and suffix
//! icons and text, helper or error text, counter) around its input with a
//! dedicated render object, [`RenderInputDecorator`], ported from Flutter's
//! `_RenderDecoration`: same layout algorithm, same baselines, same
//! floating label transform and outline gap.

use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{
    Affine, Alignment, BorderRadius, BoxConstraints, Color, EdgeInsets, Offset, RRect, Radius, Rect, Size,
    TextDirection,
};
use molt_paint::{BorderSide, Canvas, Paint, Path};
use molt_render::{
    BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, TextBaseline,
};
use molt_text::{TextOverflow, TextStyle};
use molt_widgets::{
    Align, BuildCx, Children, ConstrainedBox, DefaultTextStyle, Directionality, IntoWidget, Opacity,
    RenderMut, RenderObjectWidget, State, StatefulWidget, Text, Widget,
};

use crate::color_scheme::ColorScheme;
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::material::alpha_blend;
use crate::theme::{Theme, ThemeData};

/// How much a floating label shrinks, Flutter's `_kFinalLabelScale`.
pub const FLOATING_LABEL_SCALE: f64 = 0.75;
/// How long the label takes to float or sink, Flutter's
/// `_kTransitionDuration`.
pub const DECORATOR_TRANSITION_DURATION: Duration = Duration::from_millis(167);
/// The gap between the container and the helper, error or counter text,
/// Flutter's `_RenderDecoration.subtextGap`.
pub const SUBTEXT_GAP: f64 = 8.0;
/// The space on each side of an outlined label inside the border gap,
/// Flutter's `OutlineInputBorder.gapPadding` default.
pub const OUTLINE_GAP_PADDING: f64 = 4.0;
/// The smallest height of a non-dense container, Flutter's
/// `kMinInteractiveDimension`.
pub const MIN_INTERACTIVE_DIMENSION: f64 = 48.0;
/// The corner radius of Material 3 input borders.
pub const INPUT_BORDER_RADIUS: f64 = 4.0;

/// When the label floats above the input. Flutter's
/// `FloatingLabelBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FloatingLabelBehavior {
    /// The label stays inside the input until it is focused or filled.
    #[default]
    Auto,
    /// The label always floats.
    Always,
    /// The label never floats: it disappears when there is text.
    Never,
}

/// The outline of a decorated field. Flutter's `InputBorder.none`,
/// `UnderlineInputBorder` and `OutlineInputBorder`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputBorder {
    /// No border. The fill (if any) is a plain rectangle.
    None,
    /// A line along the bottom; the fill uses the radius.
    Underline {
        /// The line. Its color and width are replaced per state unless the
        /// border is given for that state.
        side: BorderSide,
        /// Corners of the fill. Material 3: 4 on top.
        radius: BorderRadius,
    },
    /// A rounded rectangle with a gap for the floating label.
    Outline {
        /// The stroke.
        side: BorderSide,
        /// The corners. Material 3: 4.
        radius: BorderRadius,
        /// The space around the label inside the gap.
        gap_padding: f64,
    },
}

impl Default for InputBorder {
    fn default() -> Self {
        Self::underline()
    }
}

impl InputBorder {
    /// Flutter's `UnderlineInputBorder()` with Material 3 corners.
    pub const fn underline() -> Self {
        Self::Underline {
            side: BorderSide::new(Color::BLACK, 1.0),
            radius: BorderRadius::vertical(Radius::circular(INPUT_BORDER_RADIUS), Radius::ZERO),
        }
    }

    /// Flutter's `OutlineInputBorder()`: radius 4, gap padding 4.
    pub const fn outline() -> Self {
        Self::Outline {
            side: BorderSide::new(Color::BLACK, 1.0),
            radius: BorderRadius::circular(INPUT_BORDER_RADIUS),
            gap_padding: OUTLINE_GAP_PADDING,
        }
    }

    /// Whether this is an outline border.
    pub fn is_outline(&self) -> bool {
        matches!(self, Self::Outline { .. })
    }

    /// The stroke; [`BorderSide::NONE`] for no border.
    pub fn side(&self) -> BorderSide {
        match *self {
            Self::None => BorderSide::NONE,
            Self::Underline { side, .. } | Self::Outline { side, .. } => side,
        }
    }

    /// The border with another stroke.
    #[must_use]
    pub fn with_side(self, new: BorderSide) -> Self {
        match self {
            Self::None => Self::None,
            Self::Underline { radius, .. } => Self::Underline { side: new, radius },
            Self::Outline {
                radius, gap_padding, ..
            } => Self::Outline {
                side: new,
                radius,
                gap_padding,
            },
        }
    }

    /// The border `t` of the way from `a` to `b`. Borders of different
    /// kinds switch half way, as `ShapeBorder.lerp` does.
    #[must_use]
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        if t <= 0.0 {
            return a;
        }
        if t >= 1.0 {
            return b;
        }
        let same_kind = matches!(
            (&a, &b),
            (Self::Underline { .. }, Self::Underline { .. }) | (Self::Outline { .. }, Self::Outline { .. })
        );
        if !same_kind {
            return if t < 0.5 { a } else { b };
        }
        let (from, to) = (a.side(), b.side());
        #[allow(clippy::cast_possible_truncation, reason = "a fraction")]
        let color = Color::lerp(from.color, to.color, t as f32);
        b.with_side(BorderSide::new(color, from.width + (to.width - from.width) * t))
    }

    /// The outer shape, used for the fill.
    pub fn outer_rrect(&self, rect: Rect) -> RRect {
        match *self {
            Self::None => BorderRadius::ZERO.to_rrect(rect),
            Self::Underline { radius, .. } | Self::Outline { radius, .. } => radius.to_rrect(rect),
        }
    }

    /// Paints the border around `rect`. For an outline, `gap` is the gap
    /// in the top edge for the label: its start, measured from the left of
    /// the stroke's center line, and its width (padding included).
    pub fn paint(&self, canvas: &mut Canvas, rect: Rect, gap: Option<(f64, f64)>) {
        match *self {
            Self::None => {}
            Self::Underline { side, .. } => {
                if side.is_visible() {
                    let inside = Offset::new(0.0, side.width / 2.0);
                    let left = Offset::new(rect.left, rect.bottom) - inside;
                    let right = Offset::new(rect.right, rect.bottom) - inside;
                    canvas.draw_line(left, right, &Paint::stroke(side.color, side.width));
                }
            }
            Self::Outline { side, radius, .. } => {
                if !side.is_visible() {
                    return;
                }
                let paint = Paint::stroke(side.color, side.width);
                let center = radius.to_rrect(rect).deflate(side.width / 2.0);
                match gap {
                    Some((start, open)) if open > 0.0 => {
                        let path = gap_border_path(center, start.max(0.0), open, side.width);
                        canvas.draw_path(&path, &paint);
                    }
                    _ => canvas.draw_rrect(center, &paint),
                }
            }
        }
    }
}

/// The outline of `center` with a gap in its top edge from `start` (from
/// the left edge) for `extent`. Flutter's `OutlineInputBorder._gapBorderPath`
/// for circular corners.
fn gap_border_path(center: RRect, start: f64, extent: f64, stroke: f64) -> Path {
    use std::f64::consts::PI;
    let r = center.rect;
    let tl = center.top_left.x.min(r.width() / 2.0).min(r.height() / 2.0);
    let tr = center.top_right.x.min(r.width() / 2.0).min(r.height() / 2.0);
    let br = center.bottom_right.x.min(r.width() / 2.0).min(r.height() / 2.0);
    let bl = center.bottom_left.x.min(r.width() / 2.0).min(r.height() / 2.0);
    let corner = |x: f64, y: f64, radius: f64| Rect::from_ltwh(x, y, radius * 2.0, radius * 2.0);
    let mut path = Path::new();
    if tl > 0.0 {
        let sweep = (1.0 - start / tl).clamp(0.0, 1.0).acos();
        path.add_arc(corner(r.left, r.top, tl), PI, sweep);
    } else {
        path.move_to(Offset::new(r.left - stroke / 2.0, r.top));
    }
    if start > tl {
        path.line_to(Offset::new(r.left + start, r.top));
    }
    let tr_rect = corner(r.right - 2.0 * tr, r.top, tr);
    if start + extent < r.width() - tr {
        path.move_to(Offset::new(r.left + start + extent, r.top));
        path.line_to(Offset::new(r.right - tr, r.top));
        if tr > 0.0 {
            path.add_arc(tr_rect, 1.5 * PI, PI / 2.0);
        }
    } else if start + extent < r.width() {
        let dx = r.width() - (start + extent);
        let sweep = (1.0 - dx / tr).clamp(0.0, 1.0).asin();
        path.add_arc(tr_rect, 1.5 * PI + sweep, PI / 2.0 - sweep);
    }
    if br > 0.0 {
        path.move_to(Offset::new(r.right, r.top + tr));
    }
    path.line_to(Offset::new(r.right, r.bottom - br));
    if br > 0.0 {
        path.add_arc(corner(r.right - 2.0 * br, r.bottom - 2.0 * br, br), 0.0, PI / 2.0);
    }
    path.line_to(Offset::new(r.left + bl, r.bottom));
    if bl > 0.0 {
        path.add_arc(corner(r.left, r.bottom - 2.0 * bl, bl), PI / 2.0, PI / 2.0);
    }
    path.line_to(Offset::new(r.left, r.top + tl));
    path
}

/// Theme-wide defaults for [`InputDecoration`]s. Flutter's
/// `InputDecorationTheme`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct InputDecorationTheme {
    pub label_style: Option<TextStyle>,
    pub floating_label_style: Option<TextStyle>,
    pub helper_style: Option<TextStyle>,
    pub hint_style: Option<TextStyle>,
    pub error_style: Option<TextStyle>,
    pub counter_style: Option<TextStyle>,
    pub prefix_style: Option<TextStyle>,
    pub suffix_style: Option<TextStyle>,
    pub floating_label_behavior: Option<FloatingLabelBehavior>,
    pub is_dense: Option<bool>,
    pub content_padding: Option<EdgeInsets>,
    pub is_collapsed: Option<bool>,
    pub filled: Option<bool>,
    pub fill_color: Option<Color>,
    pub hover_color: Option<Color>,
    pub prefix_icon_color: Option<Color>,
    pub suffix_icon_color: Option<Color>,
    pub border: Option<InputBorder>,
    pub enabled_border: Option<InputBorder>,
    pub focused_border: Option<InputBorder>,
    pub error_border: Option<InputBorder>,
    pub focused_error_border: Option<InputBorder>,
    pub disabled_border: Option<InputBorder>,
    pub align_label_with_hint: Option<bool>,
    pub constraints: Option<BoxConstraints>,
}

/// What a decorated field shows around its input. Flutter's
/// `InputDecoration`.
///
/// Material 3 defaults: an underline border without fill. Set
/// [`filled`](Self::filled) for the filled variant and
/// [`border`](Self::border) to [`InputBorder::outline`] for the outlined
/// one ([`InputDecoration::outlined`] does that).
#[derive(Clone, Default)]
#[allow(missing_docs)]
pub struct InputDecoration {
    pub label: Option<Widget>,
    pub label_text: Option<String>,
    pub label_style: Option<TextStyle>,
    pub floating_label_style: Option<TextStyle>,
    pub helper_text: Option<String>,
    pub helper_style: Option<TextStyle>,
    pub hint_text: Option<String>,
    pub hint_style: Option<TextStyle>,
    pub error_text: Option<String>,
    pub error_style: Option<TextStyle>,
    pub floating_label_behavior: Option<FloatingLabelBehavior>,
    pub is_dense: Option<bool>,
    pub content_padding: Option<EdgeInsets>,
    pub is_collapsed: Option<bool>,
    pub prefix_icon: Option<Widget>,
    pub prefix_icon_constraints: Option<BoxConstraints>,
    pub prefix: Option<Widget>,
    pub prefix_text: Option<String>,
    pub prefix_style: Option<TextStyle>,
    pub prefix_icon_color: Option<Color>,
    pub suffix_icon: Option<Widget>,
    pub suffix_icon_constraints: Option<BoxConstraints>,
    pub suffix: Option<Widget>,
    pub suffix_text: Option<String>,
    pub suffix_style: Option<TextStyle>,
    pub suffix_icon_color: Option<Color>,
    pub counter: Option<Widget>,
    pub counter_text: Option<String>,
    pub counter_style: Option<TextStyle>,
    pub filled: Option<bool>,
    pub fill_color: Option<Color>,
    pub hover_color: Option<Color>,
    pub border: Option<InputBorder>,
    pub enabled_border: Option<InputBorder>,
    pub focused_border: Option<InputBorder>,
    pub error_border: Option<InputBorder>,
    pub focused_error_border: Option<InputBorder>,
    pub disabled_border: Option<InputBorder>,
    /// Whether the decoration looks enabled. Default true (see
    /// [`InputDecoration::new`]).
    pub enabled: bool,
    pub align_label_with_hint: Option<bool>,
    pub constraints: Option<BoxConstraints>,
}

impl std::fmt::Debug for InputDecoration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputDecoration")
            .field("label_text", &self.label_text)
            .field("hint_text", &self.hint_text)
            .field("helper_text", &self.helper_text)
            .field("error_text", &self.error_text)
            .field("filled", &self.filled)
            .field("border", &self.border)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

macro_rules! option_setters {
    ($($(#[$doc:meta])* $name:ident: $ty:ty,)*) => {
        impl InputDecoration {
            $(
                $(#[$doc])*
                pub fn $name(mut self, value: $ty) -> Self {
                    self.$name = Some(value);
                    self
                }
            )*
        }
    };
}

option_setters! {
    /// Sets the label style.
    label_style: TextStyle,
    /// Sets the floating label style.
    floating_label_style: TextStyle,
    /// Sets the hint style.
    hint_style: TextStyle,
    /// Sets the helper style.
    helper_style: TextStyle,
    /// Sets the error style.
    error_style: TextStyle,
    /// Sets the counter style.
    counter_style: TextStyle,
    /// Sets when the label floats.
    floating_label_behavior: FloatingLabelBehavior,
    /// Makes the decoration dense (smaller paddings, no minimum height).
    is_dense: bool,
    /// Sets the content padding.
    content_padding: EdgeInsets,
    /// Collapses the decoration to just the input.
    is_collapsed: bool,
    /// Sets the fill.
    filled: bool,
    /// Sets the fill color.
    fill_color: Color,
    /// Sets the hover color of a filled decoration.
    hover_color: Color,
    /// Sets the border for every state.
    border: InputBorder,
    /// Sets the border when enabled, unfocused and without error.
    enabled_border: InputBorder,
    /// Sets the border when focused without error.
    focused_border: InputBorder,
    /// Sets the border with an error, unfocused.
    error_border: InputBorder,
    /// Sets the border with an error, focused.
    focused_error_border: InputBorder,
    /// Sets the border when disabled.
    disabled_border: InputBorder,
    /// Aligns the label with the hint (top of a multiline field).
    align_label_with_hint: bool,
    /// Sets the constraints of the decorator.
    constraints: BoxConstraints,
    /// Sets the prefix icon color.
    prefix_icon_color: Color,
    /// Sets the suffix icon color.
    suffix_icon_color: Color,
}

impl InputDecoration {
    /// An enabled decoration with nothing set (Material 3: underline, no
    /// fill).
    pub fn new() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }

    /// The Material 3 filled variant.
    pub fn filled_variant() -> Self {
        Self::new().filled(true)
    }

    /// The Material 3 outlined variant.
    pub fn outlined() -> Self {
        Self::new().border(InputBorder::outline())
    }

    /// A decoration with only the input: no label, padding or border.
    /// Flutter's `InputDecoration.collapsed`.
    pub fn collapsed(hint: Option<&str>) -> Self {
        let mut d = Self::new().is_collapsed(true).border(InputBorder::None);
        d.hint_text = hint.map(str::to_owned);
        d
    }

    /// Sets the label text.
    pub fn label_text(mut self, text: impl Into<String>) -> Self {
        self.label_text = Some(text.into());
        self
    }

    /// Sets the label widget.
    pub fn label<M>(mut self, label: impl IntoWidget<M>) -> Self {
        self.label = Some(label.into_widget());
        self
    }

    /// Sets the hint text.
    pub fn hint_text(mut self, text: impl Into<String>) -> Self {
        self.hint_text = Some(text.into());
        self
    }

    /// Sets the helper text.
    pub fn helper_text(mut self, text: impl Into<String>) -> Self {
        self.helper_text = Some(text.into());
        self
    }

    /// Sets the error text, which also puts the decoration in its error
    /// state.
    pub fn error_text(mut self, text: impl Into<String>) -> Self {
        self.error_text = Some(text.into());
        self
    }

    /// Sets the prefix icon.
    pub fn prefix_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.prefix_icon = Some(icon.into_widget());
        self
    }

    /// Sets the suffix icon.
    pub fn suffix_icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.suffix_icon = Some(icon.into_widget());
        self
    }

    /// Sets the prefix text.
    pub fn prefix_text(mut self, text: impl Into<String>) -> Self {
        self.prefix_text = Some(text.into());
        self
    }

    /// Sets the suffix text.
    pub fn suffix_text(mut self, text: impl Into<String>) -> Self {
        self.suffix_text = Some(text.into());
        self
    }

    /// Sets the prefix widget.
    pub fn prefix<M>(mut self, prefix: impl IntoWidget<M>) -> Self {
        self.prefix = Some(prefix.into_widget());
        self
    }

    /// Sets the suffix widget.
    pub fn suffix<M>(mut self, suffix: impl IntoWidget<M>) -> Self {
        self.suffix = Some(suffix.into_widget());
        self
    }

    /// Sets the counter text.
    pub fn counter_text(mut self, text: impl Into<String>) -> Self {
        self.counter_text = Some(text.into());
        self
    }

    /// Sets whether the decoration looks enabled.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Whether the decoration shows an error.
    pub fn has_error(&self) -> bool {
        self.error_text.is_some()
    }

    /// Whether there is a label.
    pub fn has_label(&self) -> bool {
        self.label.is_some() || self.label_text.is_some()
    }
}

/// The interactive state of a decorator, for the state-dependent colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct DecoratorStates {
    /// The input has focus.
    pub focused: bool,
    /// The pointer is over the field.
    pub hovered: bool,
    /// The decoration is disabled.
    pub disabled: bool,
    /// The decoration shows an error.
    pub error: bool,
}

/// The Material 3 stroke of the border for `states`. `outline` picks the
/// outline colors, otherwise the active indicator (underline) ones.
/// Flutter's `_InputDecoratorDefaultsM3.activeIndicatorBorder` and
/// `outlineBorder`.
pub fn default_border_side(scheme: &ColorScheme, outline: bool, s: DecoratorStates) -> BorderSide {
    if s.disabled {
        let alpha = if outline { 0.12 } else { 0.38 };
        return BorderSide::new(scheme.on_surface.scale_alpha(alpha), 1.0);
    }
    if s.error {
        return if s.focused {
            BorderSide::new(scheme.error, 2.0)
        } else if s.hovered {
            BorderSide::new(scheme.on_error_container, 1.0)
        } else {
            BorderSide::new(scheme.error, 1.0)
        };
    }
    if s.focused {
        BorderSide::new(scheme.primary, 2.0)
    } else if s.hovered {
        BorderSide::new(scheme.on_surface, 1.0)
    } else if outline {
        BorderSide::new(scheme.outline, 1.0)
    } else {
        BorderSide::new(scheme.on_surface_variant, 1.0)
    }
}

/// The Material 3 label color for `states`.
pub fn default_label_color(scheme: &ColorScheme, s: DecoratorStates) -> Color {
    if s.disabled {
        scheme.on_surface.scale_alpha(0.38)
    } else if s.error {
        if s.hovered && !s.focused {
            scheme.on_error_container
        } else {
            scheme.error
        }
    } else if s.focused {
        scheme.primary
    } else {
        scheme.on_surface_variant
    }
}

/// Everything about a decoration once the theme and the state are applied.
#[derive(Clone, Debug)]
pub(crate) struct Resolved {
    pub(crate) border: InputBorder,
    pub(crate) fill: Option<Color>,
    pub(crate) padding: EdgeInsets,
    pub(crate) floating_label_height: f64,
    pub(crate) is_dense: bool,
    pub(crate) is_collapsed: bool,
    pub(crate) label_style: TextStyle,
    pub(crate) hint_style: TextStyle,
    pub(crate) helper_style: TextStyle,
    pub(crate) error_style: TextStyle,
    pub(crate) counter_style: TextStyle,
    pub(crate) affix_style: TextStyle,
    pub(crate) prefix_icon_color: Color,
    pub(crate) suffix_icon_color: Color,
    pub(crate) behavior: FloatingLabelBehavior,
    pub(crate) align_label_with_hint: bool,
}

/// Applies the theme and Material 3 defaults to `d` in `states`.
#[allow(clippy::too_many_lines)]
pub(crate) fn resolve(d: &InputDecoration, theme: &ThemeData, s: DecoratorStates) -> Resolved {
    let it = &theme.input_decoration_theme;
    let scheme = &theme.color_scheme;
    let text = &theme.text_theme;
    let dim = scheme.on_surface.scale_alpha(0.38);
    let variant = if s.disabled {
        dim
    } else {
        scheme.on_surface_variant
    };
    let base_border = d.border.or(it.border).unwrap_or_default();
    let state_border = if s.disabled {
        if s.error {
            d.error_border.or(it.error_border)
        } else {
            d.disabled_border.or(it.disabled_border)
        }
    } else if s.focused {
        if s.error {
            d.focused_error_border.or(it.focused_error_border)
        } else {
            d.focused_border.or(it.focused_border)
        }
    } else if s.error {
        d.error_border.or(it.error_border)
    } else {
        d.enabled_border.or(it.enabled_border)
    };
    let border = state_border.unwrap_or_else(|| {
        if base_border == InputBorder::None {
            base_border
        } else {
            base_border.with_side(default_border_side(scheme, base_border.is_outline(), s))
        }
    });
    let filled = d.filled.or(it.filled).unwrap_or(false);
    let fill = filled.then(|| {
        if s.disabled {
            d.fill_color
                .or(it.fill_color)
                .map_or(scheme.on_surface.scale_alpha(0.04), |c| c.scale_alpha(0.38))
        } else {
            let base = d
                .fill_color
                .or(it.fill_color)
                .unwrap_or(scheme.surface_container_highest);
            if s.hovered && !s.focused {
                let hover = d
                    .hover_color
                    .or(it.hover_color)
                    .unwrap_or(scheme.on_surface.scale_alpha(0.08));
                alpha_blend(hover, base)
            } else {
                base
            }
        }
    });
    let is_dense = d.is_dense.or(it.is_dense).unwrap_or(false);
    let is_collapsed = d.is_collapsed.or(it.is_collapsed).unwrap_or(false);
    let label_style = d
        .label_style
        .clone()
        .or_else(|| it.label_style.clone())
        .unwrap_or_else(|| text.body_large.clone());
    let label_style = if label_style.color.is_none() || s.focused || s.error || s.disabled {
        label_style.with_color(default_label_color(scheme, s))
    } else {
        label_style
    };
    let floating_label_height = if is_collapsed || base_border.is_outline() {
        0.0
    } else {
        4.0 + FLOATING_LABEL_SCALE * label_style.font_size.unwrap_or(16.0)
    };
    let padding = d
        .content_padding
        .or(it.content_padding)
        .unwrap_or(if is_collapsed {
            EdgeInsets::ZERO
        } else if base_border.is_outline() {
            if is_dense {
                EdgeInsets::ltrb(12.0, 16.0, 12.0, 8.0)
            } else {
                EdgeInsets::ltrb(12.0, 20.0, 12.0, 12.0)
            }
        } else if filled {
            if is_dense {
                EdgeInsets::ltrb(12.0, 4.0, 12.0, 4.0)
            } else {
                EdgeInsets::ltrb(12.0, 8.0, 12.0, 8.0)
            }
        } else if is_dense {
            EdgeInsets::ltrb(0.0, 4.0, 0.0, 4.0)
        } else {
            EdgeInsets::ltrb(0.0, 8.0, 0.0, 8.0)
        });
    let style_or = |own: &Option<TextStyle>, themed: &Option<TextStyle>, base: &TextStyle, color: Color| {
        // Flutter: the M3 default (theme style in the state color) merged
        // with the theme's and then the decoration's style.
        let mut style = base.clone().with_color(color);
        if let Some(themed) = themed {
            style = style.merge(themed);
        }
        if let Some(own) = own {
            style = style.merge(own);
        }
        style
    };
    let suffix_icon_color = if s.error && !s.disabled {
        if s.hovered && !s.focused {
            scheme.on_error_container
        } else {
            scheme.error
        }
    } else {
        variant
    };
    Resolved {
        border,
        fill,
        padding,
        floating_label_height,
        is_dense,
        is_collapsed,
        label_style,
        hint_style: style_or(&d.hint_style, &it.hint_style, &text.body_large, variant),
        helper_style: style_or(&d.helper_style, &it.helper_style, &text.body_small, variant),
        error_style: style_or(&d.error_style, &it.error_style, &text.body_small, scheme.error),
        counter_style: style_or(&d.counter_style, &it.counter_style, &text.body_small, variant),
        affix_style: style_or(&d.prefix_style, &it.prefix_style, &text.body_large, variant),
        prefix_icon_color: d.prefix_icon_color.or(it.prefix_icon_color).unwrap_or(variant),
        suffix_icon_color: d
            .suffix_icon_color
            .or(it.suffix_icon_color)
            .unwrap_or(suffix_icon_color),
        behavior: d
            .floating_label_behavior
            .or(it.floating_label_behavior)
            .unwrap_or_default(),
        align_label_with_hint: d
            .align_label_with_hint
            .or(it.align_label_with_hint)
            .unwrap_or(false),
    }
}

// ---------------------------------------------------------------------------
// The render object.

/// The role of one child of a [`RenderInputDecorator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecoratorSlot {
    /// The input itself.
    Input,
    /// The label.
    Label,
    /// The hint, shown in place of empty input.
    Hint,
    /// The icon at the start, inside the container.
    PrefixIcon,
    /// The icon at the end, inside the container.
    SuffixIcon,
    /// Text or a widget before the input, on its baseline.
    Prefix,
    /// Text or a widget after the input, on its baseline.
    Suffix,
    /// Helper or error text below the container.
    HelperError,
    /// The counter below the container, at the end.
    Counter,
}

const SLOT_COUNT: usize = 9;

/// The configuration of a [`RenderInputDecorator`].
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct DecoratorConfig {
    /// The role of each child, in child order.
    pub slots: Vec<DecoratorSlot>,
    /// Padding inside the container. `left` is the start side.
    pub content_padding: EdgeInsets,
    /// The border, already resolved for the state. Used for layout.
    pub border: InputBorder,
    /// The border as painted, part way from the previous one while it
    /// animates.
    pub painted_border: InputBorder,
    /// The fill, if filled.
    pub fill_color: Option<Color>,
    /// Room above the input for the floating label (0 for outlines).
    pub floating_label_height: f64,
    /// How far the label has floated, 0 to 1 (eased).
    pub float_progress: f64,
    /// Dense: no minimum height.
    pub is_dense: bool,
    /// Collapsed: no minimum height, no label room.
    pub is_collapsed: bool,
    /// Whether the container fills the height.
    pub expands: bool,
    /// Vertical alignment of the input, -1 top to 1 bottom; `None` is top
    /// for underlines and center for outlines.
    pub text_align_vertical: Option<f64>,
    /// Whether the label sits on the input's baseline rather than in the
    /// container's middle.
    pub align_label_with_hint: bool,
    /// Whether the start side is on the right.
    pub rtl: bool,
}

/// The geometry worked out by the last layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Computed {
    width: f64,
    container_height: f64,
    /// The label's unscaled box in LTR layout space.
    label: Option<Rect>,
    /// Where the floated label starts, in LTR layout space.
    float_start_x: f64,
}

/// Lays out and paints a decorated field. Flutter's `_RenderDecoration`.
///
/// The container (fill and border) is painted by this object; the
/// children are the pieces named by [`DecoratorConfig::slots`].
#[derive(Clone, Debug)]
pub struct RenderInputDecorator {
    /// The configuration.
    pub config: DecoratorConfig,
    computed: Computed,
}

impl RenderInputDecorator {
    /// A decorator with `config`.
    pub fn new(config: DecoratorConfig) -> Self {
        Self {
            config,
            computed: Computed::default(),
        }
    }

    /// The height of the container (without helper, error and counter).
    pub fn container_height(&self) -> f64 {
        self.computed.container_height
    }

    /// The container in local coordinates.
    pub fn container_rect(&self) -> Rect {
        Rect::from_ltwh(0.0, 0.0, self.computed.width, self.computed.container_height)
    }

    /// The label's transform from its own coordinates to local ones, or
    /// `None` without a label.
    pub fn label_transform(&self) -> Option<Affine> {
        let label = self.computed.label?;
        let t = self.config.float_progress;
        let scale = 1.0 + (FLOATING_LABEL_SCALE - 1.0) * t;
        let floating_y = if self.config.border.is_outline() {
            -label.height() * FLOATING_LABEL_SCALE / 2.0 + self.config.border.side().width / 2.0
        } else {
            self.config.content_padding.top
        };
        let dx = label.left + (self.computed.float_start_x - label.left) * t;
        let dy = label.top + (floating_y - label.top) * t;
        let x = if self.config.rtl {
            self.computed.width - dx - label.width() * scale
        } else {
            dx
        };
        Some(Affine::translate(Offset::new(x, dy)) * Affine::scale(scale, scale))
    }

    /// The label's painted box in local coordinates (after the float
    /// transform), or `None` without a label.
    pub fn label_rect(&self) -> Option<Rect> {
        let label = self.computed.label?;
        let t = self.label_transform()?;
        Some(t.transform_rect_bbox(Rect::from_origin_size(Offset::ZERO, label.size())))
    }

    /// The outline gap as (start x in local coordinates, full width
    /// including padding), or `None` when there is no gap.
    pub fn gap(&self) -> Option<(f64, f64)> {
        let (start, open) = self.path_gap()?;
        Some((self.config.border.side().width / 2.0 + start, open))
    }

    /// The gap as [`InputBorder::paint`] takes it: start from the left of
    /// the stroke's center line, and width. Like Flutter, the start is the
    /// floated label's x (in the decorator's coordinates) less the gap
    /// padding, applied from the center line.
    fn path_gap(&self) -> Option<(f64, f64)> {
        let label = self.computed.label?;
        let InputBorder::Outline {
            side, gap_padding, ..
        } = self.config.border
        else {
            return None;
        };
        let t = self.config.float_progress;
        if t <= 0.0 {
            return None;
        }
        let extent = label.width() * FLOATING_LABEL_SCALE;
        let open = (extent + 2.0 * gap_padding) * t;
        let start = (self.computed.float_start_x - gap_padding).max(0.0);
        let start = if self.config.rtl {
            (self.computed.width - side.width) - start - open
        } else {
            start
        };
        Some((start, open))
    }

    fn ids(&self, children: &[RenderId]) -> [Option<RenderId>; SLOT_COUNT] {
        let mut ids = [None; SLOT_COUNT];
        for (slot, id) in self.config.slots.iter().zip(children) {
            ids[*slot as usize] = Some(*id);
        }
        ids
    }

    fn vertical_factor(&self) -> f64 {
        let align = self
            .config
            .text_align_vertical
            .unwrap_or(if self.is_outline_aligned() { 0.0 } else { -1.0 });
        f64::midpoint(align, 1.0)
    }

    fn is_outline_aligned(&self) -> bool {
        !self.config.is_collapsed && self.config.border.is_outline()
    }
}

/// Laid out sizes and baselines per slot.
#[derive(Clone, Copy, Debug, Default)]
struct Boxes {
    size: [Size; SLOT_COUNT],
    baseline: [f64; SLOT_COUNT],
}

impl Boxes {
    fn w(&self, slot: DecoratorSlot) -> f64 {
        self.size[slot as usize].width
    }

    fn h(&self, slot: DecoratorSlot) -> f64 {
        self.size[slot as usize].height
    }

    fn b(&self, slot: DecoratorSlot) -> f64 {
        self.baseline[slot as usize]
    }
}

/// `c` with its max width set to `w` (and its min width at most `w`).
fn with_max_width(c: BoxConstraints, w: f64) -> BoxConstraints {
    BoxConstraints::new(c.min_width.min(w), w, c.min_height, c.max_height)
}

/// `c` with a tight width `w`.
fn with_width(c: BoxConstraints, w: f64) -> BoxConstraints {
    BoxConstraints::new(w, w, c.min_height, c.max_height)
}

fn layout_line_box(
    ctx: &mut LayoutCtx<'_>,
    boxes: &mut Boxes,
    ids: &[Option<RenderId>; SLOT_COUNT],
    slot: DecoratorSlot,
    constraints: BoxConstraints,
) {
    let Some(id) = ids[slot as usize] else {
        return;
    };
    let size = ctx.layout_child(id, constraints.normalize());
    boxes.size[slot as usize] = size;
    boxes.baseline[slot as usize] = ctx
        .child_baseline(id, TextBaseline::Alphabetic)
        .unwrap_or(size.height);
}

/// The vertical results of [`RenderInputDecorator::layout_vertical`].
struct Vertical {
    container_height: f64,
    baseline: f64,
    subtext_baseline: f64,
    subtext_height: f64,
}

impl RenderInputDecorator {
    /// Lays out the children horizontally sized and returns the overall
    /// width. Flutter's `_layout`, first half.
    fn layout_boxes(
        &self,
        ctx: &mut LayoutCtx<'_>,
        ids: &[Option<RenderId>; SLOT_COUNT],
        constraints: BoxConstraints,
    ) -> (Boxes, f64) {
        use DecoratorSlot as S;
        let mut b = Boxes::default();
        let loose = constraints.loosen();
        let pad = self.config.content_padding;
        layout_line_box(ctx, &mut b, ids, S::PrefixIcon, loose);
        layout_line_box(ctx, &mut b, ids, S::SuffixIcon, loose);
        let content = with_max_width(loose, (loose.max_width - pad.horizontal()).max(0.0));
        layout_line_box(ctx, &mut b, ids, S::Prefix, content);
        layout_line_box(ctx, &mut b, ids, S::Suffix, content);
        let width = if constraints.max_width.is_finite() {
            constraints.max_width
        } else {
            let input =
                ids[S::Input as usize].map_or(0.0, |id| ctx.child_max_intrinsic_width(id, f64::INFINITY));
            constraints.constrain_width(
                pad.horizontal()
                    + b.w(S::PrefixIcon)
                    + b.w(S::Prefix)
                    + input
                    + b.w(S::Suffix)
                    + b.w(S::SuffixIcon),
            )
        };
        let start_pad = if ids[S::PrefixIcon as usize].is_some() {
            0.0
        } else {
            pad.left
        };
        let end_pad = if ids[S::SuffixIcon as usize].is_some() {
            0.0
        } else {
            pad.right
        };
        let input_width = (width
            - (start_pad
                + b.w(S::PrefixIcon)
                + b.w(S::Prefix)
                + b.w(S::Suffix)
                + b.w(S::SuffixIcon)
                + end_pad))
            .max(0.0);
        let t = self.config.float_progress;
        let inverted_scale = 1.0 + (1.0 / FLOATING_LABEL_SCALE - 1.0) * t;
        let mut suffix_icon_width = b.w(S::SuffixIcon);
        if self.config.border.is_outline() {
            suffix_icon_width *= 1.0 - t;
        }
        let label_width = (width - (pad.left + b.w(S::PrefixIcon) + suffix_icon_width + pad.right)).max(0.0);
        layout_line_box(
            ctx,
            &mut b,
            ids,
            S::Label,
            with_max_width(loose, label_width * inverted_scale),
        );
        layout_line_box(ctx, &mut b, ids, S::Hint, with_width(loose, input_width));
        layout_line_box(ctx, &mut b, ids, S::Counter, content);
        let helper_width = (content.max_width - b.w(S::Counter)).max(0.0);
        layout_line_box(
            ctx,
            &mut b,
            ids,
            S::HelperError,
            with_max_width(content, helper_width),
        );
        (b, width.max(0.0))
    }

    /// Lays out the input and works out the vertical metrics. Flutter's
    /// `_layout`, second half.
    fn layout_vertical(
        &self,
        ctx: &mut LayoutCtx<'_>,
        ids: &[Option<RenderId>; SLOT_COUNT],
        b: &mut Boxes,
        constraints: BoxConstraints,
        input_width: f64,
    ) -> Vertical {
        use DecoratorSlot as S;
        let pad = self.config.content_padding;
        let has = |s: S| ids[s as usize].is_some();
        let label_height = if has(S::Label) {
            self.config.floating_label_height
        } else {
            0.0
        };
        let top_height = if self.config.border.is_outline() {
            (label_height - b.b(S::Label)).max(0.0)
        } else {
            label_height
        };
        let counter_height = if has(S::Counter) {
            b.b(S::Counter) + SUBTEXT_GAP
        } else {
            0.0
        };
        let helper_exists = has(S::HelperError) && b.h(S::HelperError) > 0.0;
        let helper_height = if helper_exists {
            b.h(S::HelperError) + SUBTEXT_GAP
        } else {
            0.0
        };
        let bottom_height = counter_height.max(helper_height);
        let input_constraints = with_width(
            constraints.loosen().deflate(EdgeInsets::ltrb(
                0.0,
                pad.top + top_height,
                0.0,
                pad.bottom + bottom_height,
            )),
            input_width,
        );
        layout_line_box(ctx, b, ids, S::Input, input_constraints);
        let input_height = b.h(S::Hint).max(b.h(S::Input));
        let internal_baseline = b.b(S::Input).max(b.b(S::Hint));
        let fix_height = b.b(S::Prefix).max(b.b(S::Suffix));
        let fix_above = (fix_height - internal_baseline).max(0.0);
        let fix_below_baseline = (b.h(S::Prefix) - b.b(S::Prefix)).max(b.h(S::Suffix) - b.b(S::Suffix));
        let fix_below = (fix_below_baseline - (input_height - internal_baseline)).max(0.0);
        let icon_height = b.h(S::PrefixIcon).max(b.h(S::SuffixIcon));
        let content_height =
            icon_height.max(top_height + pad.top + fix_above + input_height + fix_below + pad.bottom);
        let min_height = if self.config.is_dense || self.config.is_collapsed || self.config.expands {
            0.0
        } else {
            MIN_INTERACTIVE_DIMENSION
        };
        let max_height = (constraints.max_height - bottom_height).max(0.0);
        let container_height = if self.config.expands {
            max_height
        } else {
            content_height.max(min_height).min(max_height)
        };
        let interactive_adjustment = if min_height > content_height {
            (min_height - content_height) / 2.0
        } else {
            0.0
        };
        let overflow = (content_height - max_height).max(0.0);
        let factor = self.vertical_factor();
        let baseline_adjustment = fix_above - overflow * (1.0 - factor);
        let top_baseline =
            pad.top + top_height + internal_baseline + baseline_adjustment + interactive_adjustment;
        let max_content_height = container_height - pad.vertical() - top_height;
        let alignable = fix_above + input_height + fix_below;
        let max_vertical_offset = max_content_height - alignable;
        let input_baseline = top_baseline + max_vertical_offset * factor;
        let baseline = if self.is_outline_aligned() {
            let center =
                internal_baseline + baseline_adjustment / 2.0 + (container_height - input_height) / 2.0;
            let top = top_baseline;
            let bottom = top_baseline + max_vertical_offset;
            let align = 2.0 * factor - 1.0;
            if align <= 0.0 {
                center + (top - center) * -align
            } else {
                center + (bottom - center) * align
            }
        } else {
            input_baseline
        };
        let mut subtext_baseline = 0.0_f64;
        let mut subtext_height = 0.0_f64;
        if has(S::Counter) {
            subtext_baseline = container_height + SUBTEXT_GAP + b.b(S::Counter);
            subtext_height = b.h(S::Counter) + SUBTEXT_GAP;
        }
        if helper_exists {
            subtext_baseline = subtext_baseline.max(container_height + SUBTEXT_GAP + b.b(S::HelperError));
            subtext_height = subtext_height.max(helper_height);
        }
        Vertical {
            container_height,
            baseline,
            subtext_baseline,
            subtext_height,
        }
    }

    /// Positions every child in LTR layout space, then mirrors for RTL.
    fn position(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        ids: &[Option<RenderId>; SLOT_COUNT],
        b: &Boxes,
        v: &Vertical,
        width: f64,
    ) {
        use DecoratorSlot as S;
        let pad = self.config.content_padding;
        let mut place: Vec<(S, Offset)> = Vec::new();
        let center = |s: S, x: f64| (s, Offset::new(x, (v.container_height - b.h(s)) / 2.0));
        let on_baseline = |s: S, x: f64| (s, Offset::new(x, v.baseline - b.b(s)));
        let has = |s: S| ids[s as usize].is_some();
        let mut start = pad.left;
        let mut end = width - pad.right;
        if has(S::PrefixIcon) {
            start = 0.0;
            place.push(center(S::PrefixIcon, start));
            start += b.w(S::PrefixIcon);
        }
        if has(S::Label) {
            place.push(if self.config.align_label_with_hint {
                on_baseline(S::Label, start)
            } else {
                center(S::Label, start)
            });
        }
        if has(S::Prefix) {
            place.push(on_baseline(S::Prefix, start));
            start += b.w(S::Prefix);
        }
        if has(S::Input) {
            place.push(on_baseline(S::Input, start));
        }
        if has(S::Hint) {
            place.push(on_baseline(S::Hint, start));
        }
        if has(S::SuffixIcon) {
            end += pad.right;
            place.push(center(S::SuffixIcon, end - b.w(S::SuffixIcon)));
            end -= b.w(S::SuffixIcon);
        }
        if has(S::Suffix) {
            place.push(on_baseline(S::Suffix, end - b.w(S::Suffix)));
        }
        let sub = |s: S, x: f64| (s, Offset::new(x, v.subtext_baseline - b.b(s)));
        if has(S::HelperError) {
            place.push(sub(S::HelperError, pad.left));
        }
        if has(S::Counter) {
            place.push(sub(S::Counter, width - pad.right - b.w(S::Counter)));
        }
        self.computed.label = None;
        for (slot, offset) in place {
            let Some(id) = ids[slot as usize] else { continue };
            let size = b.size[slot as usize];
            if slot == S::Label {
                self.computed.label = Some(Rect::from_origin_size(offset, size));
                let mut float_x = offset.dx;
                if has(S::PrefixIcon) && !self.config.align_label_with_hint && self.config.border.is_outline()
                {
                    float_x += -b.w(S::PrefixIcon) + pad.left;
                }
                self.computed.float_start_x = float_x;
            }
            let x = if self.config.rtl {
                width - offset.dx - size.width
            } else {
                offset.dx
            };
            ctx.position_child(id, Offset::new(x, offset.dy));
        }
    }

    fn paint_container(&self, canvas: &mut Canvas, offset: Offset) {
        let rect = self.container_rect().shift(offset);
        if let Some(fill) = self.config.fill_color
            && fill.a > 0.0
        {
            canvas.draw_rrect(self.config.painted_border.outer_rrect(rect), &Paint::fill(fill));
        }
        self.config.painted_border.paint(canvas, rect, self.path_gap());
    }
}

impl RenderObject for RenderInputDecorator {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        use DecoratorSlot as S;
        let children = ctx.children();
        let ids = self.ids(&children);
        let (mut boxes, width) = self.layout_boxes(ctx, &ids, constraints);
        let pad = self.config.content_padding;
        let start_pad = if ids[S::PrefixIcon as usize].is_some() {
            0.0
        } else {
            pad.left
        };
        let end_pad = if ids[S::SuffixIcon as usize].is_some() {
            0.0
        } else {
            pad.right
        };
        let input_width = (width
            - (start_pad
                + boxes.w(S::PrefixIcon)
                + boxes.w(S::Prefix)
                + boxes.w(S::Suffix)
                + boxes.w(S::SuffixIcon)
                + end_pad))
            .max(0.0);
        let v = self.layout_vertical(ctx, &ids, &mut boxes, constraints, input_width);
        self.position(ctx, &ids, &boxes, &v, width);
        self.computed.width = width;
        self.computed.container_height = v.container_height;
        constraints.constrain(Size::new(width, v.container_height + v.subtext_height))
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        use DecoratorSlot as S;
        self.paint_container(ctx.canvas(), offset);
        let children: Vec<RenderId> = ctx.children().collect();
        let ids = self.ids(&children);
        if let (Some(label), Some(transform)) = (ids[S::Label as usize], self.label_transform()) {
            let canvas = ctx.canvas();
            canvas.save();
            canvas.transform(Affine::translate(offset) * transform);
            ctx.paint_child(label, Offset::ZERO);
            ctx.canvas().restore();
        }
        let order = [
            S::Hint,
            S::Input,
            S::Prefix,
            S::Suffix,
            S::PrefixIcon,
            S::SuffixIcon,
            S::HelperError,
            S::Counter,
        ];
        for slot in order {
            if let Some(id) = ids[slot as usize] {
                let child_offset = ctx.child_offset(id);
                ctx.paint_child(id, offset + child_offset);
            }
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let children: Vec<RenderId> = ctx.children().collect();
        for (slot, id) in self.config.slots.iter().zip(children).rev() {
            if *slot == DecoratorSlot::Label {
                continue;
            }
            let child_offset = ctx.child_offset(id);
            if ctx.hit_test_child(id, position - child_offset) {
                ctx.add_self(position);
                return true;
            }
        }
        ctx.add_self(position);
        true
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.intrinsic_width(ctx, height, false)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.intrinsic_width(ctx, height, true)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let width = if constraints.max_width.is_finite() {
            constraints.max_width
        } else {
            self.intrinsic_width(ctx, f64::INFINITY, true)
        };
        constraints.constrain(Size::new(width, self.intrinsic_height(ctx, width)))
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let children: Vec<RenderId> = ctx.children().collect();
        let input = self.ids(&children)[DecoratorSlot::Input as usize]?;
        let b = ctx.child_baseline(input, baseline)?;
        Some(b + ctx.child_offset(input).dy)
    }

    fn debug_name(&self) -> &'static str {
        "RenderInputDecorator"
    }
}

impl RenderInputDecorator {
    fn intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64, max: bool) -> f64 {
        use DecoratorSlot as S;
        let children: Vec<RenderId> = ctx.children().collect();
        let ids = self.ids(&children);
        let mut w = |s: S| {
            ids[s as usize].map_or(0.0, |id| {
                if max {
                    ctx.child_max_intrinsic_width(id, height)
                } else {
                    ctx.child_min_intrinsic_width(id, height)
                }
            })
        };
        let input = w(S::Input).max(w(S::Hint));
        let pad = self.config.content_padding;
        pad.horizontal() + w(S::PrefixIcon) + w(S::Prefix) + input + w(S::Suffix) + w(S::SuffixIcon)
    }

    fn intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        use DecoratorSlot as S;
        let children: Vec<RenderId> = ctx.children().collect();
        let ids = self.ids(&children);
        let mut h = |s: S| ids[s as usize].map_or(0.0, |id| ctx.child_min_intrinsic_height(id, width));
        let pad = self.config.content_padding;
        let top = if ids[S::Label as usize].is_some() && !self.config.border.is_outline() {
            self.config.floating_label_height
        } else {
            0.0
        };
        let input = h(S::Input).max(h(S::Hint)).max(h(S::Prefix)).max(h(S::Suffix));
        let icons = h(S::PrefixIcon).max(h(S::SuffixIcon));
        let content = icons.max(top + pad.vertical() + input);
        let min = if self.config.is_dense || self.config.is_collapsed {
            0.0
        } else {
            MIN_INTERACTIVE_DIMENSION
        };
        let sub = h(S::HelperError).max(h(S::Counter));
        let sub = if sub > 0.0 { sub + SUBTEXT_GAP } else { 0.0 };
        content.max(min) + sub
    }
}

/// The widget for [`RenderInputDecorator`].
#[derive(Clone, Debug)]
struct DecoratorLayout {
    config: DecoratorConfig,
    children: Vec<Widget>,
}

impl RenderObjectWidget for DecoratorLayout {
    type Render = RenderInputDecorator;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderInputDecorator {
        RenderInputDecorator::new(self.config.clone())
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderInputDecorator>) {
        let new = &self.config;
        let painted = new.painted_border;
        render.paint_if(
            |r| r.config.painted_border != painted,
            |r| r.config.painted_border = painted,
        );
        render.layout_if(|r| r.config != *new, |r| r.config = new.clone());
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

// ---------------------------------------------------------------------------
// The widget.

/// Shows an [`InputDecoration`] around a field. Flutter's
/// `InputDecorator`.
///
/// The label floats (or sinks) over 167 ms with Flutter's
/// `fastOutSlowIn` curve when focus or emptiness changes, and border colors
/// and widths change along the same curve.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct InputDecorator {
    /// What to show.
    pub decoration: InputDecoration,
    /// The style the label, hint and affixes are based on (the field's).
    pub base_style: Option<TextStyle>,
    /// Vertical alignment of the input, -1 top to 1 bottom.
    pub text_align_vertical: Option<f64>,
    /// Whether the input has focus.
    pub is_focused: bool,
    /// Whether the pointer is over the field.
    pub is_hovering: bool,
    /// Whether the input is empty (shows the hint, sinks the label).
    pub is_empty: bool,
    /// Whether the container fills the available height.
    pub expands: bool,
    /// The input.
    pub child: Option<Widget>,
}

impl InputDecorator {
    /// Decorates `child` with `decoration`.
    pub fn new<M>(decoration: InputDecoration, child: impl IntoWidget<M>) -> Self {
        Self {
            decoration,
            base_style: None,
            text_align_vertical: None,
            is_focused: false,
            is_hovering: false,
            is_empty: false,
            expands: false,
            child: Some(child.into_widget()),
        }
    }

    /// Sets whether the input is focused.
    pub fn focused(mut self, focused: bool) -> Self {
        self.is_focused = focused;
        self
    }

    /// Sets whether the pointer hovers.
    pub fn hovering(mut self, hovering: bool) -> Self {
        self.is_hovering = hovering;
        self
    }

    /// Sets whether the input is empty.
    pub fn empty(mut self, empty: bool) -> Self {
        self.is_empty = empty;
        self
    }

    /// Whether the label floats in this configuration (before animation).
    pub fn label_should_float(&self, behavior: FloatingLabelBehavior) -> bool {
        match behavior {
            FloatingLabelBehavior::Always => true,
            FloatingLabelBehavior::Never => false,
            FloatingLabelBehavior::Auto => !self.is_empty || (self.is_focused && self.decoration.enabled),
        }
    }

    fn states(&self) -> DecoratorStates {
        DecoratorStates {
            focused: self.is_focused && self.decoration.enabled,
            hovered: self.is_hovering && self.decoration.enabled,
            disabled: !self.decoration.enabled,
            error: self.decoration.has_error(),
        }
    }
}

/// The state of an [`InputDecorator`]: the label and border animations.
#[derive(Debug)]
pub struct InputDecoratorState {
    float: AnimationController,
    reversing: bool,
    /// Runs from 0 to 1 when the resolved border changes.
    border: AnimationController,
    /// The border it changes from and to; unset before the first build.
    borders: Option<(InputBorder, InputBorder)>,
}

impl InputDecoratorState {
    /// How far the label has floated, 0 to 1, after the curve.
    pub fn float_progress(&self) -> f64 {
        let t = self.float.value();
        if self.reversing {
            curves::FAST_OUT_SLOW_IN.flipped().transform(t)
        } else {
            curves::FAST_OUT_SLOW_IN.transform(t)
        }
    }

    /// The raw animation value, 0 to 1.
    pub fn float_value(&self) -> f64 {
        self.float.value()
    }

    /// The border to paint now, given the one the state resolves to: a
    /// change runs over [`DECORATOR_TRANSITION_DURATION`] (fast out, slow
    /// in) from the previous border, as Flutter's `_BorderContainer`.
    fn animated_border(&mut self, target: InputBorder, cx: &mut BuildCx<'_>) -> InputBorder {
        match self.borders {
            None => self.borders = Some((target, target)),
            Some((_, to)) if to != target => {
                self.borders = Some((to, target));
                self.border.forward(Some(0.0));
                cx.start_ticker();
            }
            Some(_) => {}
        }
        let from = self.borders.map_or(target, |b| b.0);
        InputBorder::lerp(
            from,
            target,
            curves::FAST_OUT_SLOW_IN.transform(self.border.value()),
        )
    }
}

impl StatefulWidget for InputDecorator {
    type State = InputDecoratorState;

    fn create_state(&self) -> InputDecoratorState {
        let floating = self.label_should_float(self.decoration.floating_label_behavior.unwrap_or_default());
        InputDecoratorState {
            float: AnimationController::new(DECORATOR_TRANSITION_DURATION).with_value(if floating {
                1.0
            } else {
                0.0
            }),
            reversing: false,
            border: AnimationController::new(DECORATOR_TRANSITION_DURATION).with_value(1.0),
            borders: None,
        }
    }
}

/// The text style of a slot: `style` with one line and an ellipsis.
fn line(style: TextStyle, child: Widget) -> Widget {
    DefaultTextStyle::new(style, child)
        .max_lines(1)
        .overflow(TextOverflow::Ellipsis)
        .into_widget()
}

/// An icon slot: at least 48 x 48, the icon centered in `color`.
fn icon_box(icon: Widget, color: Color, constraints: Option<BoxConstraints>) -> Widget {
    let constraints = constraints.unwrap_or(BoxConstraints::new(
        MIN_INTERACTIVE_DIMENSION,
        f64::INFINITY,
        MIN_INTERACTIVE_DIMENSION,
        f64::INFINITY,
    ));
    ConstrainedBox::new(constraints)
        .child(
            Align::new(Alignment::CENTER)
                .factors(Some(1.0), Some(1.0))
                .child(IconTheme::merge(
                    IconThemeData::new().with_color(color).with_size(24.0),
                    icon,
                )),
        )
        .into_widget()
}

impl State<InputDecorator> for InputDecoratorState {
    fn did_update_widget_with_cx(
        &mut self,
        old: &InputDecorator,
        new: &InputDecorator,
        cx: &mut BuildCx<'_>,
    ) {
        let behavior = |w: &InputDecorator| w.decoration.floating_label_behavior.unwrap_or_default();
        let was = old.label_should_float(behavior(old));
        let now = new.label_should_float(behavior(new));
        if was != now {
            self.reversing = !now;
            if now {
                self.float.forward(None);
            } else {
                self.float.reverse(None);
            }
            cx.start_ticker();
        }
    }

    fn on_tick(&mut self, _widget: &InputDecorator, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let float = self.float.tick(elapsed);
        let border = self.border.tick(elapsed);
        if float.changed || border.changed {
            cx.mark_needs_build();
        }
        if !float.animating && !border.animating {
            cx.stop_ticker();
        }
    }

    #[allow(clippy::too_many_lines, reason = "one slot after another")]
    fn build(&mut self, widget: &InputDecorator, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let states = widget.states();
        let r = resolve(&widget.decoration, &theme, states);
        let border = self.animated_border(r.border, cx);
        let d = &widget.decoration;
        let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        let progress = self.float_progress();
        let floating = widget.label_should_float(r.behavior);
        let mut slots = Vec::new();
        let mut children = Vec::new();
        let mut push = |slot: DecoratorSlot, child: Widget| {
            slots.push(slot);
            children.push(child);
        };
        let base = widget
            .base_style
            .clone()
            .unwrap_or_else(|| theme.text_theme.body_large.clone());
        if let Some(child) = &widget.child {
            push(DecoratorSlot::Input, child.clone());
        }
        let label = d
            .label
            .clone()
            .or_else(|| d.label_text.clone().map(|t| Text::new(t).into_widget()));
        let label_hidden = r.behavior == FloatingLabelBehavior::Never && !widget.is_empty;
        if let Some(label) = label
            && !label_hidden
        {
            let style = if progress > 0.0 {
                d.floating_label_style
                    .clone()
                    .or_else(|| theme.input_decoration_theme.floating_label_style.clone())
                    .map_or_else(|| r.label_style.clone(), |s| r.label_style.merge(&s))
            } else {
                r.label_style.clone()
            };
            push(DecoratorSlot::Label, line(base.merge(&style), label));
        }
        let has_inline_label = d.has_label() && !floating && !label_hidden;
        if let Some(hint) = &d.hint_text {
            let visible = widget.is_empty && !has_inline_label;
            let text = line(base.merge(&r.hint_style), Text::new(hint.clone()).into_widget());
            push(
                DecoratorSlot::Hint,
                Opacity::new(if visible { 1.0 } else { 0.0 })
                    .child(text)
                    .into_widget(),
            );
        }
        let affix_visible = !d.has_label() || floating;
        let affix_style = base.merge(&r.affix_style);
        let affix = |w: Option<Widget>, t: Option<String>| {
            w.or_else(|| t.map(|t| Text::new(t).into_widget())).map(|w| {
                Opacity::new(if affix_visible { 1.0 } else { 0.0 })
                    .child(line(affix_style.clone(), w))
                    .into_widget()
            })
        };
        if let Some(w) = affix(d.prefix.clone(), d.prefix_text.clone()) {
            push(DecoratorSlot::Prefix, w);
        }
        if let Some(w) = affix(d.suffix.clone(), d.suffix_text.clone()) {
            push(DecoratorSlot::Suffix, w);
        }
        if let Some(icon) = &d.prefix_icon {
            push(
                DecoratorSlot::PrefixIcon,
                icon_box(icon.clone(), r.prefix_icon_color, d.prefix_icon_constraints),
            );
        }
        if let Some(icon) = &d.suffix_icon {
            push(
                DecoratorSlot::SuffixIcon,
                icon_box(icon.clone(), r.suffix_icon_color, d.suffix_icon_constraints),
            );
        }
        if let Some(error) = &d.error_text {
            push(
                DecoratorSlot::HelperError,
                line(r.error_style.clone(), Text::new(error.clone()).into_widget()),
            );
        } else if let Some(helper) = &d.helper_text {
            push(
                DecoratorSlot::HelperError,
                line(r.helper_style.clone(), Text::new(helper.clone()).into_widget()),
            );
        }
        let counter = d
            .counter
            .clone()
            .or_else(|| d.counter_text.clone().map(|t| Text::new(t).into_widget()));
        if let Some(counter) = counter {
            push(DecoratorSlot::Counter, line(r.counter_style.clone(), counter));
        }
        let layout = DecoratorLayout {
            config: DecoratorConfig {
                slots,
                content_padding: r.padding,
                border: r.border,
                painted_border: border,
                fill_color: r.fill,
                floating_label_height: r.floating_label_height,
                float_progress: progress,
                is_dense: r.is_dense,
                is_collapsed: r.is_collapsed,
                expands: widget.expands,
                text_align_vertical: widget.text_align_vertical,
                align_label_with_hint: r.align_label_with_hint,
                rtl,
            },
            children,
        };
        let constraints = d.constraints.or(theme.input_decoration_theme.constraints);
        match constraints {
            Some(c) => ConstrainedBox::new(c).child(layout).into_widget(),
            None => layout.into_widget(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_sides_by_state() {
        let s = ColorScheme::light();
        let focused = DecoratorStates {
            focused: true,
            ..DecoratorStates::default()
        };
        assert_eq!(
            default_border_side(&s, true, focused),
            BorderSide::new(s.primary, 2.0)
        );
        assert_eq!(
            default_border_side(&s, true, DecoratorStates::default()),
            BorderSide::new(s.outline, 1.0)
        );
        assert_eq!(
            default_border_side(&s, false, DecoratorStates::default()),
            BorderSide::new(s.on_surface_variant, 1.0)
        );
    }

    #[test]
    fn gap_path_skips_the_gap() {
        let rr = RRect::from_rect_and_radius(Rect::from_ltwh(0.5, 0.5, 199.0, 55.0), Radius::circular(4.0));
        let path = gap_border_path(rr, 8.0, 40.0, 1.0);
        // The top edge between the gap ends is not drawn.
        assert!(!path.contains(Offset::new(30.0, 0.5)));
        assert!(path.bounds().width() > 190.0);
    }
}
