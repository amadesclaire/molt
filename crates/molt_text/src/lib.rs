//! Text shaping, line breaking and paragraph layout for molt, on `parley`.
//!
//! - [`TextStyle`], [`TextSpan`]: styled text trees, as in Flutter
//! - [`ParagraphStyle`]: alignment, direction and line limit
//! - [`FontCollection`]: the fonts text is shaped with. Only registered
//!   fonts are used, never the machine's, so layout is deterministic.
//! - [`Paragraph`]: lays text out to a width, reports metrics, maps between
//!   points and text positions, and paints into a [`molt_paint::Canvas`] as
//!   positioned glyph runs.
//!
//! With the default `test-fonts` feature, [`test_fonts`] bundles Noto Sans
//! Regular and Bold and [`FontCollection::with_test_fonts`] registers them.
//!
//! Text offsets are UTF-8 byte offsets into the paragraph's plain text.

mod convert;
mod fonts;
mod paragraph;
mod span;
mod style;
#[cfg(feature = "test-fonts")]
pub mod test_fonts;

pub use fonts::FontCollection;
pub use paragraph::{LineMetrics, Paragraph, PositionedGlyphRun, TextAffinity, TextPosition};
pub use span::TextSpan;
pub use style::{
    FontStyle, FontWeight, ParagraphStyle, TextAlign, TextDecoration, TextDirection, TextStyle,
};

#[cfg(all(test, feature = "test-fonts"))]
mod tests;
