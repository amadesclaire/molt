//! Styled text trees.

use std::ops::Range;

use molt_core::Size;
use molt_render::TextBaseline;

use crate::style::TextStyle;

/// The character a placeholder stands for in the plain text, U+FFFC OBJECT
/// REPLACEMENT CHARACTER, as in Flutter.
pub const PLACEHOLDER_CHAR: char = '\u{FFFC}';

/// How an inline placeholder sits on its line, Flutter's
/// `PlaceholderAlignment`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlaceholderAlignment {
    /// The placeholder's baseline (its
    /// [`baseline_offset`](PlaceholderDimensions::baseline_offset) below its
    /// top) on the text baseline. Without a baseline offset, like
    /// [`AboveBaseline`](Self::AboveBaseline).
    #[default]
    Baseline,
    /// The bottom edge on the text baseline.
    AboveBaseline,
    /// The top edge on the text baseline.
    BelowBaseline,
    /// The top edge at the top of the text (its font's ascent above the
    /// baseline).
    Top,
    /// The bottom edge at the bottom of the text (its font's descent below
    /// the baseline).
    Bottom,
    /// The middle at the middle of the text, halfway between its font's
    /// ascent and descent.
    Middle,
}

/// What a [`TextSpan`] placeholder asks for, Flutter's `PlaceholderSpan`
/// (`WidgetSpan`) without the child: its alignment and, for
/// [`PlaceholderAlignment::Baseline`], which baseline of the child to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlaceholderSpan {
    /// How the placeholder sits on its line.
    pub alignment: PlaceholderAlignment,
    /// The child baseline matched to the text baseline. `None` means
    /// alphabetic.
    pub baseline: Option<TextBaseline>,
}

/// The size of a laid out placeholder, Flutter's `PlaceholderDimensions`.
/// The alignment comes from the placeholder's [`PlaceholderSpan`].
///
/// [`RenderParagraph`](crate::RenderParagraph) fills these in from its
/// children; a [`Paragraph`](crate::Paragraph) used on its own takes them
/// through [`set_placeholder_dimensions`](crate::Paragraph::set_placeholder_dimensions).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceholderDimensions {
    /// The size of the box.
    pub size: Size,
    /// For [`PlaceholderAlignment::Baseline`]: the distance from the top of
    /// the box to its baseline.
    pub baseline_offset: Option<f64>,
}

/// A tree of text with styles.
///
/// Mirrors Flutter's `TextSpan`. A span's own text comes before its
/// children's. Each span's style is merged over its parent's, so unset fields
/// are inherited.
///
/// A span with a [`placeholder`](Self::placeholder) is Flutter's
/// `PlaceholderSpan`: it stands for one inline box (one [`PLACEHOLDER_CHAR`]
/// in the plain text) and its own text and children are ignored.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextSpan {
    /// This span's own text, if any.
    pub text: Option<String>,
    /// This span's style, merged over the inherited one.
    pub style: Option<TextStyle>,
    /// Spans that follow this span's own text.
    pub children: Vec<TextSpan>,
    /// When set, this span is an inline placeholder for a box, sized by
    /// whoever lays the paragraph out.
    pub placeholder: Option<PlaceholderSpan>,
}

/// One placeholder of a flattened span tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FlatPlaceholder {
    /// Byte offset of its [`PLACEHOLDER_CHAR`].
    pub(crate) index: usize,
    pub(crate) span: PlaceholderSpan,
}

/// What [`TextSpan::flatten`] collects.
#[derive(Debug, Default)]
pub(crate) struct FlatSpans {
    pub(crate) text: String,
    /// Each non-empty piece of text and its fully merged style.
    pub(crate) pieces: Vec<(Range<usize>, TextStyle)>,
    pub(crate) placeholders: Vec<FlatPlaceholder>,
}

impl TextSpan {
    /// A span with only text.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// A span with no text of its own, holding `children`.
    pub fn from_children(children: impl IntoIterator<Item = Self>) -> Self {
        Self::default().with_children(children)
    }

    /// An inline placeholder, Flutter's `WidgetSpan` without the widget.
    /// Use [`PlaceholderAlignment::Baseline`] with the child's baseline in
    /// `baseline` (`None`: alphabetic) to line the child up with the text.
    pub fn placeholder(alignment: PlaceholderAlignment, baseline: Option<TextBaseline>) -> Self {
        Self {
            placeholder: Some(PlaceholderSpan { alignment, baseline }),
            ..Self::default()
        }
    }

    /// Returns a copy with `style`.
    pub fn styled(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Returns a copy with `children` appended.
    pub fn with_children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children.extend(children);
        self
    }

    /// All the text in the tree, in order, with a [`PLACEHOLDER_CHAR`] for
    /// each placeholder.
    pub fn to_plain_text(&self) -> String {
        let mut out = String::new();
        self.write_plain_text(&mut out);
        out
    }

    fn write_plain_text(&self, out: &mut String) {
        if self.placeholder.is_some() {
            out.push(PLACEHOLDER_CHAR);
            return;
        }
        if let Some(text) = &self.text {
            out.push_str(text);
        }
        for child in &self.children {
            child.write_plain_text(out);
        }
    }

    /// The placeholders of the tree, in text order.
    pub fn placeholders(&self) -> Vec<PlaceholderSpan> {
        let mut out = Vec::new();
        self.collect_placeholders(&mut out);
        out
    }

    fn collect_placeholders(&self, out: &mut Vec<PlaceholderSpan>) {
        if let Some(placeholder) = self.placeholder {
            out.push(placeholder);
            return;
        }
        for child in &self.children {
            child.collect_placeholders(out);
        }
    }

    /// Appends the tree's text to `flat`, with `style` as this span's own
    /// fully merged style. Children inherit field by field (Flutter's
    /// paragraph builder ignores `inherit`).
    pub(crate) fn flatten(&self, style: &TextStyle, flat: &mut FlatSpans) {
        if let Some(span) = self.placeholder {
            let start = flat.text.len();
            flat.text.push(PLACEHOLDER_CHAR);
            flat.pieces.push((start..flat.text.len(), style.clone()));
            flat.placeholders.push(FlatPlaceholder { index: start, span });
            return;
        }
        if let Some(text) = &self.text
            && !text.is_empty()
        {
            let start = flat.text.len();
            flat.text.push_str(text);
            flat.pieces.push((start..flat.text.len(), style.clone()));
        }
        for child in &self.children {
            let child_style = match &child.style {
                Some(own) => style.cascade(own),
                None => style.clone(),
            };
            child.flatten(&child_style, flat);
        }
    }
}

#[cfg(test)]
mod tests {
    use molt_core::Color;

    use super::*;

    #[test]
    fn plain_text_is_preorder() {
        let span = TextSpan::text("a").with_children([
            TextSpan::text("b").with_children([TextSpan::text("c")]),
            TextSpan::from_children([TextSpan::text("d")]),
        ]);
        assert_eq!(span.to_plain_text(), "abcd");
    }

    #[test]
    fn flatten_merges_styles() {
        let root = TextStyle::new().with_color(Color::RED).with_font_size(10.0);
        let span = TextSpan::text("ab").styled(root.clone()).with_children([
            TextSpan::text("").styled(TextStyle::new()),
            TextSpan::text("cd").styled(TextStyle::new().with_color(Color::BLUE)),
        ]);
        let mut flat = FlatSpans::default();
        span.flatten(&root, &mut flat);
        assert_eq!(flat.text, "abcd");
        assert_eq!(flat.pieces.len(), 2);
        assert_eq!(flat.pieces[0].0, 0..2);
        assert_eq!(flat.pieces[1].0, 2..4);
        assert_eq!(flat.pieces[1].1.color, Some(Color::BLUE));
        assert_eq!(flat.pieces[1].1.font_size, Some(10.0));
    }

    #[test]
    fn placeholders_flatten_to_object_replacement_characters() {
        let span = TextSpan::text("a").with_children([
            TextSpan::placeholder(PlaceholderAlignment::Middle, None)
                .with_children([TextSpan::text("ignored")]),
            TextSpan::text("b"),
            TextSpan::placeholder(PlaceholderAlignment::Baseline, Some(TextBaseline::Ideographic)),
        ]);
        assert_eq!(span.to_plain_text(), "a\u{FFFC}b\u{FFFC}");
        assert_eq!(span.placeholders().len(), 2);
        let mut flat = FlatSpans::default();
        span.flatten(&TextStyle::new(), &mut flat);
        assert_eq!(flat.text, "a\u{FFFC}b\u{FFFC}");
        let indices: Vec<usize> = flat.placeholders.iter().map(|p| p.index).collect();
        assert_eq!(indices, vec![1, 5]);
        assert_eq!(
            flat.placeholders[1].span.baseline,
            Some(TextBaseline::Ideographic)
        );
        assert_eq!(flat.pieces.len(), 4);
    }

    #[test]
    fn children_inherit_whatever_inherit_says() {
        let root = TextStyle::new().with_color(Color::RED);
        let span = TextSpan::text("a")
            .styled(root.clone())
            .with_children([TextSpan::text("b").styled(TextStyle::new().with_inherit(false))]);
        let mut flat = FlatSpans::default();
        span.flatten(&root, &mut flat);
        assert_eq!(flat.pieces[1].1.color, Some(Color::RED));
    }
}
