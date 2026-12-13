//! Styled text trees.

use std::ops::Range;

use crate::style::TextStyle;

/// A tree of text with styles.
///
/// Mirrors Flutter's `TextSpan`. A span's own text comes before its
/// children's. Each span's style is merged over its parent's, so unset fields
/// are inherited.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextSpan {
    /// This span's own text, if any.
    pub text: Option<String>,
    /// This span's style, merged over the inherited one.
    pub style: Option<TextStyle>,
    /// Spans that follow this span's own text.
    pub children: Vec<TextSpan>,
}

impl TextSpan {
    /// A span with only text.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            style: None,
            children: Vec::new(),
        }
    }

    /// A span with no text of its own, holding `children`.
    pub fn from_children(children: impl IntoIterator<Item = Self>) -> Self {
        Self::default().with_children(children)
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

    /// All the text in the tree, in order.
    pub fn to_plain_text(&self) -> String {
        let mut out = String::new();
        self.write_plain_text(&mut out);
        out
    }

    fn write_plain_text(&self, out: &mut String) {
        if let Some(text) = &self.text {
            out.push_str(text);
        }
        for child in &self.children {
            child.write_plain_text(out);
        }
    }

    /// Appends the tree's text to `out` and records, for each non-empty
    /// piece, its byte range in `out` and its fully merged style.
    pub(crate) fn flatten(
        &self,
        inherited: &TextStyle,
        out: &mut String,
        pieces: &mut Vec<(Range<usize>, TextStyle)>,
    ) {
        let style = match &self.style {
            Some(own) => inherited.merge(own),
            None => inherited.clone(),
        };
        if let Some(text) = &self.text
            && !text.is_empty()
        {
            let start = out.len();
            out.push_str(text);
            pieces.push((start..out.len(), style.clone()));
        }
        for child in &self.children {
            child.flatten(&style, out, pieces);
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
        let span = TextSpan::text("ab")
            .styled(TextStyle::new().with_color(Color::RED).with_font_size(10.0))
            .with_children([
                TextSpan::text("").styled(TextStyle::new()),
                TextSpan::text("cd").styled(TextStyle::new().with_color(Color::BLUE)),
            ]);
        let mut text = String::new();
        let mut pieces = Vec::new();
        span.flatten(&TextStyle::new(), &mut text, &mut pieces);
        assert_eq!(text, "abcd");
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].0, 0..2);
        assert_eq!(pieces[1].0, 2..4);
        assert_eq!(pieces[1].1.color, Some(Color::BLUE));
        assert_eq!(pieces[1].1.font_size, Some(10.0));
    }
}
