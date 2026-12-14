//! Text and paragraph styles, mirroring Flutter's `painting` text types.

use std::sync::Arc;

use molt_core::{Color, Offset, TextDirection};

use crate::convert::to_f32;

/// The thickness of the glyphs used to draw text.
///
/// Mirrors Flutter's `FontWeight`. Values run from 100 (thinnest) to 900
/// (thickest), as in CSS and OpenType.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontWeight(u16);

impl FontWeight {
    /// Thin, the least thick.
    pub const W100: Self = Self(100);
    /// Extra-light.
    pub const W200: Self = Self(200);
    /// Light.
    pub const W300: Self = Self(300);
    /// Normal, regular, plain.
    pub const W400: Self = Self(400);
    /// Medium.
    pub const W500: Self = Self(500);
    /// Semi-bold.
    pub const W600: Self = Self(600);
    /// Bold.
    pub const W700: Self = Self(700);
    /// Extra-bold.
    pub const W800: Self = Self(800);
    /// Black, the most thick.
    pub const W900: Self = Self(900);
    /// The default weight, [`W400`](Self::W400).
    pub const NORMAL: Self = Self::W400;
    /// The usual bold weight, [`W700`](Self::W700).
    pub const BOLD: Self = Self::W700;

    /// A weight from a raw value, clamped to `1..=1000` as OpenType allows.
    pub const fn new(value: u16) -> Self {
        if value < 1 {
            Self(1)
        } else if value > 1000 {
            Self(1000)
        } else {
            Self(value)
        }
    }

    /// The numeric weight, 400 for normal and 700 for bold.
    pub const fn value(self) -> u16 {
        self.0
    }

    /// The nine standard weights, thinnest first, Flutter's
    /// `FontWeight.values`.
    pub const VALUES: [Self; 9] = [
        Self::W100,
        Self::W200,
        Self::W300,
        Self::W400,
        Self::W500,
        Self::W600,
        Self::W700,
        Self::W800,
        Self::W900,
    ];

    /// The position of this weight in [`VALUES`](Self::VALUES), Flutter's
    /// `FontWeight.index`: `value / 100 - 1`, clamped to `0..=8` for weights
    /// outside 100..=900.
    pub const fn index(self) -> usize {
        let index = (self.0 / 100) as usize;
        if index < 1 {
            0
        } else if index > 9 {
            8
        } else {
            index - 1
        }
    }

    /// Interpolates between two weights, Flutter's `FontWeight.lerp`: the
    /// [`index`](Self::index)es are interpolated and rounded to the nearest
    /// standard weight. A missing side counts as [`NORMAL`](Self::NORMAL);
    /// both missing gives `None`.
    pub fn lerp(a: Option<Self>, b: Option<Self>, t: f64) -> Option<Self> {
        if a.is_none() && b.is_none() {
            return None;
        }
        let ia = f64::from(u8::try_from(a.unwrap_or(Self::NORMAL).index()).unwrap_or(3));
        let ib = f64::from(u8::try_from(b.unwrap_or(Self::NORMAL).index()).unwrap_or(3));
        let index = (ia + (ib - ia) * t).round().clamp(0.0, 8.0);
        Some(Self::VALUES[float_to_index(index)])
    }

    /// The standard weight `delta` steps thicker (negative: thinner), clamped
    /// to [`W100`](Self::W100)..=[`W900`](Self::W900), as
    /// [`TextStyle::apply`]'s `font_weight_delta` does.
    pub fn shifted(self, delta: i32) -> Self {
        let index = i64::try_from(self.index()).unwrap_or(3) + i64::from(delta);
        Self::VALUES[usize::try_from(index.clamp(0, 8)).unwrap_or(3)]
    }
}

/// A non-negative whole number held in an `f64`, as an index.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "callers clamp to a small non-negative whole number first"
)]
fn float_to_index(value: f64) -> usize {
    value as usize
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// Whether to use the upright or italic face of a font family.
///
/// Mirrors Flutter's `FontStyle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontStyle {
    /// Upright glyphs.
    #[default]
    Normal,
    /// Italic glyphs. Synthesized by skewing when the family has no italic face.
    Italic,
}

/// Lines drawn near the text: under it, over it, through it, or any mix.
///
/// Mirrors Flutter's `TextDecoration`, a set of flags. Combine them with
/// [`combine`](Self::combine) or `|`, and test with
/// [`contains`](Self::contains).
///
/// The `PascalCase` constants ([`Underline`](Self::Underline) and friends) are
/// aliases kept from when this was a plain enum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextDecoration(u8);

impl TextDecoration {
    /// No decoration.
    pub const NONE: Self = Self(0);
    /// A line below the text, at the font's underline position.
    pub const UNDERLINE: Self = Self(1);
    /// A line along the top of the text, at the font's ascent.
    pub const OVERLINE: Self = Self(2);
    /// A line through the middle of the text, at the font's strikeout position.
    pub const LINE_THROUGH: Self = Self(4);

    /// Alias of [`NONE`](Self::NONE).
    #[allow(
        non_upper_case_globals,
        reason = "source compatibility with the old enum variant"
    )]
    pub const None: Self = Self::NONE;
    /// Alias of [`UNDERLINE`](Self::UNDERLINE).
    #[allow(
        non_upper_case_globals,
        reason = "source compatibility with the old enum variant"
    )]
    pub const Underline: Self = Self::UNDERLINE;
    /// Alias of [`OVERLINE`](Self::OVERLINE).
    #[allow(
        non_upper_case_globals,
        reason = "source compatibility with the old enum variant"
    )]
    pub const Overline: Self = Self::OVERLINE;
    /// Alias of [`LINE_THROUGH`](Self::LINE_THROUGH).
    #[allow(
        non_upper_case_globals,
        reason = "source compatibility with the old enum variant"
    )]
    pub const LineThrough: Self = Self::LINE_THROUGH;

    /// Every decoration in `decorations` at once, like Flutter's
    /// `TextDecoration.combine`.
    pub fn combine(decorations: impl IntoIterator<Item = Self>) -> Self {
        decorations.into_iter().fold(Self::NONE, Self::union)
    }

    /// Both sets of decorations.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every decoration in `other` is also in `self`. Everything
    /// contains [`NONE`](Self::NONE).
    pub const fn contains(self, other: Self) -> bool {
        self.0 | other.0 == self.0
    }

    /// Whether there is no decoration at all.
    pub const fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for TextDecoration {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl std::ops::BitOrAssign for TextDecoration {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = self.union(rhs);
    }
}

/// How decoration lines are drawn.
///
/// Mirrors Flutter's `TextDecorationStyle`. Dotted and dashed lines are drawn
/// as rows of small rectangles and wavy lines as a stroked curve, so they do
/// not need dash support in the paint layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDecorationStyle {
    /// One solid line.
    #[default]
    Solid,
    /// Two solid lines, one line thickness apart.
    Double,
    /// Square dots, one line thickness apart.
    Dotted,
    /// Dashes three line thicknesses long, two apart.
    Dashed,
    /// A wave.
    Wavy,
}

/// How lines are placed horizontally within the paragraph.
///
/// Mirrors Flutter's `TextAlign`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Align to the left edge.
    Left,
    /// Align to the right edge.
    Right,
    /// Center each line.
    Center,
    /// Stretch the spaces of every line but the last of each paragraph so the
    /// line fills the width.
    Justify,
    /// Align to the leading edge: left for LTR text, right for RTL text.
    #[default]
    Start,
    /// Align to the trailing edge: right for LTR text, left for RTL text.
    End,
}

/// A shadow cast by text, Flutter's `Shadow`.
///
/// The renderer cannot blur glyphs: the paint records the blur
/// ([`blur_sigma`](Self::blur_sigma) as the mask blur), but the vello
/// backend draws glyphs sharp, so a shadow shows as an offset copy of the
/// text in the shadow color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// The shadow color.
    pub color: Color,
    /// How far the shadow is moved from the text.
    pub offset: Offset,
    /// The blur radius, in logical pixels.
    pub blur_radius: f64,
}

impl Default for Shadow {
    /// Flutter's default: opaque black, no offset, no blur.
    fn default() -> Self {
        Self::new(Color::BLACK, Offset::ZERO, 0.0)
    }
}

impl Shadow {
    /// A shadow of `color` moved by `offset` and blurred by `blur_radius`.
    pub const fn new(color: Color, offset: Offset, blur_radius: f64) -> Self {
        Self {
            color,
            offset,
            blur_radius,
        }
    }

    /// The Gaussian sigma for [`blur_radius`](Self::blur_radius), Flutter's
    /// `Shadow.convertRadiusToSigma`: `radius * 0.57735 + 0.5`, zero for no
    /// blur.
    pub fn blur_sigma(&self) -> f64 {
        if self.blur_radius > 0.0 {
            self.blur_radius * 0.57735 + 0.5
        } else {
            0.0
        }
    }

    /// The offset and blur multiplied by `factor`, Flutter's `Shadow.scale`.
    #[must_use]
    pub fn scale(&self, factor: f64) -> Self {
        Self::new(self.color, self.offset * factor, self.blur_radius * factor)
    }

    /// Interpolates two shadows, Flutter's `Shadow.lerp`. A missing side is
    /// the other scaled toward nothing.
    pub fn lerp(a: Option<&Self>, b: Option<&Self>, t: f64) -> Option<Self> {
        match (a, b) {
            (None, None) => None,
            (None, Some(b)) => Some(b.scale(t)),
            (Some(a), None) => Some(a.scale(1.0 - t)),
            (Some(a), Some(b)) => Some(Self::new(
                Color::lerp(a.color, b.color, to_f32(t)),
                Offset::lerp(a.offset, b.offset, t),
                lerp_f64(a.blur_radius, b.blur_radius, t),
            )),
        }
    }

    /// Interpolates two shadow lists, Flutter's `Shadow.lerpList`: shadows
    /// are paired by index, and the extra ones of the longer list are scaled
    /// in or out.
    pub fn lerp_list(a: Option<&[Self]>, b: Option<&[Self]>, t: f64) -> Option<Vec<Self>> {
        if a.is_none() && b.is_none() {
            return None;
        }
        let a = a.unwrap_or(&[]);
        let b = b.unwrap_or(&[]);
        let common = a.len().min(b.len());
        let mut out = Vec::with_capacity(a.len().max(b.len()));
        for i in 0..common {
            out.extend(Self::lerp(Some(&a[i]), Some(&b[i]), t));
        }
        out.extend(a[common..].iter().map(|s| s.scale(1.0 - t)));
        out.extend(b[common..].iter().map(|s| s.scale(t)));
        Some(out)
    }
}

/// An OpenType feature setting, Flutter's `FontFeature`: a four letter tag
/// such as `*b"smcp"` and a value, usually 1 (on) or 0 (off).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontFeature {
    /// The feature tag.
    pub tag: [u8; 4],
    /// The value: 0 turns the feature off, 1 on, larger values pick an
    /// alternate.
    pub value: u16,
}

impl FontFeature {
    /// The feature `tag` set to `value`.
    pub const fn new(tag: [u8; 4], value: u16) -> Self {
        Self { tag, value }
    }

    /// The feature `tag` turned on.
    pub const fn enable(tag: [u8; 4]) -> Self {
        Self::new(tag, 1)
    }

    /// The feature `tag` turned off.
    pub const fn disable(tag: [u8; 4]) -> Self {
        Self::new(tag, 0)
    }

    /// Small capitals, `smcp`.
    pub const fn small_caps() -> Self {
        Self::enable(*b"smcp")
    }

    /// Digits of equal width, `tnum`.
    pub const fn tabular_figures() -> Self {
        Self::enable(*b"tnum")
    }

    /// Standard ligatures turned off, `liga` 0.
    pub const fn no_ligatures() -> Self {
        Self::disable(*b"liga")
    }
}

/// A font variation axis setting, Flutter's `FontVariation`: a four letter
/// axis tag such as `*b"wght"` and a value on that axis. Only variable fonts
/// have axes; other fonts ignore it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontVariation {
    /// The axis tag.
    pub axis: [u8; 4],
    /// The value on the axis.
    pub value: f64,
}

impl FontVariation {
    /// Axis `axis` at `value`.
    pub const fn new(axis: [u8; 4], value: f64) -> Self {
        Self { axis, value }
    }

    /// The weight axis, `wght`, usually 1..=1000.
    pub const fn weight(value: f64) -> Self {
        Self::new(*b"wght", value)
    }

    /// The width axis, `wdth`, a percentage of normal width.
    pub const fn width(value: f64) -> Self {
        Self::new(*b"wdth", value)
    }

    /// The slant axis, `slnt`, in degrees.
    pub const fn slant(value: f64) -> Self {
        Self::new(*b"slnt", value)
    }

    /// The italic axis, `ital`, 0 or 1.
    pub const fn italic(value: f64) -> Self {
        Self::new(*b"ital", value)
    }

    /// The optical size axis, `opsz`, in points.
    pub const fn optical_size(value: f64) -> Self {
        Self::new(*b"opsz", value)
    }

    /// Interpolates two settings of the same axis, Flutter's
    /// `FontVariation.lerp`. Different axes, or a missing side, switch from
    /// `a` to `b` at `t = 0.5`. Values are clamped to the OpenType Fixed
    /// range.
    pub fn lerp(a: Option<&Self>, b: Option<&Self>, t: f64) -> Option<Self> {
        match (a, b) {
            (Some(a), Some(b)) if a.axis == b.axis => Some(Self::new(
                a.axis,
                lerp_f64(a.value, b.value, t).clamp(-32768.0, 32768.0 - 1.0 / 65536.0),
            )),
            _ => {
                if t < 0.5 {
                    a.copied()
                } else {
                    b.copied()
                }
            }
        }
    }

    /// Interpolates two variation lists, Flutter's `lerpFontVariations`.
    ///
    /// `t = 0` gives `a` and `t = 1` gives `b`. If either is missing or
    /// empty the lists switch at `t = 0.5`. Otherwise settings are paired by
    /// position while the axes match, and the rest by axis (in the order the
    /// axes first appear in `a`, then `b`; Flutter's order there is a hash
    /// set's), where an axis on one side only switches at `t = 0.5`.
    pub fn lerp_list(a: Option<&[Self]>, b: Option<&[Self]>, t: f64) -> Option<Vec<Self>> {
        if t == 0.0 {
            return a.map(<[Self]>::to_vec);
        }
        if t == 1.0 {
            return b.map(<[Self]>::to_vec);
        }
        let (Some(a), Some(b)) = (a.filter(|a| !a.is_empty()), b.filter(|b| !b.is_empty())) else {
            return if t < 0.5 {
                a.map(<[Self]>::to_vec)
            } else {
                b.map(<[Self]>::to_vec)
            };
        };
        let mut out = Vec::new();
        let common = a.len().min(b.len());
        let mut index = 0;
        while index < common && a[index].axis == b[index].axis {
            out.extend(Self::lerp(Some(&a[index]), Some(&b[index]), t));
            index += 1;
        }
        let mut axes: Vec<[u8; 4]> = Vec::new();
        for v in a[index..].iter().chain(&b[index..]) {
            if !axes.contains(&v.axis) {
                axes.push(v.axis);
            }
        }
        for axis in axes {
            // As with Flutter's maps, a later duplicate axis wins.
            let from = a[index..].iter().rev().find(|v| v.axis == axis);
            let to = b[index..].iter().rev().find(|v| v.axis == axis);
            out.extend(Self::lerp(from, to, t));
        }
        Some(out)
    }
}

/// How the extra space of a line height multiple is shared above and below
/// the text, Flutter's `TextLeadingDistribution`.
///
/// parley places leading as CSS does, evenly, so both values lay out like
/// [`Even`](Self::Even). Flutter's default, `proportional`, puts more of the
/// space above the text when the font's ascent is larger than its descent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextLeadingDistribution {
    /// In proportion to the font's ascent and descent. Laid out like
    /// [`Even`](Self::Even) (see the type docs).
    #[default]
    Proportional,
    /// Half above, half below.
    Even,
}

/// Whether a paragraph's line height multiples apply above its first line
/// and below its last, Flutter's `TextHeightBehavior`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextHeightBehavior {
    /// When false, the first line's top is the font's ascent above the
    /// baseline, without the space a [`TextStyle::height`] multiple adds.
    pub apply_height_to_first_ascent: bool,
    /// When false, the last line's bottom is the font's descent below the
    /// baseline, without the space a height multiple adds.
    pub apply_height_to_last_descent: bool,
    /// How the extra space is shared above and below. See
    /// [`TextLeadingDistribution`] for what is supported.
    pub leading_distribution: TextLeadingDistribution,
}

impl Default for TextHeightBehavior {
    fn default() -> Self {
        Self {
            apply_height_to_first_ascent: true,
            apply_height_to_last_descent: true,
            leading_distribution: TextLeadingDistribution::Proportional,
        }
    }
}

/// What a paragraph's width is measured from, Flutter's `TextWidthBasis`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextWidthBasis {
    /// The width the text would need without soft wrapping (its max
    /// intrinsic width), clamped to the available width, so a wrapped
    /// paragraph takes the whole width.
    #[default]
    Parent,
    /// The widest laid out line, so a wrapped paragraph is only as wide as
    /// its longest line. Good for chat bubbles.
    LongestLine,
}

/// A minimum height for every line of a paragraph, Flutter's `StrutStyle`.
///
/// The strut is an invisible piece of text in this style at the start of
/// every line: each line is at least as tall as the strut, above and below
/// the baseline. With [`force_strut_height`](Self::force_strut_height) every
/// line is the strut's height whatever its text.
///
/// Unset fields take the paragraph's root text style, and in the end the
/// defaults of [`TextStyle`]. Font sizes are scaled by the paragraph's text
/// scale factor.
///
/// # How it is laid out
///
/// parley treats the paragraph's root style as a CSS strut (the root inline
/// box is on every line), so the strut becomes that root style: its font,
/// size, weight and style, with a line height of `height * font_size` (or
/// the font's own ascent plus descent when `height` is unset) plus
/// `leading * font_size`, shared evenly above and below. With
/// `force_strut_height` the text's own line heights are set to zero so only
/// the strut counts: a text style much taller than the strut can still poke
/// out by half the difference between its ascent and descent, where
/// Flutter's forced strut ignores the text completely.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrutStyle {
    /// The strut's font family.
    pub font_family: Option<Arc<str>>,
    /// Families tried after [`font_family`](Self::font_family).
    pub font_family_fallback: Option<Vec<Arc<str>>>,
    /// The strut's font size in logical pixels.
    pub font_size: Option<f64>,
    /// The strut's height as a multiple of its font size. Unset: the
    /// font's ascent plus descent.
    pub height: Option<f64>,
    /// How the strut's extra height is shared. See
    /// [`TextLeadingDistribution`].
    pub leading_distribution: Option<TextLeadingDistribution>,
    /// Extra space as a multiple of the font size, half above and half
    /// below. Negative values count as zero.
    pub leading: Option<f64>,
    /// The strut's font weight.
    pub font_weight: Option<FontWeight>,
    /// The strut's font style.
    pub font_style: Option<FontStyle>,
    /// Whether every line is exactly the strut's height.
    pub force_strut_height: bool,
}

impl StrutStyle {
    /// A strut with nothing set: the root text style's font at its own
    /// height.
    pub fn new() -> Self {
        Self::default()
    }

    /// A strut taking its font, size, weight, style and height from `style`,
    /// Flutter's `StrutStyle.fromTextStyle`.
    pub fn from_text_style(style: &TextStyle) -> Self {
        Self {
            font_family: style.font_family.clone(),
            font_family_fallback: style.font_family_fallback.clone(),
            font_size: style.font_size,
            height: style.height,
            leading_distribution: None,
            leading: None,
            font_weight: style.font_weight,
            font_style: style.font_style,
            force_strut_height: false,
        }
    }

    /// Returns a copy with a different font family.
    pub fn with_font_family(mut self, family: impl Into<Arc<str>>) -> Self {
        self.font_family = Some(family.into());
        self
    }

    /// Returns a copy with a different font size.
    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = Some(size);
        self
    }

    /// Returns a copy with a different height multiple.
    pub fn with_height(mut self, height: f64) -> Self {
        self.height = Some(height);
        self
    }

    /// Returns a copy with extra leading, a multiple of the font size.
    pub fn with_leading(mut self, leading: f64) -> Self {
        self.leading = Some(leading);
        self
    }

    /// Returns a copy with a different font weight.
    pub fn with_font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = Some(weight);
        self
    }

    /// Returns a copy with a different font style.
    pub fn with_font_style(mut self, style: FontStyle) -> Self {
        self.font_style = Some(style);
        self
    }

    /// Returns a copy that forces every line to the strut's height.
    pub fn with_force_strut_height(mut self, force: bool) -> Self {
        self.force_strut_height = force;
        self
    }
}

/// The arguments of [`TextStyle::apply`], Flutter's named parameters of
/// `TextStyle.apply`, with Flutter's defaults (factors 1, deltas 0, nothing
/// replaced).
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyleApply {
    /// Replaces the color.
    pub color: Option<Color>,
    /// Replaces the background color.
    pub background_color: Option<Color>,
    /// Replaces the decorations.
    pub decoration: Option<TextDecoration>,
    /// Replaces the decoration color.
    pub decoration_color: Option<Color>,
    /// Replaces the decoration style.
    pub decoration_style: Option<TextDecorationStyle>,
    /// Multiplies a set decoration thickness.
    pub decoration_thickness_factor: f64,
    /// Is added to a set decoration thickness, after the factor.
    pub decoration_thickness_delta: f64,
    /// Replaces the font family.
    pub font_family: Option<Arc<str>>,
    /// Replaces the font family fallback list.
    pub font_family_fallback: Option<Vec<Arc<str>>>,
    /// Multiplies a set font size.
    pub font_size_factor: f64,
    /// Is added to a set font size, after the factor.
    pub font_size_delta: f64,
    /// Steps a set font weight through [`FontWeight::VALUES`], clamped.
    pub font_weight_delta: i32,
    /// Replaces the font style.
    pub font_style: Option<FontStyle>,
    /// Multiplies a set letter spacing.
    pub letter_spacing_factor: f64,
    /// Is added to a set letter spacing, after the factor.
    pub letter_spacing_delta: f64,
    /// Multiplies a set word spacing.
    pub word_spacing_factor: f64,
    /// Is added to a set word spacing, after the factor.
    pub word_spacing_delta: f64,
    /// Multiplies a set height multiple.
    pub height_factor: f64,
    /// Is added to a set height multiple, after the factor.
    pub height_delta: f64,
    /// Replaces the shadows.
    pub shadows: Option<Vec<Shadow>>,
    /// Replaces the font features.
    pub font_features: Option<Vec<FontFeature>>,
    /// Replaces the font variations.
    pub font_variations: Option<Vec<FontVariation>>,
}

impl Default for TextStyleApply {
    fn default() -> Self {
        Self {
            color: None,
            background_color: None,
            decoration: None,
            decoration_color: None,
            decoration_style: None,
            decoration_thickness_factor: 1.0,
            decoration_thickness_delta: 0.0,
            font_family: None,
            font_family_fallback: None,
            font_size_factor: 1.0,
            font_size_delta: 0.0,
            font_weight_delta: 0,
            font_style: None,
            letter_spacing_factor: 1.0,
            letter_spacing_delta: 0.0,
            word_spacing_factor: 1.0,
            word_spacing_delta: 0.0,
            height_factor: 1.0,
            height_delta: 0.0,
            shadows: None,
            font_features: None,
            font_variations: None,
        }
    }
}

/// `a + (b - a) * t`, Dart's `lerpDouble` with both sides set.
fn lerp_f64(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Dart's `lerpDouble(a ?? b, b ?? a, t)`: a missing side takes the other's
/// value, both missing gives `None`.
fn lerp_opt(a: Option<f64>, b: Option<f64>, t: f64) -> Option<f64> {
    match (a.or(b), b.or(a)) {
        (Some(a), Some(b)) => Some(lerp_f64(a, b, t)),
        _ => None,
    }
}

/// Flutter's `Color.lerp` on nullable colors: a missing side fades the
/// other's alpha.
fn lerp_color(a: Option<Color>, b: Option<Color>, t: f64) -> Option<Color> {
    match (a, b) {
        (None, None) => None,
        (None, Some(b)) => Some(b.scale_alpha_clamped(to_f32(t))),
        (Some(a), None) => Some(a.scale_alpha_clamped(to_f32(1.0 - t))),
        (Some(a), Some(b)) => Some(Color::lerp(a, b, to_f32(t))),
    }
}

/// `a` before `t = 0.5`, `b` from it on.
fn switch<T: Clone>(a: &T, b: &T, t: f64) -> T {
    if t < 0.5 { a.clone() } else { b.clone() }
}

/// The style of a run of text.
///
/// Mirrors Flutter's `TextStyle`. Every field is optional. An unset field
/// inherits from the enclosing [`TextSpan`](crate::TextSpan), and in the end
/// from the defaults: 14 logical pixels, opaque black, normal weight, upright,
/// and the [`FontCollection`](crate::FontCollection)'s default family.
///
/// [`inherit`](Self::inherit) matters to [`merge`](Self::merge) (and so to
/// the base style a paragraph's root span is merged over) and to
/// [`lerp`](Self::lerp). Inside a span tree, unset fields of a child span
/// always come from its parent, as in Flutter's paragraph builder.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// Whether unset fields take the values of the style this one is
    /// merged over. When false, [`merge`](Self::merge) returns this style
    /// as it is, so unset fields fall back to the defaults. True by default.
    pub inherit: bool,
    /// Glyph color.
    pub color: Option<Color>,
    /// Font size in logical pixels per em.
    pub font_size: Option<f64>,
    /// Font family name. Falls back to the collection's default family for
    /// characters the family does not cover or when no such family exists.
    pub font_family: Option<Arc<str>>,
    /// Glyph thickness.
    pub font_weight: Option<FontWeight>,
    /// Upright or italic.
    pub font_style: Option<FontStyle>,
    /// Extra space after each letter, in logical pixels. Can be negative.
    pub letter_spacing: Option<f64>,
    /// Extra space after each word separator, in logical pixels. Can be negative.
    pub word_spacing: Option<f64>,
    /// Line height as a multiple of the font size.
    ///
    /// When unset, the line height comes from the font's ascent, descent and
    /// line gap.
    pub height: Option<f64>,
    /// Lines drawn near the text. Several can be combined.
    pub decoration: Option<TextDecoration>,
    /// Color of the decoration lines. Defaults to the text color.
    pub decoration_color: Option<Color>,
    /// How the decoration lines are drawn. Defaults to
    /// [`TextDecorationStyle::Solid`].
    pub decoration_style: Option<TextDecorationStyle>,
    /// Thickness of the decoration lines as a multiple of the thickness
    /// the font asks for. Defaults to 1.
    pub decoration_thickness: Option<f64>,
    /// Color painted behind the text, over the full height of its line.
    ///
    /// Flutter's `backgroundColor` (or a fill `background` paint).
    pub background_color: Option<Color>,
    /// Shadows painted under the glyphs, in order. Glyphs are not blurred:
    /// see [`Shadow`].
    pub shadows: Option<Vec<Shadow>>,
    /// OpenType features, such as small capitals or tabular figures.
    pub font_features: Option<Vec<FontFeature>>,
    /// Settings for the axes of a variable font, such as the weight axis.
    pub font_variations: Option<Vec<FontVariation>>,
    /// Families tried, in order, after [`font_family`](Self::font_family)
    /// for characters it lacks, before the collection's default family and
    /// its [fallback families](crate::FontCollection::set_fallback_families).
    pub font_family_fallback: Option<Vec<Arc<str>>>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self::new()
    }
}

impl TextStyle {
    /// A style with nothing set, so everything is inherited.
    pub const fn new() -> Self {
        Self {
            inherit: true,
            color: None,
            font_size: None,
            font_family: None,
            font_weight: None,
            font_style: None,
            letter_spacing: None,
            word_spacing: None,
            height: None,
            decoration: None,
            decoration_color: None,
            decoration_style: None,
            decoration_thickness: None,
            background_color: None,
            shadows: None,
            font_features: None,
            font_variations: None,
            font_family_fallback: None,
        }
    }

    /// This style with every field that `other` sets taken from `other`.
    ///
    /// Mirrors Flutter's `TextStyle.merge`: `other` wins where it is set,
    /// and an `other` that does not [`inherit`](Self::inherit) is returned
    /// as it is.
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        if !other.inherit {
            return other.clone();
        }
        self.cascade(other)
    }

    /// `other` over `self` field by field, whatever `other.inherit` says:
    /// how a child span's style inherits from its parent's.
    #[must_use]
    pub(crate) fn cascade(&self, other: &Self) -> Self {
        Self {
            inherit: self.inherit,
            shadows: other.shadows.clone().or_else(|| self.shadows.clone()),
            font_features: other.font_features.clone().or_else(|| self.font_features.clone()),
            font_variations: other
                .font_variations
                .clone()
                .or_else(|| self.font_variations.clone()),
            font_family_fallback: other
                .font_family_fallback
                .clone()
                .or_else(|| self.font_family_fallback.clone()),
            color: other.color.or(self.color),
            font_size: other.font_size.or(self.font_size),
            font_family: other.font_family.clone().or_else(|| self.font_family.clone()),
            font_weight: other.font_weight.or(self.font_weight),
            font_style: other.font_style.or(self.font_style),
            letter_spacing: other.letter_spacing.or(self.letter_spacing),
            word_spacing: other.word_spacing.or(self.word_spacing),
            height: other.height.or(self.height),
            decoration: other.decoration.or(self.decoration),
            decoration_color: other.decoration_color.or(self.decoration_color),
            decoration_style: other.decoration_style.or(self.decoration_style),
            decoration_thickness: other.decoration_thickness.or(self.decoration_thickness),
            background_color: other.background_color.or(self.background_color),
        }
    }

    /// Returns a copy with a different color.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Returns a copy with a different font size.
    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = Some(size);
        self
    }

    /// Returns a copy with a different font family.
    pub fn with_font_family(mut self, family: impl Into<Arc<str>>) -> Self {
        self.font_family = Some(family.into());
        self
    }

    /// Returns a copy with a different font weight.
    pub fn with_font_weight(mut self, weight: FontWeight) -> Self {
        self.font_weight = Some(weight);
        self
    }

    /// Returns a copy with a different font style.
    pub fn with_font_style(mut self, style: FontStyle) -> Self {
        self.font_style = Some(style);
        self
    }

    /// Returns a copy with different letter spacing.
    pub fn with_letter_spacing(mut self, spacing: f64) -> Self {
        self.letter_spacing = Some(spacing);
        self
    }

    /// Returns a copy with different word spacing.
    pub fn with_word_spacing(mut self, spacing: f64) -> Self {
        self.word_spacing = Some(spacing);
        self
    }

    /// Returns a copy with a different line height multiple.
    pub fn with_height(mut self, height: f64) -> Self {
        self.height = Some(height);
        self
    }

    /// Returns a copy with different decorations. Combine several with
    /// [`TextDecoration::combine`] or `|`.
    pub fn with_decoration(mut self, decoration: TextDecoration) -> Self {
        self.decoration = Some(decoration);
        self
    }

    /// Returns a copy with a different decoration color.
    pub fn with_decoration_color(mut self, color: Color) -> Self {
        self.decoration_color = Some(color);
        self
    }

    /// Returns a copy with a different decoration style.
    pub fn with_decoration_style(mut self, style: TextDecorationStyle) -> Self {
        self.decoration_style = Some(style);
        self
    }

    /// Returns a copy with a different decoration thickness multiplier.
    pub fn with_decoration_thickness(mut self, thickness: f64) -> Self {
        self.decoration_thickness = Some(thickness);
        self
    }

    /// Returns a copy with a background color.
    pub fn with_background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }

    /// Returns a copy with `inherit` set. See [`inherit`](Self::inherit).
    pub fn with_inherit(mut self, inherit: bool) -> Self {
        self.inherit = inherit;
        self
    }

    /// Returns a copy with shadows.
    pub fn with_shadows(mut self, shadows: impl Into<Vec<Shadow>>) -> Self {
        self.shadows = Some(shadows.into());
        self
    }

    /// Returns a copy with OpenType features.
    pub fn with_font_features(mut self, features: impl Into<Vec<FontFeature>>) -> Self {
        self.font_features = Some(features.into());
        self
    }

    /// Returns a copy with variable font axis settings.
    pub fn with_font_variations(mut self, variations: impl Into<Vec<FontVariation>>) -> Self {
        self.font_variations = Some(variations.into());
        self
    }

    /// Returns a copy with a family fallback list.
    pub fn with_font_family_fallback<S: Into<Arc<str>>>(mut self, families: impl IntoIterator<Item = S>) -> Self {
        self.font_family_fallback = Some(families.into_iter().map(Into::into).collect());
        self
    }

    /// Interpolates between two styles, Flutter's `TextStyle.lerp`.
    ///
    /// - Numbers (font size, letter and word spacing, height, decoration
    ///   thickness) interpolate, a side that does not set one taking the
    ///   other's value. Colors interpolate, a missing color fading the
    ///   other in or out. The font weight interpolates through
    ///   [`FontWeight::lerp`], rounding to a standard weight. Shadows use
    ///   [`Shadow::lerp_list`] and font variations
    ///   [`FontVariation::lerp_list`].
    /// - Everything else (family, fallback list, style, decoration, its
    ///   style, font features, `inherit`) switches from `a` to `b` at
    ///   `t = 0.5`.
    /// - With `a` missing, the result is `b` with its colors, weight and
    ///   variations faded in and every other field unset before
    ///   `t = 0.5`; with `b` missing, the mirror image. Both missing gives
    ///   `None`.
    ///
    /// Flutter asserts that `a.inherit == b.inherit`. molt does not panic:
    /// `inherit` switches at `t = 0.5` like the other discrete fields, as
    /// Flutter's release builds do. Where Flutter's `b == null` branch
    /// interpolates `Color.lerp(null, a.backgroundColor, t)`, which fades
    /// the background in, molt fades it out like the other colors.
    pub fn lerp(a: Option<&Self>, b: Option<&Self>, t: f64) -> Option<Self> {
        match (a, b) {
            (None, None) => None,
            (None, Some(b)) => Some(Self::lerp_one_sided(b, t, false)),
            (Some(a), None) => Some(Self::lerp_one_sided(a, t, true)),
            (Some(a), Some(b)) => Some(Self {
                inherit: switch(&a.inherit, &b.inherit, t),
                color: lerp_color(a.color, b.color, t),
                font_size: lerp_opt(a.font_size, b.font_size, t),
                font_family: switch(&a.font_family, &b.font_family, t),
                font_weight: FontWeight::lerp(a.font_weight, b.font_weight, t),
                font_style: switch(&a.font_style, &b.font_style, t),
                letter_spacing: lerp_opt(a.letter_spacing, b.letter_spacing, t),
                word_spacing: lerp_opt(a.word_spacing, b.word_spacing, t),
                height: lerp_opt(a.height, b.height, t),
                decoration: switch(&a.decoration, &b.decoration, t),
                decoration_color: lerp_color(a.decoration_color, b.decoration_color, t),
                decoration_style: switch(&a.decoration_style, &b.decoration_style, t),
                decoration_thickness: lerp_opt(a.decoration_thickness, b.decoration_thickness, t),
                background_color: lerp_color(a.background_color, b.background_color, t),
                shadows: Shadow::lerp_list(a.shadows.as_deref(), b.shadows.as_deref(), t),
                font_features: switch(&a.font_features, &b.font_features, t),
                font_variations: FontVariation::lerp_list(
                    a.font_variations.as_deref(),
                    b.font_variations.as_deref(),
                    t,
                ),
                font_family_fallback: switch(&a.font_family_fallback, &b.font_family_fallback, t),
            }),
        }
    }

    /// Flutter's `lerp` with one side missing. `present_is_a` says whether
    /// `s` is `a` (fading out as `t` grows) or `b` (fading in).
    fn lerp_one_sided(s: &Self, t: f64, present_is_a: bool) -> Self {
        // Discrete fields are `s`'s on its own half and unset on the other.
        let keep = if present_is_a { t < 0.5 } else { t >= 0.5 };
        let kept = if keep { s.clone() } else { Self::new() };
        let (color, weight, variations, decoration_color, background) = if present_is_a {
            (
                lerp_color(s.color, None, t),
                FontWeight::lerp(s.font_weight, None, t),
                FontVariation::lerp_list(s.font_variations.as_deref(), None, t),
                lerp_color(s.decoration_color, None, t),
                lerp_color(s.background_color, None, t),
            )
        } else {
            (
                lerp_color(None, s.color, t),
                FontWeight::lerp(None, s.font_weight, t),
                FontVariation::lerp_list(None, s.font_variations.as_deref(), t),
                lerp_color(None, s.decoration_color, t),
                lerp_color(None, s.background_color, t),
            )
        };
        Self {
            inherit: s.inherit,
            color,
            font_weight: weight,
            font_variations: variations,
            decoration_color,
            background_color: background,
            ..kept
        }
    }

    /// This style with sizes scaled and shifted and some fields replaced,
    /// Flutter's `TextStyle.apply`.
    ///
    /// Each factor and delta only changes a field this style sets, as
    /// `value * factor + delta` (`font_weight_delta` steps through the
    /// standard weights). Fields `changes` sets replace this style's.
    /// Flutter asserts when a factor or delta is given for an unset field;
    /// molt leaves the field unset.
    #[must_use]
    pub fn apply(&self, changes: &TextStyleApply) -> Self {
        let scaled = |value: Option<f64>, factor: f64, delta: f64| value.map(|v| v * factor + delta);
        Self {
            inherit: self.inherit,
            color: changes.color.or(self.color),
            background_color: changes.background_color.or(self.background_color),
            font_size: scaled(self.font_size, changes.font_size_factor, changes.font_size_delta),
            font_family: changes
                .font_family
                .clone()
                .or_else(|| self.font_family.clone()),
            font_family_fallback: changes
                .font_family_fallback
                .clone()
                .or_else(|| self.font_family_fallback.clone()),
            font_weight: self.font_weight.map(|w| w.shifted(changes.font_weight_delta)),
            font_style: changes.font_style.or(self.font_style),
            letter_spacing: scaled(
                self.letter_spacing,
                changes.letter_spacing_factor,
                changes.letter_spacing_delta,
            ),
            word_spacing: scaled(
                self.word_spacing,
                changes.word_spacing_factor,
                changes.word_spacing_delta,
            ),
            height: scaled(self.height, changes.height_factor, changes.height_delta),
            decoration: changes.decoration.or(self.decoration),
            decoration_color: changes.decoration_color.or(self.decoration_color),
            decoration_style: changes.decoration_style.or(self.decoration_style),
            decoration_thickness: scaled(
                self.decoration_thickness,
                changes.decoration_thickness_factor,
                changes.decoration_thickness_delta,
            ),
            shadows: changes.shadows.clone().or_else(|| self.shadows.clone()),
            font_features: changes
                .font_features
                .clone()
                .or_else(|| self.font_features.clone()),
            font_variations: changes
                .font_variations
                .clone()
                .or_else(|| self.font_variations.clone()),
        }
    }
}

/// A [`TextStyle`] with every field filled in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ResolvedStyle {
    pub(crate) color: Color,
    pub(crate) font_size: f64,
    /// `None` means the collection's default family.
    pub(crate) font_family: Option<Arc<str>>,
    pub(crate) font_weight: FontWeight,
    pub(crate) font_style: FontStyle,
    pub(crate) letter_spacing: f64,
    pub(crate) word_spacing: f64,
    pub(crate) height: Option<f64>,
    pub(crate) decoration: TextDecoration,
    pub(crate) decoration_color: Color,
    pub(crate) decoration_style: TextDecorationStyle,
    pub(crate) decoration_thickness: f64,
    pub(crate) background_color: Option<Color>,
    pub(crate) shadows: Vec<Shadow>,
    pub(crate) font_features: Vec<FontFeature>,
    pub(crate) font_variations: Vec<FontVariation>,
    pub(crate) font_family_fallback: Vec<Arc<str>>,
}

/// Font size used when no style sets one, as in Flutter.
pub(crate) const DEFAULT_FONT_SIZE: f64 = 14.0;

impl ResolvedStyle {
    /// Fills in the defaults, with the font size multiplied by
    /// `text_scale_factor` as Flutter's `TextStyle.getTextStyle` does.
    /// Letter and word spacing are not scaled, as in Flutter.
    pub(crate) fn resolve(style: &TextStyle, text_scale_factor: f64) -> Self {
        let color = style.color.unwrap_or(Color::BLACK);
        Self {
            color,
            font_size: style.font_size.unwrap_or(DEFAULT_FONT_SIZE) * text_scale_factor,
            font_family: style.font_family.clone(),
            font_weight: style.font_weight.unwrap_or_default(),
            font_style: style.font_style.unwrap_or_default(),
            letter_spacing: style.letter_spacing.unwrap_or(0.0),
            word_spacing: style.word_spacing.unwrap_or(0.0),
            height: style.height,
            decoration: style.decoration.unwrap_or_default(),
            decoration_color: style.decoration_color.unwrap_or(color),
            decoration_style: style.decoration_style.unwrap_or_default(),
            decoration_thickness: style.decoration_thickness.unwrap_or(1.0),
            background_color: style.background_color,
            shadows: style.shadows.clone().unwrap_or_default(),
            font_features: style.font_features.clone().unwrap_or_default(),
            font_variations: style.font_variations.clone().unwrap_or_default(),
            font_family_fallback: style.font_family_fallback.clone().unwrap_or_default(),
        }
    }

    /// Whether `self` and `other` shape and break the same way, so that
    /// switching between them only needs a repaint.
    pub(crate) fn same_layout(&self, other: &Self) -> bool {
        self.font_features == other.font_features
            && self.font_variations == other.font_variations
            && self.font_family_fallback == other.font_family_fallback
            && self.font_size == other.font_size
            && self.font_family == other.font_family
            && self.font_weight == other.font_weight
            && self.font_style == other.font_style
            && self.letter_spacing == other.letter_spacing
            && self.word_spacing == other.word_spacing
            && self.height == other.height
    }
}

/// Paragraph-wide layout settings.
///
/// Mirrors the paragraph-level part of Flutter's `ParagraphStyle`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParagraphStyle {
    /// How lines are placed horizontally.
    pub text_align: TextAlign,
    /// The base direction, which also decides what [`TextAlign::Start`] and
    /// [`TextAlign::End`] mean.
    pub text_direction: TextDirection,
    /// The most lines to lay out. Text past the last line is dropped and
    /// [`Paragraph::did_exceed_max_lines`](crate::Paragraph::did_exceed_max_lines)
    /// reports it. `None` means no limit, unless an
    /// [`ellipsis`](Self::ellipsis) is set.
    pub max_lines: Option<usize>,
    /// String shown at the end of the last line when text is cut off, such
    /// as `"\u{2026}"` (an ellipsis character).
    ///
    /// As in Flutter (`SkParagraph`), the last laid out line gets the ellipsis
    /// when more text follows it, because of [`max_lines`](Self::max_lines),
    /// or when the line itself is wider than the layout width (a word too
    /// long to wrap). The line is cut at a grapheme cluster boundary, never
    /// inside a ligature, so that what is left plus the ellipsis fits the
    /// width. Whitespace before the cut is dropped. The ellipsis is shaped
    /// with the style in effect at the cut and placed at the end of the
    /// line, and the shortened line is aligned again.
    ///
    /// With an ellipsis and no `max_lines`, the paragraph is one line long,
    /// as in Flutter.
    ///
    /// When even the ellipsis alone is wider than the layout width, only the
    /// ellipsis is shown, overflowing. Hit testing and caret queries still
    /// see the whole line, and selection boxes skip the cut off text.
    pub ellipsis: Option<String>,
    /// A minimum line height, Flutter's `strutStyle`. See [`StrutStyle`].
    pub strut_style: Option<StrutStyle>,
    /// Whether line height multiples apply above the first line and below
    /// the last, Flutter's `textHeightBehavior`.
    pub text_height_behavior: TextHeightBehavior,
    /// What [`Paragraph::layout_with_min_width`](crate::Paragraph::layout_with_min_width)
    /// sizes the paragraph to, Flutter's `textWidthBasis`.
    pub text_width_basis: TextWidthBasis,
}

impl Default for ParagraphStyle {
    fn default() -> Self {
        Self {
            text_align: TextAlign::default(),
            text_direction: TextDirection::Ltr,
            max_lines: None,
            ellipsis: None,
            strut_style: None,
            text_height_behavior: TextHeightBehavior::default(),
            text_width_basis: TextWidthBasis::default(),
        }
    }
}

impl ParagraphStyle {
    /// The default paragraph style: start-aligned, left to right, no line limit.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a copy with a different alignment.
    pub fn with_text_align(mut self, align: TextAlign) -> Self {
        self.text_align = align;
        self
    }

    /// Returns a copy with a different direction.
    pub fn with_text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = direction;
        self
    }

    /// Returns a copy with a line limit.
    pub fn with_max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = Some(max_lines);
        self
    }

    /// Returns a copy with an ellipsis string. See [`ellipsis`](Self::ellipsis).
    pub fn with_ellipsis(mut self, ellipsis: impl Into<String>) -> Self {
        self.ellipsis = Some(ellipsis.into());
        self
    }

    /// Returns a copy with a strut. See [`StrutStyle`].
    pub fn with_strut_style(mut self, strut: StrutStyle) -> Self {
        self.strut_style = Some(strut);
        self
    }

    /// Returns a copy with a different text height behavior.
    pub fn with_text_height_behavior(mut self, behavior: TextHeightBehavior) -> Self {
        self.text_height_behavior = behavior;
        self
    }

    /// Returns a copy with a different width basis.
    pub fn with_text_width_basis(mut self, basis: TextWidthBasis) -> Self {
        self.text_width_basis = basis;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_takes_other_where_set() {
        let base = TextStyle::new()
            .with_color(Color::RED)
            .with_font_size(10.0)
            .with_font_family("A")
            .with_letter_spacing(1.0);
        let over = TextStyle::new()
            .with_font_size(20.0)
            .with_font_family("B")
            .with_font_weight(FontWeight::BOLD);
        let merged = base.merge(&over);
        assert_eq!(merged.color, Some(Color::RED));
        assert_eq!(merged.font_size, Some(20.0));
        assert_eq!(merged.font_family.as_deref(), Some("B"));
        assert_eq!(merged.font_weight, Some(FontWeight::BOLD));
        assert_eq!(merged.letter_spacing, Some(1.0));
        assert_eq!(merged.height, None);
        assert_eq!(base.merge(&TextStyle::new()), base);
        assert_eq!(TextStyle::new().merge(&base), base);
    }

    #[test]
    fn resolve_defaults() {
        let r = ResolvedStyle::resolve(&TextStyle::new(), 1.0);
        assert_eq!(r.font_size, 14.0);
        assert_eq!(r.color, Color::BLACK);
        assert_eq!(r.font_weight, FontWeight::NORMAL);
        assert_eq!(r.font_style, FontStyle::Normal);
        assert_eq!(r.decoration, TextDecoration::NONE);
        assert_eq!(r.decoration_color, Color::BLACK);
        assert_eq!(r.decoration_style, TextDecorationStyle::Solid);
        assert_eq!(r.decoration_thickness, 1.0);
        assert_eq!(r.background_color, None);
        let blue = ResolvedStyle::resolve(&TextStyle::new().with_color(Color::BLUE), 1.0);
        assert_eq!(blue.decoration_color, Color::BLUE);
        let scaled = ResolvedStyle::resolve(&TextStyle::new().with_letter_spacing(2.0), 1.5);
        assert_eq!(scaled.font_size, 21.0);
        assert_eq!(scaled.letter_spacing, 2.0);
    }

    #[test]
    fn decorations_combine() {
        let both = TextDecoration::combine([TextDecoration::UNDERLINE, TextDecoration::LINE_THROUGH]);
        assert!(both.contains(TextDecoration::UNDERLINE));
        assert!(both.contains(TextDecoration::LINE_THROUGH));
        assert!(!both.contains(TextDecoration::OVERLINE));
        assert!(both.contains(TextDecoration::NONE));
        assert!(!both.is_none());
        assert_eq!(both, TextDecoration::Underline | TextDecoration::LineThrough);
        assert!(TextDecoration::combine([]).is_none());
        assert_eq!(TextDecoration::default(), TextDecoration::None);
        let mut d = TextDecoration::OVERLINE;
        d |= TextDecoration::UNDERLINE;
        assert!(d.contains(TextDecoration::combine([
            TextDecoration::UNDERLINE,
            TextDecoration::OVERLINE
        ])));
        assert!(!TextDecoration::UNDERLINE.contains(both));
    }

    #[test]
    fn merge_new_fields() {
        let base = TextStyle::new()
            .with_decoration_style(TextDecorationStyle::Double)
            .with_background_color(Color::RED);
        let over = TextStyle::new().with_decoration_thickness(2.0);
        let merged = base.merge(&over);
        assert_eq!(merged.decoration_style, Some(TextDecorationStyle::Double));
        assert_eq!(merged.decoration_thickness, Some(2.0));
        assert_eq!(merged.background_color, Some(Color::RED));
    }

    #[test]
    fn font_weight_values() {
        assert_eq!(FontWeight::NORMAL.value(), 400);
        assert_eq!(FontWeight::BOLD, FontWeight::W700);
        assert_eq!(FontWeight::new(0).value(), 1);
        assert_eq!(FontWeight::new(5000).value(), 1000);
        assert!(FontWeight::W100 < FontWeight::W900);
    }
}
