//! [`RenderParagraph`]: a [`TextSpan`] in the render tree.

use std::borrow::Cow;
use std::ops::Range;

use molt_core::{BoxConstraints, Offset, Rect, Size, TextDirection};
use molt_render::{
    BaselineCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, RenderTree, TextBaseline,
};

use crate::fonts::FontCollection;
use crate::paragraph::{ContentChange, Paragraph, TextPosition};
use crate::span::TextSpan;
use crate::style::{ParagraphStyle, TextAlign, TextStyle};

/// The string a [`TextOverflow::Ellipsis`] paragraph ends a cut off line with.
pub const ELLIPSIS: &str = "\u{2026}";

/// How text that does not fit its box is shown.
///
/// Mirrors Flutter's `TextOverflow`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextOverflow {
    /// Clip the text to the box.
    #[default]
    Clip,
    /// Fade the overflowing text out.
    ///
    /// Clips like [`Clip`](Self::Clip) for now: the fade needs a gradient
    /// shader mask, which the render tree cannot apply yet.
    Fade,
    /// End the last visible line with an ellipsis (`\u{2026}`), and clip.
    ///
    /// As in Flutter, the text is laid out to the box width even when
    /// [`ParagraphConfig::soft_wrap`] is false, and with no
    /// [`ParagraphConfig::max_lines`] it is one line long. See
    /// [`ParagraphStyle::ellipsis`] for how the line is cut.
    Ellipsis,
    /// Paint the overflowing text outside the box.
    Visible,
}

/// Everything a [`RenderParagraph`] shows and how, the inputs of Flutter's
/// `RenderParagraph` constructor.
#[derive(Clone, Debug, PartialEq)]
pub struct ParagraphConfig {
    /// The text and its styles.
    pub text: TextSpan,
    /// The style under the span's own styles. The widget layer passes the
    /// style resolved from the enclosing `DefaultTextStyle`.
    pub base_style: TextStyle,
    /// How lines are placed horizontally.
    pub text_align: TextAlign,
    /// The base direction, which also decides what [`TextAlign::Start`]
    /// and [`TextAlign::End`] mean.
    pub text_direction: TextDirection,
    /// Whether lines wrap at soft line breaks. When false, lines only break
    /// at `\n`, as if the width were unlimited.
    pub soft_wrap: bool,
    /// How text that does not fit is shown.
    pub overflow: TextOverflow,
    /// The most lines to show. `None` means no limit.
    pub max_lines: Option<usize>,
    /// Multiplier for every font size.
    pub text_scale_factor: f64,
}

impl ParagraphConfig {
    /// `text` with Flutter's defaults: start-aligned, left to right, soft
    /// wrapping, clipped, no line limit, unscaled.
    pub fn new(text: TextSpan) -> Self {
        Self {
            text,
            base_style: TextStyle::new(),
            text_align: TextAlign::Start,
            text_direction: TextDirection::Ltr,
            soft_wrap: true,
            overflow: TextOverflow::Clip,
            max_lines: None,
            text_scale_factor: 1.0,
        }
    }

    /// Returns a copy with a different base style.
    pub fn with_base_style(mut self, style: TextStyle) -> Self {
        self.base_style = style;
        self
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

    /// Returns a copy with soft wrapping on or off.
    pub fn with_soft_wrap(mut self, soft_wrap: bool) -> Self {
        self.soft_wrap = soft_wrap;
        self
    }

    /// Returns a copy with a different overflow mode.
    pub fn with_overflow(mut self, overflow: TextOverflow) -> Self {
        self.overflow = overflow;
        self
    }

    /// Returns a copy with a line limit.
    pub fn with_max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = Some(max_lines);
        self
    }

    /// Returns a copy with a different text scale factor.
    pub fn with_text_scale_factor(mut self, factor: f64) -> Self {
        self.text_scale_factor = factor;
        self
    }

    /// The paragraph style these settings lay out with.
    pub fn paragraph_style(&self) -> ParagraphStyle {
        ParagraphStyle {
            text_align: self.text_align,
            text_direction: self.text_direction,
            max_lines: self.max_lines,
            ellipsis: (self.overflow == TextOverflow::Ellipsis).then(|| ELLIPSIS.to_owned()),
        }
    }

    /// Whether the box width limits the lines, Flutter's `widthMatters`.
    fn width_matters(&self) -> bool {
        self.soft_wrap || self.overflow == TextOverflow::Ellipsis
    }

    fn build_paragraph(&self) -> Paragraph {
        Paragraph::new_scaled(
            &self.text,
            &self.paragraph_style(),
            &self.base_style,
            self.text_scale_factor,
        )
    }
}

/// What a new [`ParagraphConfig`] invalidates, like Flutter's
/// `RenderComparison` for `TextSpan.compareTo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RenderParagraphChange {
    /// Nothing visible changed.
    None,
    /// Only how the text looks changed: colors, decorations, backgrounds,
    /// or the overflow mode between clipping and visible.
    Paint,
    /// The text, a style that changes shaping, or a layout setting changed.
    Layout,
}

/// Shows a [`TextSpan`], like Flutter's `RenderParagraph`. A leaf: children
/// are ignored.
///
/// # Fonts
///
/// Fonts come from the tree's [`FontCollection`] service, which the app
/// shell must insert with
/// [`RenderTree::insert_service`](molt_render::RenderTree::insert_service)
/// before the first layout. Without it the paragraph lays out as an empty
/// box of `constraints.smallest()`, paints nothing, reports no baseline and
/// zero intrinsic sizes, and [`missing_fonts`](Self::missing_fonts) is true.
/// Inserting the service later needs a relayout of the paragraph.
///
/// # Layout
///
/// As in Flutter, lines are broken at `constraints.max_width` (unlimited
/// when [`soft_wrap`](ParagraphConfig::soft_wrap) is off and the overflow is
/// not an ellipsis), the paragraph then takes the width its text needs
/// clamped to the constraints' width range (see
/// [`Paragraph::layout_with_min_width`]), and the size is that width and the
/// text height, constrained. Text taller or wider than the size, or cut off
/// by the line limit, is overflow: [`did_overflow_width`](Self::did_overflow_width)
/// and [`did_overflow_height`](Self::did_overflow_height).
///
/// # Paint and hit testing
///
/// Overflowing text is clipped to the box unless the overflow mode is
/// [`TextOverflow::Visible`]. The whole box is hit, as in Flutter's
/// `hitTestSelf`.
///
/// # Updating
///
/// Use [`update_in`](Self::update_in) (or [`compare`](Self::compare) and
/// [`update_from`](Self::update_from) with the matching
/// [`RenderTree::update`] or [`RenderTree::update_paint_only`]), so a
/// color-only change repaints without laying out again.
#[derive(Debug)]
pub struct RenderParagraph {
    config: ParagraphConfig,
    paragraph: Paragraph,
    missing_fonts: bool,
    did_overflow_width: bool,
    did_overflow_height: bool,
}

impl RenderParagraph {
    /// A paragraph showing `config`.
    pub fn new(config: ParagraphConfig) -> Self {
        let paragraph = config.build_paragraph();
        Self {
            config,
            paragraph,
            missing_fonts: false,
            did_overflow_width: false,
            did_overflow_height: false,
        }
    }

    /// What this paragraph shows.
    pub fn config(&self) -> &ParagraphConfig {
        &self.config
    }

    /// The laid out paragraph.
    pub fn paragraph(&self) -> &Paragraph {
        &self.paragraph
    }

    /// What switching to `new` would invalidate.
    pub fn compare(&self, new: &ParagraphConfig) -> RenderParagraphChange {
        let old = &self.config;
        if old.text_align != new.text_align
            || old.text_direction != new.text_direction
            || old.soft_wrap != new.soft_wrap
            || old.max_lines != new.max_lines
            || old.text_scale_factor != new.text_scale_factor
            || (old.overflow == TextOverflow::Ellipsis) != (new.overflow == TextOverflow::Ellipsis)
        {
            return RenderParagraphChange::Layout;
        }
        let content = self
            .paragraph
            .content_change(&new.text, &new.base_style, new.text_scale_factor);
        match content {
            ContentChange::Layout => RenderParagraphChange::Layout,
            ContentChange::Paint => RenderParagraphChange::Paint,
            ContentChange::None if old.overflow != new.overflow => RenderParagraphChange::Paint,
            ContentChange::None => RenderParagraphChange::None,
        }
    }

    /// Switches to `new` and reports what that invalidated. On
    /// [`RenderParagraphChange::Paint`] the current layout is kept and only
    /// recolored. The caller marks the node: see
    /// [`update_in`](Self::update_in).
    pub fn update_from(&mut self, new: ParagraphConfig) -> RenderParagraphChange {
        let change = self.compare(&new);
        match change {
            RenderParagraphChange::None => self.config = new,
            RenderParagraphChange::Paint => {
                if !self
                    .paragraph
                    .restyle(&new.text, &new.base_style, new.text_scale_factor)
                {
                    self.paragraph = new.build_paragraph();
                    self.config = new;
                    return RenderParagraphChange::Layout;
                }
                self.config = new;
            }
            RenderParagraphChange::Layout => {
                self.paragraph = new.build_paragraph();
                self.config = new;
            }
        }
        change
    }

    /// Switches the paragraph at `id` to `new` and marks it as needing
    /// layout, only paint, or nothing, as the change requires.
    ///
    /// `None` if `id` is not a `RenderParagraph`.
    pub fn update_in(
        tree: &mut RenderTree,
        id: RenderId,
        new: ParagraphConfig,
    ) -> Option<RenderParagraphChange> {
        let change = tree.object::<Self>(id)?.compare(&new);
        match change {
            RenderParagraphChange::None => {}
            RenderParagraphChange::Paint => {
                let mut actual = change;
                tree.update_paint_only::<Self>(id, |p| actual = p.update_from(new));
                if actual == RenderParagraphChange::Layout {
                    tree.mark_needs_layout(id);
                }
                return Some(actual);
            }
            RenderParagraphChange::Layout => {
                tree.update::<Self>(id, |p| {
                    p.update_from(new);
                });
            }
        }
        Some(change)
    }

    /// Whether the last layout found no [`FontCollection`] service.
    pub fn missing_fonts(&self) -> bool {
        self.missing_fonts
    }

    /// Whether the text was wider than the box at the last layout.
    pub fn did_overflow_width(&self) -> bool {
        self.did_overflow_width
    }

    /// Whether the text was taller than the box, or cut off by the line
    /// limit, at the last layout.
    pub fn did_overflow_height(&self) -> bool {
        self.did_overflow_height
    }

    /// Whether any text overflowed at the last layout.
    pub fn has_visual_overflow(&self) -> bool {
        self.did_overflow_width || self.did_overflow_height
    }

    /// Whether paint clips to the box.
    fn needs_clipping(&self) -> bool {
        self.has_visual_overflow() && self.config.overflow != TextOverflow::Visible
    }

    /// The text position closest to `offset`, in this box's coordinates.
    /// See [`Paragraph::position_for_offset`].
    pub fn position_for_offset(&self, offset: Offset) -> TextPosition {
        self.paragraph.position_for_offset(offset)
    }

    /// The caret for `position`, in this box's coordinates. See
    /// [`Paragraph::caret_rect`].
    pub fn caret_rect(&self, position: TextPosition) -> Rect {
        self.paragraph.caret_rect(position)
    }

    /// Selection rectangles for the byte range `start..end`, in this box's
    /// coordinates. See [`Paragraph::boxes_for_range`].
    pub fn boxes_for_range(&self, start: usize, end: usize) -> Vec<Rect> {
        self.paragraph.boxes_for_range(start, end)
    }

    /// The word at `position`. See [`Paragraph::word_boundary`].
    pub fn word_boundary(&self, position: TextPosition) -> Range<usize> {
        self.paragraph.word_boundary(position)
    }

    /// The max width lines break at for a box at most `max_width` wide.
    fn line_width(&self, max_width: f64) -> f64 {
        if self.config.width_matters() {
            max_width
        } else {
            f64::INFINITY
        }
    }

    /// The paragraph shaped with `fonts`: this one when it already is,
    /// otherwise a shaped copy.
    fn shaped<'p>(&'p self, fonts: &mut FontCollection) -> Cow<'p, Paragraph> {
        if self.paragraph.is_shaped_with(fonts) {
            Cow::Borrowed(&self.paragraph)
        } else {
            let mut copy = self.paragraph.clone();
            copy.layout(fonts, f64::INFINITY);
            Cow::Owned(copy)
        }
    }

    /// A copy of the paragraph laid out as `perform_layout` would lay it out
    /// between `min_width` and `max_width`, leaving the real layout alone.
    /// `None` without fonts. The tree caches what intrinsic queries return,
    /// so each width is measured once per layout.
    fn scratch(&self, ctx: &mut IntrinsicCtx<'_>, min_width: f64, max_width: f64) -> Option<Paragraph> {
        let fonts = ctx.service_mut::<FontCollection>()?;
        let mut copy = self.paragraph.clone();
        copy.layout_with_min_width(fonts, min_width, self.line_width(max_width));
        Some(copy)
    }

    fn intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.scratch(ctx, width, width).map_or(0.0, |p| p.height())
    }
}

impl RenderObject for RenderParagraph {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let max_width = self.line_width(constraints.max_width);
        let Some(fonts) = ctx.service_mut::<FontCollection>() else {
            self.missing_fonts = true;
            self.did_overflow_width = false;
            self.did_overflow_height = false;
            return constraints.smallest();
        };
        self.missing_fonts = false;
        self.paragraph
            .layout_with_min_width(fonts, constraints.min_width, max_width);
        let text_size = Size::new(self.paragraph.width(), self.paragraph.height());
        let size = constraints.constrain(text_size);
        self.did_overflow_width = size.width < text_size.width;
        self.did_overflow_height = size.height < text_size.height || self.paragraph.did_exceed_max_lines();
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if self.missing_fonts {
            return;
        }
        let size = ctx.size();
        let clip = self.needs_clipping();
        let canvas = ctx.canvas();
        if clip {
            canvas.save();
            canvas.clip_rect(Rect::from_ltwh(offset.dx, offset.dy, size.width, size.height));
        }
        self.paragraph.paint(canvas, offset);
        if clip {
            canvas.restore();
        }
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        ctx.service_mut::<FontCollection>()
            .map_or(0.0, |fonts| self.shaped(fonts).min_intrinsic_width())
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        ctx.service_mut::<FontCollection>()
            .map_or(0.0, |fonts| self.shaped(fonts).max_intrinsic_width())
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        match self.scratch(ctx, constraints.min_width, constraints.max_width) {
            Some(p) => constraints.constrain(Size::new(p.width(), p.height())),
            None => constraints.smallest(),
        }
    }

    fn compute_distance_to_actual_baseline(
        &self,
        _ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        if self.missing_fonts || self.paragraph.line_count() == 0 {
            return None;
        }
        Some(match baseline {
            TextBaseline::Alphabetic => self.paragraph.alphabetic_baseline(),
            TextBaseline::Ideographic => self.paragraph.ideographic_baseline(),
        })
    }

    fn debug_name(&self) -> &'static str {
        "RenderParagraph"
    }
}
