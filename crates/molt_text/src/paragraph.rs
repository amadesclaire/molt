//! Paragraph layout, metrics, hit testing and painting.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use molt_core::{Color, Offset, Rect};
use molt_paint::{Canvas, Glyph, GlyphRun, Paint};
use parley::fontique::GenericFamily;
use parley::{
    Affinity, Alignment, AlignmentOptions, BaseDirection, BoundingBox, Cluster, Cursor, FontFamily,
    FontFamilyName, Layout, LineHeight, PositionedLayoutItem, Selection, StyleProperty, YieldData,
};

use crate::convert::{to_f32, to_f64, width_to_f32};
use crate::fonts::FontCollection;
use crate::span::TextSpan;
use crate::style::{
    FontStyle, ParagraphStyle, ResolvedStyle, TextAlign, TextDecoration, TextDirection, TextStyle,
};

/// Which side of a position the caret belongs to, where that matters.
///
/// Mirrors Flutter's `TextAffinity`. At a soft line break, the end of one
/// line and the start of the next are the same text offset. Upstream means
/// the end of the earlier line, downstream the start of the later one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAffinity {
    /// Attached to the character before the offset.
    Upstream,
    /// Attached to the character after the offset.
    #[default]
    Downstream,
}

impl TextAffinity {
    fn to_parley(self) -> Affinity {
        match self {
            Self::Upstream => Affinity::Upstream,
            Self::Downstream => Affinity::Downstream,
        }
    }

    fn from_parley(affinity: Affinity) -> Self {
        match affinity {
            Affinity::Upstream => Self::Upstream,
            Affinity::Downstream => Self::Downstream,
        }
    }
}

/// A position in a paragraph's text.
///
/// Mirrors Flutter's `TextPosition`, except that `offset` counts UTF-8 bytes
/// into the paragraph's plain text (see [`Paragraph::text`]) rather than
/// UTF-16 code units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextPosition {
    /// Byte offset into the plain text, always on a character boundary.
    pub offset: usize,
    /// Which side of the offset the caret belongs to.
    pub affinity: TextAffinity,
}

impl TextPosition {
    /// A downstream position at `offset`.
    pub const fn new(offset: usize) -> Self {
        Self {
            offset,
            affinity: TextAffinity::Downstream,
        }
    }

    /// An upstream position at `offset`.
    pub const fn upstream(offset: usize) -> Self {
        Self {
            offset,
            affinity: TextAffinity::Upstream,
        }
    }
}

/// Measurements of one laid out line.
///
/// Mirrors Flutter's `LineMetrics`. Coordinates are relative to the top left
/// of the paragraph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    /// Zero-based index of the line.
    pub line_number: usize,
    /// Distance from the top of the paragraph to this line's baseline.
    pub baseline: f64,
    /// Distance from the baseline to the top of the line box.
    pub ascent: f64,
    /// Distance from the baseline to the bottom of the line box.
    pub descent: f64,
    /// Width of the line's content, not counting trailing whitespace.
    pub width: f64,
    /// Left edge of the line's content, after alignment.
    pub left: f64,
    /// Top of the line box.
    pub top: f64,
    /// Height of the line box, `ascent + descent`.
    pub height: f64,
    /// Byte offset of the first character on the line.
    pub start_index: usize,
    /// Byte offset just past the last character on the line, including
    /// trailing whitespace and a line break character.
    pub end_index: usize,
}

/// A shaped run of glyphs with one font and style, placed in the paragraph.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionedGlyphRun {
    /// The glyphs, positioned relative to [`origin`](Self::origin).
    pub run: GlyphRun,
    /// Where the run starts on its baseline, relative to the top left of
    /// the paragraph.
    pub origin: Offset,
    /// Total advance width of the run, letter and word spacing included.
    pub advance: f64,
    /// Glyph color.
    pub color: Color,
    /// The byte range of the text the run shows.
    pub text_range: Range<usize>,
    /// The line the run is on.
    pub line_index: usize,
    /// Whether the font asked for synthetic bold, which
    /// [`GlyphRun`] cannot express yet, so it is not drawn.
    pub synthetic_embolden: bool,
}

/// A decoration line, recorded during layout.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DecorationRect {
    rect: Rect,
    color: Color,
}

/// Styled text laid out into lines.
///
/// Mirrors Flutter's `Paragraph` (and the layout half of `TextPainter`).
/// Build it from a [`TextSpan`], call [`layout`](Self::layout) with a
/// [`FontCollection`] and a width, then read metrics, hit test or
/// [`paint`](Self::paint). Laying out again at a different width only breaks
/// lines again: the text is not reshaped unless the collection changed.
///
/// Before the first layout every metric is zero and there are no lines.
#[derive(Clone, Debug)]
pub struct Paragraph {
    text: String,
    /// Index 0 is the root style. Index `i + 1` is the style of `pieces[i]`.
    /// The parley brush of every run is an index into this table.
    styles: Vec<ResolvedStyle>,
    pieces: Vec<Range<usize>>,
    style: ParagraphStyle,
    layout: Layout<u32>,
    /// Identity and generation of the collection the layout was shaped with.
    shaped_with: Option<(u64, u64)>,
    /// The max width of the last line breaking, `None` before any.
    laid_out_width: Option<f64>,
    min_intrinsic_width: f64,
    max_intrinsic_width: f64,
    did_exceed_max_lines: bool,
    runs: Vec<PositionedGlyphRun>,
    decorations: Vec<DecorationRect>,
}

impl Paragraph {
    /// A paragraph showing `span`, with `base_style` under the span's own
    /// styles.
    pub fn new(span: &TextSpan, style: &ParagraphStyle, base_style: &TextStyle) -> Self {
        let root = match &span.style {
            Some(own) => base_style.merge(own),
            None => base_style.clone(),
        };
        let mut text = String::new();
        let mut flat = Vec::new();
        span.flatten(base_style, &mut text, &mut flat);
        let mut styles = Vec::with_capacity(flat.len() + 1);
        styles.push(ResolvedStyle::resolve(&root));
        let mut pieces = Vec::with_capacity(flat.len());
        for (range, piece_style) in flat {
            styles.push(ResolvedStyle::resolve(&piece_style));
            pieces.push(range);
        }
        Self {
            text,
            styles,
            pieces,
            style: style.clone(),
            layout: Layout::new(),
            shaped_with: None,
            laid_out_width: None,
            min_intrinsic_width: 0.0,
            max_intrinsic_width: 0.0,
            did_exceed_max_lines: false,
            runs: Vec::new(),
            decorations: Vec::new(),
        }
    }

    /// The plain text, which text offsets index into.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The paragraph-wide style.
    pub fn paragraph_style(&self) -> &ParagraphStyle {
        &self.style
    }

    /// Breaks the text into lines no wider than `max_width`.
    ///
    /// An infinite `max_width` means no wrapping: lines only break at `\n`.
    /// Negative and NaN widths are treated as zero. Calling this again with
    /// the same collection and width does nothing.
    pub fn layout(&mut self, fonts: &mut FontCollection, max_width: f64) {
        let width = if max_width.is_nan() {
            0.0
        } else {
            max_width.max(0.0)
        };
        let version = fonts.version();
        if self.shaped_with != Some(version) {
            self.shape(fonts);
            self.shaped_with = Some(version);
            self.laid_out_width = None;
        }
        if self.laid_out_width == Some(width) {
            return;
        }
        self.break_lines(width);
        self.collect_runs(fonts);
        self.laid_out_width = Some(width);
    }

    /// Shapes the text with `fonts`, replacing the parley layout.
    fn shape(&mut self, fonts: &mut FontCollection) {
        let default_family = fonts.default_family().map(str::to_owned);
        let direction = match self.style.text_direction {
            TextDirection::Ltr => BaseDirection::Ltr,
            TextDirection::Rtl => BaseDirection::Rtl,
        };
        let mut builder = fonts
            .layout_cx
            .ranged_builder(&mut fonts.font_cx, &self.text, 1.0, false);
        builder.set_base_direction(direction);
        let root_families = family_list(&self.styles[0], default_family.as_deref());
        for property in properties(&self.styles[0], &root_families, 0) {
            builder.push_default(property);
        }
        for (index, range) in self.pieces.iter().enumerate() {
            let style = &self.styles[index + 1];
            let families = family_list(style, default_family.as_deref());
            let brush = u32::try_from(index + 1).unwrap_or(0);
            for property in properties(style, &families, brush) {
                builder.push(property, range.clone());
            }
        }
        builder.build_into(&mut self.layout, &self.text);
        let widths = self.layout.calculate_content_widths();
        self.min_intrinsic_width = to_f64(widths.min);
        self.max_intrinsic_width = to_f64(widths.max);
    }

    /// Breaks and aligns lines at `width`, honoring `max_lines`.
    fn break_lines(&mut self, width: f64) {
        let advance = width_to_f32(width);
        let alignment = match self.style.text_align {
            TextAlign::Left => Alignment::Left,
            TextAlign::Right => Alignment::Right,
            TextAlign::Center => Alignment::Center,
            TextAlign::Justify => Alignment::Justify,
            TextAlign::Start => Alignment::Start,
            TextAlign::End => Alignment::End,
        };
        self.layout.set_alignment(alignment, AlignmentOptions::default());
        self.did_exceed_max_lines = false;
        let Some(max_lines) = self.style.max_lines else {
            self.layout.break_all_lines(Some(advance));
            return;
        };
        let max_lines = max_lines.max(1);
        let mut breaker = self.layout.break_lines();
        breaker.state_mut().set_layout_max_advance(advance);
        breaker.state_mut().set_line_max_advance(advance);
        let mut lines = 0;
        while let Some(event) = breaker.break_next() {
            if matches!(event, YieldData::LineBreak(_)) {
                lines += 1;
                if lines > max_lines {
                    breaker.revert();
                    self.did_exceed_max_lines = true;
                    break;
                }
            }
        }
        // Dropping the breaker commits the lines and aligns them.
        breaker.finish();
    }

    /// Converts parley's glyph runs into [`PositionedGlyphRun`]s and
    /// decoration rectangles.
    fn collect_runs(&mut self, fonts: &mut FontCollection) {
        let mut runs = Vec::new();
        let mut decorations = Vec::new();
        for (line_index, line) in self.layout.lines().enumerate() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                    continue;
                };
                let run = glyph_run.run();
                let style_index = usize::try_from(glyph_run.style().brush).unwrap_or(0);
                let style = self.styles.get(style_index).unwrap_or(&self.styles[0]);
                // A shaped run can span several pieces that differ only in
                // color, so narrow its range to this glyph run's piece.
                let mut text_range = run.text_range();
                if let Some(piece) = style_index.checked_sub(1).and_then(|i| self.pieces.get(i)) {
                    text_range = text_range.start.max(piece.start)..text_range.end.min(piece.end);
                }
                let origin_x = glyph_run.offset();
                let baseline = glyph_run.baseline();
                let advance = glyph_run.advance();
                let metrics = run.font_metrics();

                let mut min_x = 0.0_f32;
                let mut max_x = advance;
                let glyphs: Arc<[Glyph]> = glyph_run
                    .positioned_glyphs()
                    .map(|g| {
                        let x = g.x - origin_x;
                        min_x = min_x.min(x);
                        max_x = max_x.max(x + g.advance);
                        Glyph {
                            id: g.id,
                            x,
                            y: g.y - baseline,
                        }
                    })
                    .collect();

                let origin = Offset::new(to_f64(origin_x), to_f64(baseline));
                let x0 = origin.dx;
                let x1 = origin.dx + to_f64(advance);
                if let Some(rect) = decoration_rect(style.decoration, metrics, x0, x1, baseline) {
                    decorations.push(DecorationRect {
                        rect,
                        color: style.decoration_color,
                    });
                }
                if glyphs.is_empty() {
                    continue;
                }

                let synthesis = run.synthesis();
                let synthetic_skew = synthesis.skew().map(f32::to_radians);
                let bounds = run_bounds(min_x, max_x, metrics, synthetic_skew);
                runs.push(PositionedGlyphRun {
                    run: GlyphRun {
                        font: fonts.font_blob(run.font()),
                        font_size: run.font_size(),
                        glyphs,
                        normalized_coords: run.normalized_coords().iter().map(|c| c.to_bits()).collect(),
                        synthetic_skew,
                        hint: false,
                        bounds,
                    },
                    origin,
                    advance: to_f64(advance),
                    color: style.color,
                    text_range,
                    line_index,
                    synthetic_embolden: synthesis.embolden(),
                });
            }
        }
        self.runs = runs;
        self.decorations = decorations;
    }

    /// The width of the paragraph.
    ///
    /// Following Flutter, this is the `max_width` given to the last
    /// [`layout`](Self::layout), not the width the text needs. When that
    /// width was infinite it is [`longest_line`](Self::longest_line)
    /// instead, so the result is always finite.
    pub fn width(&self) -> f64 {
        match self.laid_out_width {
            Some(width) if width.is_finite() => width,
            _ => self.longest_line(),
        }
    }

    /// The total height of the lines.
    pub fn height(&self) -> f64 {
        to_f64(self.layout.height())
    }

    /// The width of the widest line, not counting trailing whitespace.
    pub fn longest_line(&self) -> f64 {
        to_f64(self.layout.width())
    }

    /// The narrowest width the text can be laid out at without a word
    /// overflowing: the widest unbreakable piece of text.
    ///
    /// Available after the first [`layout`](Self::layout), whatever its width.
    pub fn min_intrinsic_width(&self) -> f64 {
        self.min_intrinsic_width
    }

    /// The width the text needs to avoid any soft line break.
    ///
    /// Available after the first [`layout`](Self::layout), whatever its width.
    pub fn max_intrinsic_width(&self) -> f64 {
        self.max_intrinsic_width
    }

    /// The distance from the top of the paragraph to the first line's
    /// alphabetic baseline.
    pub fn alphabetic_baseline(&self) -> f64 {
        self.layout.first_baseline().map_or(0.0, to_f64)
    }

    /// The number of lines laid out.
    pub fn line_count(&self) -> usize {
        self.layout.len()
    }

    /// Whether [`ParagraphStyle::max_lines`] cut off text.
    pub fn did_exceed_max_lines(&self) -> bool {
        self.did_exceed_max_lines
    }

    /// Measurements of every line, top to bottom.
    pub fn line_metrics(&self) -> Vec<LineMetrics> {
        self.layout
            .lines()
            .enumerate()
            .map(|(line_number, line)| {
                let m = line.metrics();
                let range = line.text_range();
                let top = to_f64(m.block_min_coord);
                let bottom = to_f64(m.block_max_coord);
                let baseline = to_f64(m.baseline);
                LineMetrics {
                    line_number,
                    baseline,
                    ascent: baseline - top,
                    descent: bottom - baseline,
                    width: to_f64(m.advance - m.hanging_advance),
                    left: to_f64(m.offset + m.inline_min_coord),
                    top,
                    height: bottom - top,
                    start_index: range.start,
                    end_index: range.end,
                }
            })
            .collect()
    }

    /// The positioned glyph runs, in line order and then visual order.
    pub fn glyph_runs(&self) -> &[PositionedGlyphRun] {
        &self.runs
    }

    /// The text position closest to `offset`, relative to the top left of
    /// the paragraph.
    ///
    /// Mirrors Flutter's `getPositionForOffset`. Points above the first line
    /// map to it, points below the last line to the last line, and points
    /// left or right of a line to its start or end.
    pub fn position_for_offset(&self, offset: Offset) -> TextPosition {
        let cursor = Cursor::from_point(&self.layout, to_f32(offset.dx), to_f32(offset.dy));
        TextPosition {
            offset: cursor.index(),
            affinity: TextAffinity::from_parley(cursor.affinity()),
        }
    }

    /// The caret for `position`: a zero-width rectangle as tall as the line.
    pub fn caret_rect(&self, position: TextPosition) -> Rect {
        let cursor = Cursor::from_byte_index(
            &self.layout,
            position.offset.min(self.text.len()),
            position.affinity.to_parley(),
        );
        let b = cursor.geometry(&self.layout, 0.0);
        Rect::from_ltrb(b.x0, b.y0, b.x0, b.y1)
    }

    /// The top left of the caret for `position`.
    ///
    /// Mirrors Flutter's `getOffsetForCaret`.
    pub fn offset_for_caret(&self, position: TextPosition) -> Offset {
        self.caret_rect(position).top_left()
    }

    /// Rectangles covering the text in the byte range `start..end`, for
    /// drawing a selection. At least one per line the range touches.
    ///
    /// Mirrors Flutter's `getBoxesForRange`. Offsets past the end of the
    /// text are clamped.
    pub fn boxes_for_range(&self, start: usize, end: usize) -> Vec<Rect> {
        let len = self.text.len();
        let (start, end) = (start.min(len), end.min(len));
        if start >= end {
            return Vec::new();
        }
        let selection = Selection::new(
            Cursor::from_byte_index(&self.layout, start, Affinity::Downstream),
            Cursor::from_byte_index(&self.layout, end, Affinity::Upstream),
        );
        selection
            .geometry(&self.layout)
            .into_iter()
            .map(|(b, _)| bounding_box_to_rect(b))
            .collect()
    }

    /// The byte range of the word at `position`, or of the run of
    /// whitespace or punctuation there.
    ///
    /// Mirrors Flutter's `getWordBoundary`, using Unicode word boundaries.
    pub fn word_boundary(&self, position: TextPosition) -> Range<usize> {
        let len = self.text.len();
        let Some(mut cluster) = Cluster::from_byte_index(&self.layout, position.offset) else {
            return len..len;
        };
        if !cluster.is_word_boundary()
            && let Some(previous) = cluster.previous_logical_word()
        {
            cluster = previous;
        }
        let start = cluster.text_range().start;
        let end = cluster
            .next_logical_word()
            .map_or(len, |next| next.text_range().start);
        start..end.max(start)
    }

    /// Draws the paragraph with its top left at `offset`.
    ///
    /// Records one glyph run per shaped run, then one filled rectangle per
    /// decoration line.
    pub fn paint(&self, canvas: &mut Canvas, offset: Offset) {
        for run in &self.runs {
            canvas.draw_glyph_run(&run.run, run.origin + offset, &Paint::fill(run.color));
        }
        for decoration in &self.decorations {
            canvas.draw_rect(decoration.rect.shift(offset), &Paint::fill(decoration.color));
        }
    }
}

/// The family fallback list for a style: its own family, then the default
/// family, then generic sans-serif.
fn family_list<'a>(style: &'a ResolvedStyle, default_family: Option<&'a str>) -> Vec<FontFamilyName<'a>> {
    let mut families = Vec::with_capacity(3);
    if let Some(family) = style.font_family.as_deref() {
        families.push(FontFamilyName::Named(Cow::Borrowed(family)));
    }
    if let Some(family) = default_family
        && style.font_family.as_deref() != Some(family)
    {
        families.push(FontFamilyName::Named(Cow::Borrowed(family)));
    }
    families.push(FontFamilyName::Generic(GenericFamily::SansSerif));
    families
}

/// The parley properties for a style.
fn properties<'a>(
    style: &ResolvedStyle,
    families: &'a [FontFamilyName<'a>],
    brush: u32,
) -> [StyleProperty<'a, u32>; 8] {
    let line_height = match style.height {
        Some(multiple) => LineHeight::FontSizeRelative(to_f32(multiple)),
        None => LineHeight::NORMAL,
    };
    let font_style = match style.font_style {
        FontStyle::Normal => parley::FontStyle::Normal,
        FontStyle::Italic => parley::FontStyle::Italic,
    };
    [
        StyleProperty::FontFamily(FontFamily::List(Cow::Borrowed(families))),
        StyleProperty::FontSize(to_f32(style.font_size)),
        StyleProperty::FontWeight(parley::FontWeight::new(f32::from(style.font_weight.value()))),
        StyleProperty::FontStyle(font_style),
        StyleProperty::LetterSpacing(to_f32(style.letter_spacing)),
        StyleProperty::WordSpacing(to_f32(style.word_spacing)),
        StyleProperty::LineHeight(line_height),
        StyleProperty::Brush(brush),
    ]
}

/// The bounds of a run whose pen positions span `min_x..max_x`, relative to
/// the run origin: the font's ascent above the baseline and descent below.
///
/// A synthetic skew of `skew` radians slants each glyph about its origin,
/// moving a point `h` above the baseline `h * tan(skew)` to the right. So the
/// top of the run moves right by `ascent * tan(skew)` and the bottom left by
/// `descent * tan(skew)`, and the bounds widen to keep covering the ink.
fn run_bounds(min_x: f32, max_x: f32, metrics: &parley::FontMetrics, skew: Option<f32>) -> Rect {
    let ascent = to_f64(metrics.ascent);
    let descent = to_f64(metrics.descent);
    let slant = skew.map_or(0.0, |angle| f64::from(angle).tan());
    let top_shift = ascent * slant;
    let bottom_shift = -descent * slant;
    Rect::from_ltrb(
        to_f64(min_x) + top_shift.min(bottom_shift).min(0.0),
        -ascent,
        to_f64(max_x) + top_shift.max(bottom_shift).max(0.0),
        descent,
    )
}

/// The rectangle of a decoration line under, over or through a run that
/// spans `x0..x1` on `baseline`.
fn decoration_rect(
    decoration: TextDecoration,
    metrics: &parley::FontMetrics,
    x0: f64,
    x1: f64,
    baseline: f32,
) -> Option<Rect> {
    // Font offsets are measured upward from the baseline to the top of the
    // line; layout y grows downward.
    let (top, thickness) = match decoration {
        TextDecoration::None => return None,
        TextDecoration::Underline => (baseline - metrics.underline_offset, metrics.underline_size),
        TextDecoration::Overline => (baseline - metrics.ascent, metrics.underline_size),
        TextDecoration::LineThrough => (
            baseline - metrics.strikethrough_offset,
            metrics.strikethrough_size,
        ),
    };
    if x1 <= x0 || thickness <= 0.0 {
        return None;
    }
    let top = to_f64(top);
    Some(Rect::from_ltrb(x0, top, x1, top + to_f64(thickness)))
}

fn bounding_box_to_rect(b: BoundingBox) -> Rect {
    Rect::from_ltrb(b.x0, b.y0, b.x1, b.y1)
}
