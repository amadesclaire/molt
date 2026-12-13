//! Text and paragraph styles, mirroring Flutter's `painting` text types.

use std::sync::Arc;

use molt_core::Color;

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

/// A line drawn near the text.
///
/// Mirrors Flutter's `TextDecoration`, without combining several decorations
/// in one value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDecoration {
    /// No decoration.
    #[default]
    None,
    /// A line below the text, at the font's underline position.
    Underline,
    /// A line along the top of the text, at the font's ascent.
    Overline,
    /// A line through the middle of the text, at the font's strikeout position.
    LineThrough,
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

/// The base direction of a paragraph.
///
/// Mirrors Flutter's `TextDirection`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// Left to right.
    #[default]
    Ltr,
    /// Right to left.
    Rtl,
}

/// The style of a run of text.
///
/// Mirrors Flutter's `TextStyle`. Every field is optional. An unset field
/// inherits from the enclosing [`TextSpan`](crate::TextSpan), and in the end
/// from the defaults: 14 logical pixels, opaque black, normal weight, upright,
/// and the [`FontCollection`](crate::FontCollection)'s default family.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyle {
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
    /// A line drawn near the text.
    pub decoration: Option<TextDecoration>,
    /// Color of the decoration line. Defaults to the text color.
    pub decoration_color: Option<Color>,
}

impl TextStyle {
    /// A style with nothing set, so everything is inherited.
    pub const fn new() -> Self {
        Self {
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
        }
    }

    /// This style with every field that `other` sets taken from `other`.
    ///
    /// Mirrors Flutter's `TextStyle.merge`: `other` wins where it is set.
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        Self {
            color: other.color.or(self.color),
            font_size: other.font_size.or(self.font_size),
            font_family: other
                .font_family
                .clone()
                .or_else(|| self.font_family.clone()),
            font_weight: other.font_weight.or(self.font_weight),
            font_style: other.font_style.or(self.font_style),
            letter_spacing: other.letter_spacing.or(self.letter_spacing),
            word_spacing: other.word_spacing.or(self.word_spacing),
            height: other.height.or(self.height),
            decoration: other.decoration.or(self.decoration),
            decoration_color: other.decoration_color.or(self.decoration_color),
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

    /// Returns a copy with a different decoration.
    pub fn with_decoration(mut self, decoration: TextDecoration) -> Self {
        self.decoration = Some(decoration);
        self
    }

    /// Returns a copy with a different decoration color.
    pub fn with_decoration_color(mut self, color: Color) -> Self {
        self.decoration_color = Some(color);
        self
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
}

/// Font size used when no style sets one, as in Flutter.
pub(crate) const DEFAULT_FONT_SIZE: f64 = 14.0;

impl ResolvedStyle {
    pub(crate) fn resolve(style: &TextStyle) -> Self {
        let color = style.color.unwrap_or(Color::BLACK);
        Self {
            color,
            font_size: style.font_size.unwrap_or(DEFAULT_FONT_SIZE),
            font_family: style.font_family.clone(),
            font_weight: style.font_weight.unwrap_or_default(),
            font_style: style.font_style.unwrap_or_default(),
            letter_spacing: style.letter_spacing.unwrap_or(0.0),
            word_spacing: style.word_spacing.unwrap_or(0.0),
            height: style.height,
            decoration: style.decoration.unwrap_or_default(),
            decoration_color: style.decoration_color.unwrap_or(color),
        }
    }
}

/// Paragraph-wide layout settings.
///
/// Mirrors the paragraph-level part of Flutter's `ParagraphStyle`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParagraphStyle {
    /// How lines are placed horizontally.
    pub text_align: TextAlign,
    /// The base direction, which also decides what [`TextAlign::Start`] and
    /// [`TextAlign::End`] mean.
    pub text_direction: TextDirection,
    /// The most lines to lay out. Text past the last line is dropped and
    /// [`Paragraph::did_exceed_max_lines`](crate::Paragraph::did_exceed_max_lines)
    /// reports it. `None` means no limit.
    pub max_lines: Option<usize>,
    /// String to show at the end of the last line when text is cut off.
    ///
    /// Stored but not applied yet: the last line is cut at a line break
    /// opportunity, without an ellipsis.
    pub ellipsis: Option<String>,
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
        let r = ResolvedStyle::resolve(&TextStyle::new());
        assert_eq!(r.font_size, 14.0);
        assert_eq!(r.color, Color::BLACK);
        assert_eq!(r.font_weight, FontWeight::NORMAL);
        assert_eq!(r.font_style, FontStyle::Normal);
        assert_eq!(r.decoration, TextDecoration::None);
        assert_eq!(r.decoration_color, Color::BLACK);
        let blue = ResolvedStyle::resolve(&TextStyle::new().with_color(Color::BLUE));
        assert_eq!(blue.decoration_color, Color::BLUE);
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
