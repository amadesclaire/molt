//! Paragraph layout, metrics, hit testing and painting.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use molt_core::{Color, Offset, Rect, TextDirection};
use molt_paint::{Canvas, Glyph, GlyphRun, Paint, Path};
use parley::fontique::GenericFamily;
use parley::setting::Tag;
use parley::{
    Affinity, Alignment, AlignmentOptions, BaseDirection, BoundingBox, BreakReason, Cluster, Cursor,
    FontFamily, FontFamilyName, InlineBox, Layout, LineHeight, PositionedLayoutItem, Selection,
    StyleProperty, VerticalAlign, YieldData,
};

use crate::convert::{to_f32, to_f64, width_to_f32};
use crate::fonts::FontCollection;
use crate::span::{FlatPlaceholder, FlatSpans, PlaceholderAlignment, PlaceholderDimensions, TextSpan};
use crate::style::{
    FontStyle, ParagraphStyle, ResolvedStyle, StrutStyle, TextAlign, TextDecoration, TextDecorationStyle,
    TextStyle, TextWidthBasis,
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

/// A rectangle around a stretch of laid out text, with the direction of
/// that text, Flutter's `TextBox`. Coordinates are relative to the top left
/// of the paragraph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBox {
    /// The rectangle, as tall as the line.
    pub rect: Rect,
    /// The direction of the text inside.
    pub direction: TextDirection,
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
    /// The byte range of the text the run shows. Empty for an ellipsis.
    pub text_range: Range<usize>,
    /// The line the run is on.
    pub line_index: usize,
    /// Whether the font asked for synthetic bold, which
    /// [`GlyphRun`] cannot express yet, so it is not drawn.
    pub synthetic_embolden: bool,
    /// Whether this run is the ellipsis added to a cut off line.
    pub is_ellipsis: bool,
    /// Index into the paragraph's style table.
    style: usize,
}

/// The font metrics of a run that decoration lines are placed from, in
/// font units scaled to the run's size, measured up from the baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RunMetrics {
    ascent: f64,
    underline_offset: f64,
    underline_size: f64,
    strikethrough_offset: f64,
    strikethrough_size: f64,
}

impl RunMetrics {
    fn new(metrics: &parley::FontMetrics) -> Self {
        Self {
            ascent: to_f64(metrics.ascent),
            underline_offset: to_f64(metrics.underline_offset),
            underline_size: to_f64(metrics.underline_size),
            strikethrough_offset: to_f64(metrics.strikethrough_offset),
            strikethrough_size: to_f64(metrics.strikethrough_size),
        }
    }
}

/// A stretch of one style on one line, whether or not it has glyphs: where
/// its background and decoration lines go.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Segment {
    x0: f64,
    x1: f64,
    baseline: f64,
    line_top: f64,
    line_bottom: f64,
    style: usize,
    metrics: RunMetrics,
}

/// The line that got an ellipsis, with its new extent and where it was cut
/// (see [`EllipsisPlan`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ellipsized {
    line: usize,
    left: f64,
    width: f64,
    rtl: bool,
    edge: f64,
    dx: f64,
}

impl Ellipsized {
    /// Whether a cluster whose pen starts at `start` is still shown. See
    /// [`EllipsisPlan::keeps`].
    fn keeps(&self, start: f64, advance: f64) -> bool {
        if self.rtl {
            start >= self.edge - EPSILON
        } else {
            start + advance <= self.edge + EPSILON
        }
    }
}

/// Slack for comparing positions summed in `f32`.
const EPSILON: f64 = 0.01;

/// The width of the box for a selected hard line break, as a share of its
/// font's ascent plus descent. parley's own selection geometry uses the
/// same share.
const NEWLINE_BOX_RATIO: f64 = 0.25;

/// The text of a span tree with its pieces and their resolved styles.
struct Flattened {
    text: String,
    /// Index 0 is the root style. Index `i + 1` is the style of `pieces[i]`.
    styles: Vec<ResolvedStyle>,
    pieces: Vec<Range<usize>>,
    placeholders: Vec<FlatPlaceholder>,
}

impl Flattened {
    fn new(span: &TextSpan, base_style: &TextStyle, text_scale_factor: f64) -> Self {
        let scale = sanitize_scale(text_scale_factor);
        let root = match &span.style {
            Some(own) => base_style.merge(own),
            None => base_style.clone(),
        };
        let mut flat = FlatSpans::default();
        span.flatten(&root, &mut flat);
        let mut styles = Vec::with_capacity(flat.pieces.len() + 1);
        styles.push(ResolvedStyle::resolve(&root, scale));
        let mut pieces = Vec::with_capacity(flat.pieces.len());
        for (range, piece_style) in flat.pieces {
            styles.push(ResolvedStyle::resolve(&piece_style, scale));
            pieces.push(range);
        }
        Self {
            text: flat.text,
            styles,
            pieces,
            placeholders: flat.placeholders,
        }
    }
}

/// How much of a laid out paragraph a new span and base style invalidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ContentChange {
    /// Same text and styles.
    None,
    /// Only colors, decorations or backgrounds differ.
    Paint,
    /// The text or something that affects shaping differs.
    Layout,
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
    segments: Vec<Segment>,
    ellipsized: Option<Ellipsized>,
    placeholders: Vec<FlatPlaceholder>,
    placeholder_dimensions: Vec<PlaceholderDimensions>,
    /// Laid out placeholder boxes by placeholder index, in paragraph
    /// coordinates. `None` for a placeholder that was cut off.
    placeholder_boxes: Vec<Option<TextBox>>,
    /// Space removed above the first line (and below the last) by the
    /// [`TextHeightBehavior`](crate::TextHeightBehavior), in parley's
    /// coordinates. Every vertical position parley reports is moved up by
    /// `top_trim`.
    top_trim: f64,
    bottom_trim: f64,
    /// The text scale factor in use, for the strut's font size.
    text_scale: f64,
}

impl Paragraph {
    /// A paragraph showing `span`, with `base_style` under the span's own
    /// styles.
    pub fn new(span: &TextSpan, style: &ParagraphStyle, base_style: &TextStyle) -> Self {
        Self::new_scaled(span, style, base_style, 1.0)
    }

    /// Like [`new`](Self::new), with every font size multiplied by
    /// `text_scale_factor`, as Flutter's `textScaleFactor` does. Letter and
    /// word spacing are not scaled. A factor that is not finite and
    /// positive counts as 1.
    pub fn new_scaled(
        span: &TextSpan,
        style: &ParagraphStyle,
        base_style: &TextStyle,
        text_scale_factor: f64,
    ) -> Self {
        let Flattened {
            text,
            styles,
            pieces,
            placeholders,
        } = Flattened::new(span, base_style, text_scale_factor);
        Self {
            text,
            styles,
            pieces,
            placeholder_boxes: vec![None; placeholders.len()],
            placeholders,
            placeholder_dimensions: Vec::new(),
            top_trim: 0.0,
            bottom_trim: 0.0,
            text_scale: sanitize_scale(text_scale_factor),
            style: style.clone(),
            layout: Layout::new(),
            shaped_with: None,
            laid_out_width: None,
            min_intrinsic_width: 0.0,
            max_intrinsic_width: 0.0,
            did_exceed_max_lines: false,
            runs: Vec::new(),
            segments: Vec::new(),
            ellipsized: None,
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
        let width = sanitize_width(max_width);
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
        self.compute_trims();
        self.collect_runs(fonts, width);
        self.laid_out_width = Some(width);
    }

    /// Replaces the sizes of the placeholders, in placeholder order,
    /// Flutter's `TextPainter.setPlaceholderDimensions`. Missing entries
    /// count as empty boxes. A change shapes the text again at the next
    /// [`layout`](Self::layout).
    pub fn set_placeholder_dimensions(&mut self, dimensions: &[PlaceholderDimensions]) {
        if self.placeholder_dimensions != dimensions {
            self.placeholder_dimensions = dimensions.to_vec();
            self.shaped_with = None;
        }
    }

    /// The placeholder sizes last set.
    pub fn placeholder_dimensions(&self) -> &[PlaceholderDimensions] {
        &self.placeholder_dimensions
    }

    /// The number of placeholders in the text.
    pub fn placeholder_count(&self) -> usize {
        self.placeholders.len()
    }

    /// The boxes of the laid out placeholders in placeholder order,
    /// Flutter's `inlinePlaceholderBoxes`. Placeholders cut off by the line
    /// limit or an ellipsis have none, so the list can be shorter than
    /// [`placeholder_count`](Self::placeholder_count).
    pub fn placeholder_boxes(&self) -> Vec<TextBox> {
        self.placeholder_boxes.iter().map_while(|b| *b).collect()
    }

    /// The box of placeholder `index`, or `None` if it was not laid out.
    pub fn placeholder_box(&self, index: usize) -> Option<TextBox> {
        self.placeholder_boxes.get(index).copied().flatten()
    }

    /// Works out how much the [`TextHeightBehavior`](crate::TextHeightBehavior)
    /// removes above the first line and below the last: the part of the
    /// line box outside the font's own ascent and descent.
    fn compute_trims(&mut self) {
        let behavior = self.style.text_height_behavior;
        self.top_trim = 0.0;
        self.bottom_trim = 0.0;
        if !behavior.apply_height_to_first_ascent
            && let Some(line) = self.layout.lines().next()
        {
            let m = line.metrics();
            self.top_trim = to_f64(m.content_block_min_coord) - to_f64(m.block_min_coord);
        }
        if !behavior.apply_height_to_last_descent
            && let Some(line) = self.layout.lines().last()
        {
            let m = line.metrics();
            self.bottom_trim = to_f64(m.block_max_coord) - to_f64(m.content_block_max_coord);
        }
    }

    /// The top and bottom of line `index` in paragraph coordinates, with the
    /// trims applied.
    fn line_extent(&self, index: usize, m: &parley::LineMetrics) -> (f64, f64) {
        let mut top = to_f64(m.block_min_coord) - self.top_trim;
        let mut bottom = to_f64(m.block_max_coord) - self.top_trim;
        if index == 0 {
            top += self.top_trim;
        }
        if index + 1 == self.layout.len() {
            bottom -= self.bottom_trim;
        }
        (top, bottom)
    }

    /// Lays out between a minimum and a maximum width, like Flutter's
    /// `TextPainter.layout(minWidth:, maxWidth:)`.
    ///
    /// Lines are broken at `max_width`. Then, unless the two are equal, the
    /// paragraph is laid out again at the width the text needs, clamped to
    /// `min_width..=max_width`, so that [`width`](Self::width) is that width
    /// and alignment happens inside it. The width the text needs is the
    /// [`max_intrinsic_width`](Self::max_intrinsic_width), as in Flutter, or,
    /// when lines were cut off, the widest visible line (laying out at the
    /// max intrinsic width would break the cut off text differently).
    ///
    /// A `min_width` above `max_width` counts as `max_width`.
    pub fn layout_with_min_width(&mut self, fonts: &mut FontCollection, min_width: f64, max_width: f64) {
        let max_width = sanitize_width(max_width);
        let min_width = sanitize_width(min_width).min(max_width);
        self.layout(fonts, max_width);
        if min_width == max_width {
            return;
        }
        let content = if self.style.text_width_basis == TextWidthBasis::LongestLine {
            self.longest_line()
        } else if self.did_exceed_max_lines || self.ellipsized.is_some() {
            self.longest_line().max(to_f64(self.layout.width()))
        } else {
            self.max_intrinsic_width
        };
        let target = content.clamp(min_width, max_width);
        if target == self.width() {
            return;
        }
        let lines = self.line_count();
        let exceeded = self.did_exceed_max_lines;
        self.layout(fonts, target);
        // Guard against `f32` rounding making the text wrap at its own width.
        if self.line_count() != lines || self.did_exceed_max_lines != exceeded {
            self.layout(fonts, max_width);
        }
    }

    /// Whether the paragraph was shaped with `fonts` as they are now, so its
    /// intrinsic widths are current.
    pub(crate) fn is_shaped_with(&self, fonts: &FontCollection) -> bool {
        self.shaped_with == Some(fonts.version())
    }

    /// How much switching to `span` over `base_style` would invalidate.
    pub(crate) fn content_change(
        &self,
        span: &TextSpan,
        base_style: &TextStyle,
        text_scale_factor: f64,
    ) -> ContentChange {
        let new = Flattened::new(span, base_style, text_scale_factor);
        if new.text != self.text
            || new.pieces != self.pieces
            || new.placeholders != self.placeholders
            || new.styles.len() != self.styles.len()
        {
            return ContentChange::Layout;
        }
        let mut change = ContentChange::None;
        for (a, b) in new.styles.iter().zip(&self.styles) {
            if !a.same_layout(b) {
                return ContentChange::Layout;
            }
            if a != b {
                change = ContentChange::Paint;
            }
        }
        change
    }

    /// Takes the paint-only styles (colors, decorations, backgrounds) of
    /// `span` over `base_style` without laying out again. Returns false,
    /// changing nothing, if the change needs a new layout.
    pub(crate) fn restyle(
        &mut self,
        span: &TextSpan,
        base_style: &TextStyle,
        text_scale_factor: f64,
    ) -> bool {
        if self.content_change(span, base_style, text_scale_factor) == ContentChange::Layout {
            return false;
        }
        self.styles = Flattened::new(span, base_style, text_scale_factor).styles;
        for run in &mut self.runs {
            run.color = style_at(&self.styles, run.style).color;
        }
        true
    }

    /// The line limit in effect: [`ParagraphStyle::max_lines`], or one line
    /// when only an ellipsis is set, as in `SkParagraph`.
    fn effective_max_lines(&self) -> Option<usize> {
        self.style
            .max_lines
            .or_else(|| self.style.ellipsis.as_ref().map(|_| 1))
            .map(|lines| lines.max(1))
    }

    /// Shapes the text with `fonts`, replacing the parley layout.
    fn shape(&mut self, fonts: &mut FontCollection) {
        let default_family = fonts.default_family().map(str::to_owned);
        let fallbacks = fonts.fallback_families().to_vec();
        let chain = FamilyChain {
            default_family: default_family.as_deref(),
            fallbacks: &fallbacks,
        };
        let direction = base_direction(self.style.text_direction);
        let strut = self
            .style
            .strut_style
            .as_ref()
            .map(|strut| resolve_strut(fonts, strut, &self.styles[0], self.text_scale, chain));
        let force_strut = strut.as_ref().is_some_and(|s| s.force);
        let boxes = self.inline_boxes(fonts, chain);
        let mut builder = fonts
            .layout_cx
            .ranged_builder(&mut fonts.font_cx, &self.text, 1.0, false);
        builder.set_base_direction(direction);
        // The root style is parley's strut: its span box is on every line.
        let (root_style, root_line_height) = match &strut {
            Some(strut) => (&strut.style, Some(strut.line_height)),
            None => (&self.styles[0], None),
        };
        let root_families = family_list(root_style, chain);
        let root_settings = FontSettings::new(root_style);
        for property in properties(root_style, &root_families, &root_settings, 0, root_line_height) {
            builder.push_default(property);
        }
        for (index, range) in self.pieces.iter().enumerate() {
            let style = &self.styles[index + 1];
            let families = family_list(style, chain);
            let settings = FontSettings::new(style);
            let brush = u32::try_from(index + 1).unwrap_or(0);
            // A forced strut: the text's own line boxes shrink to nothing,
            // so only the strut sizes the line.
            let line_height = force_strut.then_some(LineHeight::Absolute(0.0));
            for property in properties(style, &families, &settings, brush, line_height) {
                builder.push(property, range.clone());
            }
        }
        for inline_box in boxes {
            builder.push_inline_box(inline_box);
        }
        builder.build_into(&mut self.layout, &self.text);
        let widths = self.layout.calculate_content_widths();
        self.min_intrinsic_width = to_f64(widths.min);
        self.max_intrinsic_width = to_f64(widths.max);
    }

    /// The parley inline boxes of the placeholders, sized from
    /// [`placeholder_dimensions`](Self::set_placeholder_dimensions) (zero
    /// when missing). Every alignment becomes a baseline offset: Flutter
    /// aligns top, bottom and middle placeholders with the font metrics of
    /// the text, here those of the placeholder's own style.
    fn inline_boxes(&self, fonts: &mut FontCollection, chain: FamilyChain<'_>) -> Vec<InlineBox> {
        let mut boxes = Vec::with_capacity(self.placeholders.len());
        for (i, placeholder) in self.placeholders.iter().enumerate() {
            let dims = self.placeholder_dimensions.get(i).copied().unwrap_or_default();
            let width = sanitize_width(dims.size.width).min(f64::from(f32::MAX));
            let height = sanitize_width(dims.size.height).min(f64::from(f32::MAX));
            let font_extents = |fonts: &mut FontCollection| {
                let style_index = self
                    .pieces
                    .iter()
                    .position(|r| r.start == placeholder.index)
                    .map_or(0, |i| i + 1);
                font_extents(fonts, style_at(&self.styles, style_index), chain)
            };
            let baseline = match placeholder.span.alignment {
                PlaceholderAlignment::Baseline => dims.baseline_offset.filter(|b| b.is_finite()),
                PlaceholderAlignment::AboveBaseline => None,
                PlaceholderAlignment::BelowBaseline => Some(0.0),
                PlaceholderAlignment::Top => Some(font_extents(fonts).0),
                PlaceholderAlignment::Bottom => Some(height - font_extents(fonts).1),
                PlaceholderAlignment::Middle => {
                    let (ascent, descent) = font_extents(fonts);
                    Some(height / 2.0 + (ascent - descent) / 2.0)
                }
            };
            boxes.push(InlineBox {
                id: u64::try_from(i).unwrap_or(u64::MAX),
                index: placeholder.index,
                width: to_f32(width),
                height: to_f32(height),
                baseline: baseline.map(to_f32),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        boxes
    }

    /// Breaks and aligns lines at `width`, honoring the line limit.
    fn break_lines(&mut self, width: f64) {
        let advance = width_to_f32(width);
        self.layout.set_alignment(
            parley_alignment(self.style.text_align),
            AlignmentOptions::default(),
        );
        self.did_exceed_max_lines = false;
        let Some(max_lines) = self.effective_max_lines() else {
            self.layout.break_all_lines(Some(advance));
            return;
        };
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
    /// segments, cutting the last line and adding the ellipsis if needed.
    fn collect_runs(&mut self, fonts: &mut FontCollection, width: f64) {
        let plan = self.plan_ellipsis(fonts, width);
        let mut runs = Vec::new();
        let mut segments = Vec::new();
        let mut placeholder_boxes = vec![None; self.placeholders.len()];
        let direction = self.style.text_direction;
        for (line_index, line) in self.layout.lines().enumerate() {
            let m = line.metrics();
            let (line_top, line_bottom) = self.line_extent(line_index, m);
            let cut = plan.as_ref().filter(|p| p.line == line_index);
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(glyph_run) => {
                        let place = RunPlace {
                            line_index,
                            line_top,
                            line_bottom,
                            cut,
                        };
                        self.convert_glyph_run(fonts, &glyph_run, &place, &mut runs, &mut segments);
                    }
                    PositionedLayoutItem::InlineBox(b) => {
                        if cut.is_some_and(|c| !c.keeps(b.x, b.width)) {
                            continue;
                        }
                        let dx = cut.map_or(0.0, |c| c.dx);
                        let x = to_f64(b.x) + dx;
                        let y = to_f64(b.y) - self.top_trim;
                        let slot = usize::try_from(b.id)
                            .ok()
                            .and_then(|i| placeholder_boxes.get_mut(i));
                        if let Some(slot) = slot {
                            *slot = Some(TextBox {
                                rect: Rect::from_ltwh(x, y, to_f64(b.width), to_f64(b.height)),
                                direction,
                            });
                        }
                    }
                }
            }
            if let Some(cut) = cut {
                let baseline = to_f64(m.baseline) - self.top_trim;
                let style = style_at(&self.styles, cut.ellipsis.style);
                for piece in &cut.ellipsis.runs {
                    let x = cut.ellipsis_x + piece.offset;
                    segments.push(Segment {
                        x0: x,
                        x1: x + piece.advance,
                        baseline,
                        line_top,
                        line_bottom,
                        style: cut.ellipsis.style,
                        metrics: piece.metrics,
                    });
                    runs.push(PositionedGlyphRun {
                        run: piece.run.clone(),
                        origin: Offset::new(x, baseline),
                        advance: piece.advance,
                        color: style.color,
                        text_range: cut.cut_byte..cut.cut_byte,
                        line_index,
                        synthetic_embolden: piece.synthetic_embolden,
                        is_ellipsis: true,
                        style: cut.ellipsis.style,
                    });
                }
            }
        }
        self.ellipsized = plan.map(|p| Ellipsized {
            line: p.line,
            left: p.left,
            width: p.width,
            rtl: p.rtl,
            edge: p.edge,
            dx: p.dx,
        });
        self.runs = runs;
        self.segments = segments;
        self.placeholder_boxes = placeholder_boxes;
    }

    /// Converts one parley glyph run to a [`PositionedGlyphRun`] (unless
    /// nothing of it is left) and a [`Segment`], cut for an ellipsis if
    /// `place.cut` says so.
    fn convert_glyph_run(
        &self,
        fonts: &mut FontCollection,
        glyph_run: &parley::GlyphRun<'_, u32>,
        place: &RunPlace<'_>,
        runs: &mut Vec<PositionedGlyphRun>,
        segments: &mut Vec<Segment>,
    ) {
        let RunPlace {
            line_index,
            line_top,
            line_bottom,
            cut,
        } = *place;
        let dx = cut.map_or(0.0, |c| c.dx);
        let run = glyph_run.run();
        let style_index = usize::try_from(glyph_run.style().brush).unwrap_or(0);
        // A shaped run can span several pieces that differ only in
        // color, so narrow its range to this glyph run's piece.
        let mut text_range = run.text_range();
        if let Some(piece) = style_index.checked_sub(1).and_then(|i| self.pieces.get(i)) {
            text_range = text_range.start.max(piece.start)..text_range.end.min(piece.end);
        }
        let baseline = to_f64(glyph_run.baseline()) - self.top_trim;
        let mut x0 = to_f64(glyph_run.offset());
        let mut x1 = x0 + to_f64(glyph_run.advance());

        // Glyphs with their pen position on the line.
        let mut placed = Vec::new();
        let mut pen = glyph_run.offset();
        for g in glyph_run.glyphs() {
            let start = pen;
            pen += g.advance;
            if cut.is_some_and(|c| !c.keeps(start, g.advance)) {
                continue;
            }
            placed.push((start, g));
        }
        if let Some(cut) = cut {
            (x0, x1) = cut.clip(x0, x1);
            text_range = text_range.start..text_range.end.min(cut.cut_byte).max(text_range.start);
            if x1 <= x0 && placed.is_empty() {
                return;
            }
        }

        let metrics = RunMetrics::new(run.font_metrics());
        segments.push(Segment {
            x0: x0 + dx,
            x1: x1 + dx,
            baseline,
            line_top,
            line_bottom,
            style: style_index,
            metrics,
        });
        if placed.is_empty() {
            return;
        }

        let origin_x = to_f32(x0);
        let mut min_x = 0.0_f32;
        let mut max_x = to_f32(x1 - x0);
        let glyphs: Arc<[Glyph]> = placed
            .iter()
            .map(|(start, g)| {
                let x = start + g.x - origin_x;
                min_x = min_x.min(x);
                max_x = max_x.max(x + g.advance);
                Glyph { id: g.id, x, y: g.y }
            })
            .collect();
        let synthesis = run.synthesis();
        let synthetic_skew = synthesis.skew().map(f32::to_radians);
        let style = style_at(&self.styles, style_index);
        runs.push(PositionedGlyphRun {
            run: GlyphRun {
                font: fonts.font_blob(run.font()),
                font_size: run.font_size(),
                glyphs,
                normalized_coords: run.normalized_coords().iter().map(|c| c.to_bits()).collect(),
                synthetic_skew,
                hint: false,
                bounds: run_bounds(min_x, max_x, run.font_metrics(), synthetic_skew),
            },
            origin: Offset::new(x0 + dx, baseline),
            advance: x1 - x0,
            color: style.color,
            text_range,
            line_index,
            synthetic_embolden: synthesis.embolden(),
            is_ellipsis: false,
            style: style_index,
        });
    }

    /// Decides whether the last line gets an ellipsis and, if so, where it
    /// is cut and where everything goes.
    fn plan_ellipsis(&self, fonts: &mut FontCollection, width: f64) -> Option<EllipsisPlan> {
        let ellipsis = self.style.ellipsis.as_deref()?;
        let line_index = self.layout.len().checked_sub(1)?;
        let line = self.layout.get(line_index)?;
        let m = line.metrics();
        let content_width = to_f64(m.advance - m.hanging_advance);
        let overflows = width.is_finite() && content_width > width + EPSILON;
        if !self.did_exceed_max_lines && !overflows {
            return None;
        }
        let line_start = line.text_range().start;
        let line_left = to_f64(m.offset + m.inline_min_coord);
        let clusters = line_clusters(&line, line_left);
        let rtl = self.style.text_direction == TextDirection::Rtl;
        let direction = base_direction(self.style.text_direction);

        // The ellipsis takes the style at the cut, which depends on how wide
        // the ellipsis is. Start from the style at the end of the line and
        // settle in a few rounds.
        let end_cluster = if rtl { clusters.first() } else { clusters.last() };
        let mut style = end_cluster.map_or(0, |c| c.style);
        let mut shaped = shape_ellipsis(fonts, &self.styles, direction, ellipsis, style);
        let mut kept = choose_cut(&clusters, rtl, width, shaped.advance);
        for _ in 0..2 {
            let at_cut = if rtl {
                clusters.get(kept.start)
            } else {
                kept.end.checked_sub(1).and_then(|i| clusters.get(i))
            };
            let cut_style = at_cut.map_or(style, |c| c.style);
            if cut_style == style {
                break;
            }
            style = cut_style;
            shaped = shape_ellipsis(fonts, &self.styles, direction, ellipsis, style);
            kept = choose_cut(&clusters, rtl, width, shaped.advance);
        }

        let kept_width = match (
            clusters.get(kept.start),
            kept.end.checked_sub(1).and_then(|i| clusters.get(i)),
        ) {
            (Some(first), Some(last)) if !kept.is_empty() => last.x1 - first.x0,
            _ => 0.0,
        };
        let new_width = kept_width + shaped.advance;
        let available = if width.is_finite() {
            width
        } else {
            to_f64(self.layout.width()).max(new_width)
        };
        let left = align_offset(self.style.text_align, rtl, available, new_width);
        let line_right = clusters.last().map_or(line_left, |c| c.x1);
        let (edge, dx, ellipsis_x, cut_byte) = if rtl {
            let first = clusters.get(kept.start).filter(|_| !kept.is_empty());
            let edge = first.map_or(line_right, |c| c.x0);
            let cut_byte = first.map_or(line_start, |c| c.end);
            (edge, left + shaped.advance - edge, left, cut_byte)
        } else {
            let last = kept.end.checked_sub(1).and_then(|i| clusters.get(i));
            let edge = last.map_or(line_left, |c| c.x1);
            let cut_byte = last.map_or(line_start, |c| c.end);
            (edge, left - line_left, left + kept_width, cut_byte)
        };
        Some(EllipsisPlan {
            line: line_index,
            rtl,
            edge,
            dx,
            ellipsis_x,
            cut_byte,
            ellipsis: shaped,
            left,
            width: new_width,
        })
    }

    /// The width of the paragraph.
    ///
    /// Following Flutter, this is the `max_width` given to the last
    /// [`layout`](Self::layout), not the width the text needs. When that
    /// width was infinite it is [`longest_line`](Self::longest_line)
    /// instead, so the result is always finite. Use
    /// [`layout_with_min_width`](Self::layout_with_min_width) to lay out at
    /// the width the text needs, as `TextPainter` does.
    pub fn width(&self) -> f64 {
        match self.laid_out_width {
            Some(width) if width.is_finite() => width,
            _ => self.longest_line(),
        }
    }

    /// The total height of the lines, less what the
    /// [`TextHeightBehavior`](crate::TextHeightBehavior) removes above the
    /// first line and below the last.
    pub fn height(&self) -> f64 {
        to_f64(self.layout.height()) - self.top_trim - self.bottom_trim
    }

    /// The width of the widest line, not counting trailing whitespace. A
    /// line cut for an ellipsis counts with its new width.
    pub fn longest_line(&self) -> f64 {
        if self.ellipsized.is_some() {
            return self.line_metrics().iter().map(|l| l.width).fold(0.0, f64::max);
        }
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
        self.layout
            .first_baseline()
            .map_or(0.0, |b| to_f64(b) - self.top_trim)
    }

    /// The distance from the top of the paragraph to the first line's
    /// ideographic baseline.
    ///
    /// Approximated as in Flutter's `SkParagraph`: the alphabetic baseline plus
    /// the first line's descent, which puts it at the bottom of the line.
    pub fn ideographic_baseline(&self) -> f64 {
        self.layout
            .lines()
            .next()
            .map_or(0.0, |line| self.line_extent(0, line.metrics()).1)
    }

    /// The number of lines laid out.
    pub fn line_count(&self) -> usize {
        self.layout.len()
    }

    /// Whether the line limit cut off text: [`ParagraphStyle::max_lines`],
    /// or the single line an ellipsis without `max_lines` allows.
    pub fn did_exceed_max_lines(&self) -> bool {
        self.did_exceed_max_lines
    }

    /// The index of the line that ends in an ellipsis, if any.
    pub fn ellipsized_line(&self) -> Option<usize> {
        self.ellipsized.map(|e| e.line)
    }

    /// Measurements of every line, top to bottom.
    ///
    /// A line cut for an ellipsis reports its new `left` and `width`, the
    /// ellipsis included. Its text indices still cover the whole line.
    pub fn line_metrics(&self) -> Vec<LineMetrics> {
        self.layout
            .lines()
            .enumerate()
            .map(|(line_number, line)| {
                let m = line.metrics();
                let range = line.text_range();
                let (top, bottom) = self.line_extent(line_number, m);
                let baseline = to_f64(m.baseline) - self.top_trim;
                let (left, width) = match self.ellipsized {
                    Some(e) if e.line == line_number => (e.left, e.width),
                    // parley's line advance leaves the justification
                    // out; Flutter reports a justified line's full width.
                    _ if self.style.text_align == TextAlign::Justify => (
                        to_f64(m.offset + m.inline_min_coord),
                        to_f64(line.runs().map(|r| r.advance()).sum::<f32>() - m.hanging_advance),
                    ),
                    _ => (
                        to_f64(m.offset + m.inline_min_coord),
                        to_f64(m.advance - m.hanging_advance),
                    ),
                };
                LineMetrics {
                    line_number,
                    baseline,
                    ascent: baseline - top,
                    descent: bottom - baseline,
                    width,
                    left,
                    top,
                    height: bottom - top,
                    start_index: range.start,
                    end_index: range.end,
                }
            })
            .collect()
    }

    /// The positioned glyph runs, in line order and then visual order. An
    /// ellipsis comes last on its line.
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
        let y = offset.dy + self.top_trim;
        let dx = self.ellipsis_shift(self.line_index_at_y(y));
        let cursor = Cursor::from_point(&self.layout, to_f32(offset.dx - dx), to_f32(y));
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
        let x = b.x0 + self.ellipsis_shift(self.line_index_at_y(f64::midpoint(b.y0, b.y1)));
        let (mut top, mut bottom) = (b.y0 - self.top_trim, b.y1 - self.top_trim);
        if self.top_trim != 0.0 || self.bottom_trim != 0.0 {
            let height = self.height();
            top = top.clamp(0.0, height);
            bottom = bottom.clamp(top, height);
        }
        Rect::from_ltrb(x, top, x, bottom)
    }

    /// How far the ellipsized line's text moved when it was realigned
    /// after the cut, for line `index`; zero on every other line. Carets,
    /// hit tests and boxes on that line follow the glyphs.
    fn ellipsis_shift(&self, index: usize) -> f64 {
        self.ellipsized.filter(|e| e.line == index).map_or(0.0, |e| e.dx)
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
            .map(|(b, _)| bounding_box_to_rect(b).shift(Offset::new(0.0, -self.top_trim)))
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

    /// Like [`boxes_for_range`](Self::boxes_for_range), with the direction
    /// of the text in each box, Flutter's `getBoxesForRange`.
    ///
    /// Boxes follow the visual order of each line. Neighboring clusters of
    /// the same direction share a box, so a range of left-to-right text
    /// gets exactly one box per line it touches, and mixed-direction text
    /// gets one box per directional run. A selected hard line break (also
    /// the only character of an empty line) gets a narrow box at the end of
    /// its line in the paragraph's direction, a quarter of its font's
    /// ascent plus descent wide, joined to the box before it when they
    /// touch; Flutter also shows a small box there, whose exact width
    /// depends on the font's line break glyph. Other zero-width clusters add
    /// no box. On a line cut for an ellipsis, boxes follow the shown text
    /// and the cut off text gets none. Each box is as tall as its line.
    /// Offsets are clamped to the text.
    pub fn text_boxes_for_range(&self, start: usize, end: usize) -> Vec<TextBox> {
        let len = self.text.len();
        let (start, end) = (start.min(len), end.min(len));
        let mut boxes = Vec::new();
        if start >= end {
            return boxes;
        }
        let paragraph_rtl = self.style.text_direction == TextDirection::Rtl;
        for (line_index, line) in self.layout.lines().enumerate() {
            let range = line.text_range();
            if range.end <= start || range.start >= end {
                continue;
            }
            let m = line.metrics();
            // As tall as the line, or as the glyphs where they overflow it
            // (a height below 1).
            let (line_top, line_bottom) = self.line_extent(line_index, m);
            let top = line_top.min(to_f64(m.content_block_min_coord) - self.top_trim);
            let bottom = line_bottom.max(to_f64(m.content_block_max_coord) - self.top_trim);
            let cut = self.ellipsized.filter(|e| e.line == line_index);
            let mut x = to_f64(m.offset + m.inline_min_coord);
            let mut open: Option<(f64, f64, bool)> = None;
            let flush = |open: &mut Option<(f64, f64, bool)>, boxes: &mut Vec<TextBox>| {
                if let Some((x0, x1, rtl)) = open.take() {
                    boxes.push(TextBox {
                        rect: Rect::from_ltrb(x0, top, x1, bottom),
                        direction: if rtl {
                            TextDirection::Rtl
                        } else {
                            TextDirection::Ltr
                        },
                    });
                }
            };
            let explicit_break = line.break_reason() == BreakReason::Explicit;
            for run in line.runs() {
                let rtl = run.is_rtl();
                for cluster in run.visual_clusters() {
                    let advance = to_f64(cluster.advance());
                    let cluster_start = cluster.text_range().start;
                    let inside = cluster_start >= start && cluster_start < end;
                    let shown = cut.is_none_or(|c| c.keeps(x, advance));
                    let dx = cut.map_or(0.0, |c| c.dx);
                    let span = if explicit_break && cluster.is_hard_line_break() {
                        let metrics = cluster.run().font_metrics();
                        let w = (to_f64(metrics.ascent) + to_f64(metrics.descent)) * NEWLINE_BOX_RATIO;
                        if paragraph_rtl {
                            Some((x - w, x, true))
                        } else {
                            Some((x, x + w, false))
                        }
                    } else if advance > 0.0 {
                        Some((x, x + advance, rtl))
                    } else {
                        None
                    };
                    match span {
                        Some((x0, x1, box_rtl)) if inside && shown => {
                            let (x0, x1) = (x0 + dx, x1 + dx);
                            match &mut open {
                                Some((_, open_x1, open_rtl))
                                    if *open_rtl == box_rtl && (x0 - *open_x1).abs() <= EPSILON =>
                                {
                                    *open_x1 = x1;
                                }
                                _ => {
                                    flush(&mut open, &mut boxes);
                                    open = Some((x0, x1, box_rtl));
                                }
                            }
                        }
                        Some(_) => flush(&mut open, &mut boxes),
                        None if !inside => flush(&mut open, &mut boxes),
                        None => {}
                    }
                    x += advance;
                }
            }
            flush(&mut open, &mut boxes);
        }
        boxes
    }

    /// The index of the line the caret for `position` is drawn on, or
    /// `None` before the first layout.
    ///
    /// At a soft line break, an upstream position is on the earlier line
    /// and a downstream one on the later line.
    pub fn line_index_for_position(&self, position: TextPosition) -> Option<usize> {
        if self.layout.is_empty() {
            return None;
        }
        let caret = self.caret_rect(position);
        Some(self.line_index_at_y(f64::midpoint(caret.top, caret.bottom) + self.top_trim))
    }

    /// The index of the line at height `y` in parley's coordinates (before
    /// the trims), clamped to the first and last lines. Zero when there are
    /// no lines.
    fn line_index_at_y(&self, y: f64) -> usize {
        let last = self.layout.len().saturating_sub(1);
        for (index, line) in self.layout.lines().enumerate() {
            if y < to_f64(line.metrics().block_max_coord) {
                return index;
            }
        }
        last
    }

    /// The byte range of the visual line the caret for `position` is on,
    /// Flutter's `getLineBoundary`.
    ///
    /// A line ending in a hard break does not include the `\n`. A soft
    /// wrapped line includes its trailing spaces. Before the first layout,
    /// an empty range at the clamped offset.
    pub fn line_boundary(&self, position: TextPosition) -> Range<usize> {
        let Some(index) = self.line_index_for_position(position) else {
            let offset = crate::editing::clamp_offset(&self.text, position.offset);
            return offset..offset;
        };
        let Some(line) = self.layout.get(index) else {
            let len = self.text.len();
            return len..len;
        };
        let range = line.text_range();
        let mut end = range.end.min(self.text.len());
        if self.text[range.start.min(end)..end].ends_with('\n') {
            end -= 1;
            if self.text[range.start.min(end)..end].ends_with('\r') {
                end -= 1;
            }
        }
        range.start.min(end)..end
    }

    /// The position on the line above the caret for `position`, closest to
    /// the horizontal position `x`, or `None` on the first line.
    ///
    /// Pass the caret's x from where a run of vertical moves started, so
    /// moving across a short line keeps the column, as Flutter's
    /// `VerticalCaretMovementRun` does.
    pub fn position_above(&self, position: TextPosition, x: f64) -> Option<TextPosition> {
        let index = self.line_index_for_position(position)?;
        let target = index.checked_sub(1)?;
        Some(self.position_on_line(target, x))
    }

    /// The position on the line below the caret for `position`, closest to
    /// the horizontal position `x`, or `None` on the last line. See
    /// [`position_above`](Self::position_above).
    pub fn position_below(&self, position: TextPosition, x: f64) -> Option<TextPosition> {
        let index = self.line_index_for_position(position)?;
        let target = index + 1;
        if target >= self.layout.len() {
            return None;
        }
        Some(self.position_on_line(target, x))
    }

    /// The position on line `index` closest to `x`.
    fn position_on_line(&self, index: usize, x: f64) -> TextPosition {
        let y = self.layout.get(index).map_or(0.0, |line| {
            let m = line.metrics();
            f64::midpoint(to_f64(m.block_min_coord), to_f64(m.block_max_coord))
        });
        self.position_for_offset(Offset::new(x, y - self.top_trim))
    }

    fn cursor(&self, position: TextPosition) -> Cursor {
        Cursor::from_byte_index(
            &self.layout,
            crate::editing::clamp_offset(&self.text, position.offset),
            position.affinity.to_parley(),
        )
    }

    fn from_cursor(cursor: Cursor) -> TextPosition {
        TextPosition {
            offset: cursor.index(),
            affinity: TextAffinity::from_parley(cursor.affinity()),
        }
    }

    /// The caret position one grapheme cluster to the right of `position`
    /// on screen, in visual order: in right-to-left text that is the
    /// logically previous cluster. At the end of a line it moves to the
    /// next line. Stays put at the right end of the text.
    pub fn next_visual_position(&self, position: TextPosition) -> TextPosition {
        Self::from_cursor(self.cursor(position).next_visual(&self.layout))
    }

    /// The caret position one grapheme cluster to the left of `position`
    /// on screen. See [`next_visual_position`](Self::next_visual_position).
    pub fn previous_visual_position(&self, position: TextPosition) -> TextPosition {
        Self::from_cursor(self.cursor(position).previous_visual(&self.layout))
    }

    /// The caret position at the next word boundary to the right of
    /// `position` on screen, in visual order.
    pub fn next_visual_word_position(&self, position: TextPosition) -> TextPosition {
        Self::from_cursor(self.cursor(position).next_visual_word(&self.layout))
    }

    /// The caret position at the next word boundary to the left of
    /// `position` on screen, in visual order.
    pub fn previous_visual_word_position(&self, position: TextPosition) -> TextPosition {
        Self::from_cursor(self.cursor(position).previous_visual_word(&self.layout))
    }

    /// The grapheme cluster boundary after `offset` in the text. See
    /// [`next_grapheme_boundary`](crate::next_grapheme_boundary).
    pub fn next_grapheme_boundary(&self, offset: usize) -> usize {
        crate::editing::next_grapheme_boundary(&self.text, offset)
    }

    /// The grapheme cluster boundary before `offset` in the text. See
    /// [`previous_grapheme_boundary`](crate::previous_grapheme_boundary).
    pub fn previous_grapheme_boundary(&self, offset: usize) -> usize {
        crate::editing::previous_grapheme_boundary(&self.text, offset)
    }

    /// Draws the paragraph with its top left at `offset`.
    ///
    /// Records background rectangles first, then a copy of every glyph run
    /// for each of its style's [shadows](crate::TextStyle::shadows) (in the
    /// shadow color, moved by the shadow offset, with the blur as a mask
    /// blur that the vello backend does not apply to glyphs), then one glyph
    /// run per shaped run (the ellipsis included), then the decoration
    /// lines: filled rectangles, or a stroked path for wavy lines.
    ///
    /// Flutter paints each run's shadows just before that run, so a later
    /// run's shadow can cover an earlier run's glyphs; molt paints every
    /// shadow before any glyph, and shadows carry no decorations.
    pub fn paint(&self, canvas: &mut Canvas, offset: Offset) {
        self.paint_backgrounds(canvas, offset);
        for run in &self.runs {
            for shadow in &style_at(&self.styles, run.style).shadows {
                let mut paint = Paint::fill(shadow.color);
                let sigma = shadow.blur_sigma();
                if sigma > 0.0 {
                    paint.mask_blur_sigma = Some(sigma);
                }
                canvas.draw_glyph_run(&run.run, run.origin + offset + shadow.offset, &paint);
            }
        }
        for run in &self.runs {
            let paint = Paint::fill(run.color);
            canvas.draw_glyph_run(&run.run, run.origin + offset, &paint);
        }
        for segment in &self.segments {
            paint_decorations(canvas, style_at(&self.styles, segment.style), segment, offset);
        }
    }

    /// Fills the background of every segment that has one, merging touching
    /// segments of the same color so no seam shows between them.
    fn paint_backgrounds(&self, canvas: &mut Canvas, offset: Offset) {
        let mut pending: Option<(Rect, Color)> = None;
        for segment in &self.segments {
            let Some(color) = style_at(&self.styles, segment.style).background_color else {
                continue;
            };
            let rect = Rect::from_ltrb(segment.x0, segment.line_top, segment.x1, segment.line_bottom);
            if let Some((open, open_color)) = &mut pending
                && *open_color == color
                && open.top == rect.top
                && (open.right - rect.left).abs() <= EPSILON
            {
                open.right = rect.right;
                continue;
            }
            if let Some((open, open_color)) = pending.take() {
                canvas.draw_rect(open.shift(offset), &Paint::fill(open_color));
            }
            pending = Some((rect, color));
        }
        if let Some((open, open_color)) = pending {
            canvas.draw_rect(open.shift(offset), &Paint::fill(open_color));
        }
    }
}

/// Where a glyph run sits: its line and the ellipsis cut on it, if any.
#[derive(Clone, Copy)]
struct RunPlace<'a> {
    line_index: usize,
    line_top: f64,
    line_bottom: f64,
    cut: Option<&'a EllipsisPlan>,
}

/// Where the last line is cut for an ellipsis.
#[derive(Clone, Debug)]
struct EllipsisPlan {
    line: usize,
    rtl: bool,
    /// Left to right: glyphs ending after this are dropped. Right to left:
    /// glyphs starting before it.
    edge: f64,
    /// How far the kept glyphs move to realign the shortened line.
    dx: f64,
    /// Where the ellipsis starts, after realigning.
    ellipsis_x: f64,
    /// Byte offset just past the last kept character.
    cut_byte: usize,
    ellipsis: ShapedEllipsis,
    /// New left edge and width of the line, ellipsis included.
    left: f64,
    width: f64,
}

impl EllipsisPlan {
    /// Whether a glyph whose pen starts at `start` stays.
    fn keeps(&self, start: f32, advance: f32) -> bool {
        if self.rtl {
            to_f64(start) >= self.edge - EPSILON
        } else {
            to_f64(start + advance) <= self.edge + EPSILON
        }
    }

    /// The part of `x0..x1` that stays, before realigning.
    fn clip(&self, x0: f64, x1: f64) -> (f64, f64) {
        if self.rtl {
            (x0.max(self.edge), x1)
        } else {
            (x0, x1.min(self.edge))
        }
    }
}

/// One grapheme cluster of a line, in visual order.
#[derive(Clone, Copy, Debug)]
struct ClusterBox {
    x0: f64,
    x1: f64,
    /// Byte offset just past the cluster.
    end: usize,
    /// Whitespace or a line break, dropped before an ellipsis.
    trimmable: bool,
    /// Continues a ligature started by the logically previous cluster, so
    /// the line cannot be cut just before it.
    continues: bool,
    style: usize,
}

/// The clusters of `line` in visual order, starting at `line_left`.
fn line_clusters(line: &parley::Line<'_, u32>, line_left: f64) -> Vec<ClusterBox> {
    let mut x = line_left;
    let mut clusters = Vec::new();
    for run in line.runs() {
        for cluster in run.visual_clusters() {
            let advance = to_f64(cluster.advance());
            clusters.push(ClusterBox {
                x0: x,
                x1: x + advance,
                end: cluster.text_range().end,
                trimmable: cluster.is_space_or_nbsp() || cluster.is_hard_line_break(),
                continues: cluster.is_ligature_continuation(),
                style: usize::try_from(cluster.style().brush).unwrap_or(0),
            });
            x += advance;
        }
    }
    clusters
}

/// The clusters to keep, as a range of indices into `clusters`: the longest
/// run from the line's start edge (left for LTR, right for RTL) that leaves
/// room for an ellipsis `ellipsis_width` wide within `width`, never ending
/// inside a ligature, with whitespace at the cut dropped.
fn choose_cut(clusters: &[ClusterBox], rtl: bool, width: f64, ellipsis_width: f64) -> Range<usize> {
    let n = clusters.len();
    if rtl {
        let line_right = clusters.last().map_or(0.0, |c| c.x1);
        let mut start = n;
        for i in (0..n).rev() {
            if line_right - clusters[i].x0 + ellipsis_width > width + EPSILON {
                break;
            }
            if i == 0 || !clusters[i - 1].continues {
                start = i;
            }
        }
        while start < n && clusters[start].trimmable {
            start += 1;
        }
        start..n
    } else {
        let line_left = clusters.first().map_or(0.0, |c| c.x0);
        let mut end = 0;
        for i in 0..n {
            if clusters[i].x1 - line_left + ellipsis_width > width + EPSILON {
                break;
            }
            if i + 1 == n || !clusters[i + 1].continues {
                end = i + 1;
            }
        }
        while end > 0 && clusters[end - 1].trimmable {
            end -= 1;
        }
        0..end
    }
}

/// Where a line `width` wide starts in `available` space.
fn align_offset(align: TextAlign, rtl: bool, available: f64, width: f64) -> f64 {
    let free = available - width;
    match (align, rtl) {
        (TextAlign::Left, _) | (TextAlign::Start | TextAlign::Justify, false) | (TextAlign::End, true) => 0.0,
        (TextAlign::Right, _) | (TextAlign::End, false) | (TextAlign::Start | TextAlign::Justify, true) => {
            free
        }
        (TextAlign::Center, _) => free / 2.0,
    }
}

/// An ellipsis string, shaped on its own.
#[derive(Clone, Debug)]
struct ShapedEllipsis {
    runs: Vec<EllipsisRun>,
    advance: f64,
    style: usize,
}

/// One glyph run of a shaped ellipsis. Glyphs are relative to its origin on
/// the baseline, `offset` from the ellipsis start.
#[derive(Clone, Debug)]
struct EllipsisRun {
    run: GlyphRun,
    offset: f64,
    advance: f64,
    metrics: RunMetrics,
    synthetic_embolden: bool,
}

/// Shapes `text` alone with the style at `style_index`.
fn shape_ellipsis(
    fonts: &mut FontCollection,
    styles: &[ResolvedStyle],
    direction: BaseDirection,
    text: &str,
    style_index: usize,
) -> ShapedEllipsis {
    let style = style_at(styles, style_index);
    let default_family = fonts.default_family().map(str::to_owned);
    let fallbacks = fonts.fallback_families().to_vec();
    let chain = FamilyChain {
        default_family: default_family.as_deref(),
        fallbacks: &fallbacks,
    };
    let families = family_list(style, chain);
    let settings = FontSettings::new(style);
    let brush = u32::try_from(style_index).unwrap_or(0);
    let mut layout: Layout<u32> = Layout::new();
    {
        let mut builder = fonts
            .layout_cx
            .ranged_builder(&mut fonts.font_cx, text, 1.0, false);
        builder.set_base_direction(direction);
        for property in properties(style, &families, &settings, brush, None) {
            builder.push_default(property);
        }
        builder.build_into(&mut layout, text);
    }
    layout.break_all_lines(None);
    let mut runs = Vec::new();
    let mut advance = 0.0;
    if let Some(line) = layout.lines().next() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let run = glyph_run.run();
            let origin_x = glyph_run.offset();
            let run_advance = glyph_run.advance();
            let mut min_x = 0.0_f32;
            let mut max_x = run_advance;
            let glyphs: Arc<[Glyph]> = glyph_run
                .positioned_glyphs()
                .map(|g| {
                    let x = g.x - origin_x;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x + g.advance);
                    Glyph {
                        id: g.id,
                        x,
                        y: g.y - glyph_run.baseline(),
                    }
                })
                .collect();
            advance += to_f64(run_advance);
            if glyphs.is_empty() {
                continue;
            }
            let synthesis = run.synthesis();
            let synthetic_skew = synthesis.skew().map(f32::to_radians);
            runs.push(EllipsisRun {
                run: GlyphRun {
                    font: fonts.font_blob(run.font()),
                    font_size: run.font_size(),
                    glyphs,
                    normalized_coords: run.normalized_coords().iter().map(|c| c.to_bits()).collect(),
                    synthetic_skew,
                    hint: false,
                    bounds: run_bounds(min_x, max_x, run.font_metrics(), synthetic_skew),
                },
                offset: to_f64(origin_x),
                advance: to_f64(run_advance),
                metrics: RunMetrics::new(run.font_metrics()),
                synthetic_embolden: synthesis.embolden(),
            });
        }
    }
    ShapedEllipsis {
        runs,
        advance,
        style: style_index,
    }
}

/// The style at `index`, or the root style for an index out of range.
fn style_at(styles: &[ResolvedStyle], index: usize) -> &ResolvedStyle {
    styles.get(index).unwrap_or(&styles[0])
}

/// A text scale factor that is not finite and positive counts as 1.
fn sanitize_scale(factor: f64) -> f64 {
    if factor.is_finite() && factor > 0.0 {
        factor
    } else {
        1.0
    }
}

/// Negative and NaN widths count as zero.
fn sanitize_width(width: f64) -> f64 {
    if width.is_nan() { 0.0 } else { width.max(0.0) }
}

fn base_direction(direction: TextDirection) -> BaseDirection {
    match direction {
        TextDirection::Ltr => BaseDirection::Ltr,
        TextDirection::Rtl => BaseDirection::Rtl,
    }
}

fn parley_alignment(align: TextAlign) -> Alignment {
    match align {
        TextAlign::Left => Alignment::Left,
        TextAlign::Right => Alignment::Right,
        TextAlign::Center => Alignment::Center,
        TextAlign::Justify => Alignment::Justify,
        TextAlign::Start => Alignment::Start,
        TextAlign::End => Alignment::End,
    }
}

/// Records the decoration lines of `style` along `segment`.
fn paint_decorations(canvas: &mut Canvas, style: &ResolvedStyle, segment: &Segment, offset: Offset) {
    if style.decoration.is_none() || segment.x1 <= segment.x0 {
        return;
    }
    let paint = Paint::fill(style.decoration_color);
    for kind in [
        TextDecoration::UNDERLINE,
        TextDecoration::OVERLINE,
        TextDecoration::LINE_THROUGH,
    ] {
        if !style.decoration.contains(kind) {
            continue;
        }
        let Some(line) = decoration_line(kind, style, segment) else {
            continue;
        };
        let x0 = segment.x0 + offset.dx;
        let x1 = segment.x1 + offset.dx;
        let top = line.top + offset.dy;
        let t = line.thickness;
        match style.decoration_style {
            TextDecorationStyle::Solid => canvas.draw_rect(Rect::from_ltrb(x0, top, x1, top + t), &paint),
            TextDecorationStyle::Double => {
                let second = top + line.double_step;
                canvas.draw_rect(Rect::from_ltrb(x0, top, x1, top + t), &paint);
                canvas.draw_rect(Rect::from_ltrb(x0, second, x1, second + t), &paint);
            }
            TextDecorationStyle::Dotted => dashes(canvas, &paint, x0, x1, top, t, t, t),
            TextDecorationStyle::Dashed => dashes(canvas, &paint, x0, x1, top, t, 3.0 * t, 2.0 * t),
            TextDecorationStyle::Wavy => {
                let stroke = Paint::stroke(style.decoration_color, t);
                canvas.draw_path(&wave(x0, x1, top + t / 2.0, t), &stroke);
            }
        }
    }
}

/// Where one decoration line goes, relative to the paragraph.
struct DecorationLine {
    top: f64,
    thickness: f64,
    /// From the first line of a double decoration to the second.
    double_step: f64,
}

/// The line for `kind` over `segment`. Font offsets are measured upward
/// from the baseline; layout y grows downward. A thickness multiplier keeps
/// an underline's top, an overline's bottom and a line-through's center in
/// place.
fn decoration_line(kind: TextDecoration, style: &ResolvedStyle, segment: &Segment) -> Option<DecorationLine> {
    let m = &segment.metrics;
    let baseline = segment.baseline;
    let scale = style.decoration_thickness;
    let (top, base) = if kind == TextDecoration::UNDERLINE {
        (baseline - m.underline_offset, m.underline_size)
    } else if kind == TextDecoration::OVERLINE {
        (baseline - m.ascent, m.underline_size)
    } else {
        (baseline - m.strikethrough_offset, m.strikethrough_size)
    };
    let thickness = base * scale;
    if !(thickness > 0.0 && thickness.is_finite()) {
        return None;
    }
    let (top, double_step) = if kind == TextDecoration::UNDERLINE {
        (top, 2.0 * thickness)
    } else if kind == TextDecoration::OVERLINE {
        (top - (thickness - base), -2.0 * thickness)
    } else {
        (top + (base - thickness) / 2.0, 2.0 * thickness)
    };
    Some(DecorationLine {
        top,
        thickness,
        double_step,
    })
}

/// A row of rectangles `dash` long with `gap` between them, from `x0` to
/// `x1`. Lengths are at least half a pixel, which bounds the count.
#[allow(clippy::too_many_arguments, reason = "plain geometry, all f64")]
fn dashes(
    canvas: &mut Canvas,
    paint: &Paint,
    x0: f64,
    x1: f64,
    top: f64,
    thickness: f64,
    dash: f64,
    gap: f64,
) {
    let dash = dash.max(0.5);
    let gap = gap.max(0.5);
    let mut x = x0;
    while x < x1 {
        let end = (x + dash).min(x1);
        canvas.draw_rect(Rect::from_ltrb(x, top, end, top + thickness), paint);
        x += dash + gap;
    }
}

/// A wave centered on `center_y` from `x0` to `x1`, with crests one
/// `thickness` above and below the center, two thicknesses per half wave.
fn wave(x0: f64, x1: f64, center_y: f64, thickness: f64) -> Path {
    let half = (2.0 * thickness).max(1.0);
    let amplitude = thickness;
    let mut path = Path::new();
    path.move_to(Offset::new(x0, center_y));
    let mut x = x0;
    let mut up = true;
    while x < x1 {
        let end = (x + half).min(x1);
        let peak = if up { -2.0 * amplitude } else { 2.0 * amplitude } * ((end - x) / half);
        path.quad_to(
            Offset::new(x.midpoint(end), center_y + peak),
            Offset::new(end, center_y),
        );
        x = end;
        up = !up;
    }
    path
}

/// The collection-wide part of every family list: the default family and
/// the collection's fallback families.
#[derive(Clone, Copy)]
struct FamilyChain<'a> {
    default_family: Option<&'a str>,
    fallbacks: &'a [String],
}

/// The family fallback list for a style: its own family, its own fallback
/// list, the default family, the collection's fallback families, then
/// generic sans-serif. Each name appears once.
fn family_list<'a>(style: &'a ResolvedStyle, chain: FamilyChain<'a>) -> Vec<FontFamilyName<'a>> {
    let mut names: Vec<&'a str> = Vec::new();
    let mut add = |name: &'a str| {
        if !names.contains(&name) {
            names.push(name);
        }
    };
    if let Some(family) = style.font_family.as_deref() {
        add(family);
    }
    for family in &style.font_family_fallback {
        add(family);
    }
    if let Some(family) = chain.default_family {
        add(family);
    }
    for family in chain.fallbacks {
        add(family);
    }
    let mut families: Vec<FontFamilyName<'a>> = names
        .into_iter()
        .map(|n| FontFamilyName::Named(Cow::Borrowed(n)))
        .collect();
    families.push(FontFamilyName::Generic(GenericFamily::SansSerif));
    families
}

/// A style's OpenType feature and variation settings in parley's types.
struct FontSettings {
    features: Vec<parley::setting::FontFeature>,
    variations: Vec<parley::setting::FontVariation>,
}

impl FontSettings {
    fn new(style: &ResolvedStyle) -> Self {
        Self {
            features: style
                .font_features
                .iter()
                .map(|f| parley::setting::FontFeature::new(Tag::from_bytes(f.tag), f.value))
                .collect(),
            variations: style
                .font_variations
                .iter()
                .map(|v| parley::setting::FontVariation::new(Tag::from_bytes(v.axis), to_f32(v.value)))
                .collect(),
        }
    }
}

/// The parley properties for a style. `line_height` overrides the one the
/// style asks for.
fn properties<'a>(
    style: &ResolvedStyle,
    families: &'a [FontFamilyName<'a>],
    settings: &'a FontSettings,
    brush: u32,
    line_height: Option<LineHeight>,
) -> [StyleProperty<'a, u32>; 10] {
    let line_height = line_height.unwrap_or(match style.height {
        Some(multiple) => LineHeight::FontSizeRelative(to_f32(multiple)),
        None => LineHeight::NORMAL,
    });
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
        StyleProperty::FontFeatures(parley::FontFeatures::List(Cow::Borrowed(&settings.features))),
        StyleProperty::FontVariations(parley::FontVariations::List(Cow::Borrowed(&settings.variations))),
        StyleProperty::Brush(brush),
    ]
}

/// The ascent and descent of the font `style` shapes with, measured on a
/// shaped digit. Without fonts, Noto-like proportions of the font size.
fn font_extents(fonts: &mut FontCollection, style: &ResolvedStyle, chain: FamilyChain<'_>) -> (f64, f64) {
    let families = family_list(style, chain);
    let settings = FontSettings::new(style);
    let mut layout: Layout<u32> = Layout::new();
    {
        let mut builder = fonts
            .layout_cx
            .ranged_builder(&mut fonts.font_cx, "0", 1.0, false);
        for property in properties(style, &families, &settings, 0, None) {
            builder.push_default(property);
        }
        builder.build_into(&mut layout, "0");
    }
    layout.break_all_lines(None);
    let found = layout.lines().next().and_then(|line| {
        line.items().find_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => {
                let m = run.run().font_metrics();
                Some((to_f64(m.ascent), to_f64(m.descent)))
            }
            PositionedLayoutItem::InlineBox(_) => None,
        })
    });
    found.unwrap_or((style.font_size * 0.8, style.font_size * 0.2))
}

/// A strut resolved against the paragraph's root style.
struct ResolvedStrut {
    /// The root style parley lays out with.
    style: ResolvedStyle,
    line_height: LineHeight,
    force: bool,
}

/// Fills the strut's unset fields from `root` and works out its line
/// height: `height * size` (or the font's ascent plus descent) plus
/// `leading * size`. `scale` is the paragraph's text scale factor.
fn resolve_strut(
    fonts: &mut FontCollection,
    strut: &StrutStyle,
    root: &ResolvedStyle,
    scale: f64,
    chain: FamilyChain<'_>,
) -> ResolvedStrut {
    let mut style = root.clone();
    if let Some(family) = &strut.font_family {
        style.font_family = Some(family.clone());
    }
    if let Some(fallback) = &strut.font_family_fallback {
        style.font_family_fallback.clone_from(fallback);
    }
    if let Some(size) = strut.font_size.filter(|s| s.is_finite() && *s > 0.0) {
        style.font_size = size * scale;
    }
    if let Some(weight) = strut.font_weight {
        style.font_weight = weight;
    }
    if let Some(font_style) = strut.font_style {
        style.font_style = font_style;
    }
    let size = style.font_size;
    let content = if let Some(height) = strut.height.filter(|h| h.is_finite() && *h >= 0.0) {
        height * size
    } else {
        let (ascent, descent) = font_extents(fonts, &style, chain);
        ascent + descent
    };
    let leading = strut
        .leading
        .filter(|l| l.is_finite())
        .map_or(0.0, |l| l.max(0.0) * size);
    style.height = None;
    ResolvedStrut {
        style,
        line_height: LineHeight::Absolute(to_f32(content + leading)),
        force: strut.force_strut_height,
    }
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

fn bounding_box_to_rect(b: BoundingBox) -> Rect {
    Rect::from_ltrb(b.x0, b.y0, b.x1, b.y1)
}
