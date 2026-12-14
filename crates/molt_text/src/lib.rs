//! Text shaping, line breaking and paragraph layout for molt, on `parley`.
//!
//! - [`TextStyle`], [`TextSpan`]: styled text trees, as in Flutter, with
//!   shadows, font features and variations, interpolation
//!   ([`TextStyle::lerp`]) and inline placeholders
//!   ([`TextSpan::placeholder`])
//! - [`ParagraphStyle`]: alignment, direction, line limit, strut
//!   ([`StrutStyle`]), [`TextHeightBehavior`] and [`TextWidthBasis`]
//! - [`FontCollection`]: the fonts text is shaped with. Only registered
//!   fonts are used, never the machine's, so layout is deterministic.
//! - [`Paragraph`]: lays text out to a width, reports metrics, maps between
//!   points and text positions, and paints into a [`molt_paint::Canvas`] as
//!   positioned glyph runs.
//! - [`RenderParagraph`]: a [`molt_render::RenderObject`] showing a
//!   [`TextSpan`], Flutter's `RenderParagraph`, with its children laid out
//!   in the text's placeholders. It reads its fonts from the render tree's
//!   [`FontCollection`] service.
//! - Editing: [`TextEditingValue`], [`TextSelection`], [`TextRange`],
//!   [`TextEditingDelta`], input formatters ([`TextInputFormatter`]),
//!   [`UndoHistory`], the operations of [`TextEditor`], and
//!   [`RenderEditable`], Flutter's editable text render object.
//!
//! With the default `test-fonts` feature, [`test_fonts`] bundles Noto Sans
//! Regular and Bold, which [`FontCollection::with_test_fonts`] registers,
//! and Noto Sans Hebrew for right-to-left tests.
//!
//! Text offsets are UTF-8 byte offsets into the paragraph's plain text.

mod convert;
mod editing;
mod editor;
mod fonts;
mod formatter;
mod paragraph;
mod render_editable;
mod render_paragraph;
mod span;
mod style;
#[cfg(feature = "test-fonts")]
pub mod test_fonts;
mod undo;

pub use editing::{
    TextEditingDelta, TextEditingValue, TextRange, TextSelection, clamp_offset, floor_grapheme_boundary,
    grapheme_count, hard_line_end, hard_line_start, is_grapheme_boundary, next_grapheme_boundary,
    next_word_end, nth_grapheme_offset, previous_grapheme_boundary, previous_word_start,
    utf8_to_utf16_offset, utf16_to_utf8_offset, word_segment_at,
};
pub use editor::{EditingLayout, TextEditor};
pub use fonts::FontCollection;
pub use formatter::{
    FilteringTextInputFormatter, LengthLimitingTextInputFormatter, MaxLengthEnforcement, TextInputFormatter,
    format_edit_update,
};
pub use molt_core::TextDirection;
pub use paragraph::{LineMetrics, Paragraph, PositionedGlyphRun, TextAffinity, TextBox, TextPosition};
pub use render_editable::{
    CARET_GAP, DEFAULT_OBSCURING_CHARACTER, DEFAULT_SELECTION_COLOR, EditableConfig, RenderEditable,
    RenderEditableChange, TextSelectionPoint,
};
pub use render_paragraph::{
    ELLIPSIS, ParagraphConfig, ParagraphLayoutOptions, RenderParagraph, RenderParagraphChange, TextOverflow,
};
pub use span::{PLACEHOLDER_CHAR, PlaceholderAlignment, PlaceholderDimensions, PlaceholderSpan, TextSpan};
pub use style::{
    FontFeature, FontStyle, FontVariation, FontWeight, ParagraphStyle, Shadow, StrutStyle, TextAlign,
    TextDecoration, TextDecorationStyle, TextHeightBehavior, TextLeadingDistribution, TextStyle,
    TextStyleApply, TextWidthBasis,
};
pub use undo::{UNDO_THROTTLE, UndoHistory};

#[cfg(test)]
mod editing_tests;
#[cfg(all(test, feature = "test-fonts"))]
mod editor_tests;
#[cfg(all(test, feature = "test-fonts"))]
mod feature_tests;
#[cfg(all(test, feature = "test-fonts"))]
mod render_editable_tests;
#[cfg(all(test, feature = "test-fonts"))]
mod render_tests;
#[cfg(all(test, feature = "test-fonts"))]
mod tests;
