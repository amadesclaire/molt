//! [`RenderEditable`]: the render object of an editable text field,
//! Flutter's `RenderEditable` (`rendering/editable.dart`).

use std::ops::Range;

use molt_core::{Axis, BoxConstraints, Color, Offset, RRect, Radius, Rect, Size, TextDirection};
use molt_paint::Paint;
use molt_render::{
    BaselineCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, RenderTree, TextBaseline,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::editing::{TextRange, TextSelection, clamp_offset};
use crate::editor::{EditingLayout, selection_at_points, word_edge_selection, words_in_range_selection};
use crate::fonts::FontCollection;
use crate::paragraph::{ContentChange, Paragraph, TextBox, TextPosition};
use crate::span::TextSpan;
use crate::style::{ParagraphStyle, TextAlign, TextDecoration, TextStyle};

/// Space kept free after the text for the caret, on top of its width,
/// Flutter's `_kCaretGap`.
pub const CARET_GAP: f64 = 1.0;

/// The character obscured text is shown with, Flutter's default
/// `obscuringCharacter`.
pub const DEFAULT_OBSCURING_CHARACTER: char = '\u{2022}';

/// Flutter's default selection highlight, `Color(0x6633B5E5)`.
pub const DEFAULT_SELECTION_COLOR: Color = Color::from_rgba8(0x33, 0xB5, 0xE5, 0x66);

/// What a [`RenderEditable`] shows and how it is laid out. Changing any of
/// it needs a new layout, except a [`style`](Self::style) change that only
/// touches colors or decorations.
#[derive(Clone, Debug, PartialEq)]
pub struct EditableConfig {
    /// The text.
    pub text: String,
    /// The style of all the text.
    pub style: TextStyle,
    /// How lines are placed horizontally.
    pub text_align: TextAlign,
    /// The base direction.
    pub text_direction: TextDirection,
    /// Multiplier for the font size.
    pub text_scale_factor: f64,
    /// The most lines the box grows to. `Some(1)` (the default) is a single
    /// line field that scrolls horizontally and never wraps. `None` grows
    /// without limit. More lines than this scroll vertically. Zero counts
    /// as one.
    pub max_lines: Option<usize>,
    /// The fewest lines the box is tall. `None` means `max_lines` when that
    /// is set, else no minimum. Clamped to `max_lines`.
    pub min_lines: Option<usize>,
    /// Whether to show one [`obscuring_character`](Self::obscuring_character)
    /// per grapheme cluster instead of the text.
    pub obscure_text: bool,
    /// The character obscured text is shown with.
    pub obscuring_character: char,
    /// The range an input method is composing, underlined.
    pub composing: Option<TextRange>,
    /// Whether the box takes the full max width of its constraints (when
    /// finite), as Flutter's `forceLine` (true by default) does. When false
    /// it is as wide as the text plus the caret.
    pub force_line: bool,
    /// The caret width, which also reserves room after the text.
    pub cursor_width: f64,
    /// Whether the text cannot be edited, Flutter's `readOnly`. It changes
    /// neither layout nor painting: the owner of the text (a
    /// [`TextEditor`](crate::TextEditor) with `read_only` set) refuses the
    /// edits, while selecting and copying keep working.
    pub read_only: bool,
}

/// Where a selection handle goes, Flutter's `TextSelectionPoint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionPoint {
    /// The point, at the bottom of the line, in the box's coordinates.
    pub point: Offset,
    /// The direction of the text at that end, `None` for a caret.
    pub direction: Option<TextDirection>,
}

impl EditableConfig {
    /// `text` with Flutter's defaults: single line, start aligned, left to
    /// right, forced to the full width, a 2 px caret.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: TextStyle::new(),
            text_align: TextAlign::Start,
            text_direction: TextDirection::Ltr,
            text_scale_factor: 1.0,
            max_lines: Some(1),
            min_lines: None,
            obscure_text: false,
            obscuring_character: DEFAULT_OBSCURING_CHARACTER,
            composing: None,
            force_line: true,
            cursor_width: 2.0,
            read_only: false,
        }
    }

    /// Returns a copy that is read only or not.
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Returns a copy with a different style.
    pub fn with_style(mut self, style: TextStyle) -> Self {
        self.style = style;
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

    /// Returns a copy with a different line limit (`None` for none).
    pub fn with_max_lines(mut self, max_lines: Option<usize>) -> Self {
        self.max_lines = max_lines;
        self
    }

    /// Returns a copy with a minimum line count.
    pub fn with_min_lines(mut self, min_lines: Option<usize>) -> Self {
        self.min_lines = min_lines;
        self
    }

    /// Returns a copy that obscures its text or not.
    pub fn with_obscure_text(mut self, obscure: bool) -> Self {
        self.obscure_text = obscure;
        self
    }

    /// Returns a copy with a composing range.
    pub fn with_composing(mut self, composing: Option<TextRange>) -> Self {
        self.composing = composing;
        self
    }

    /// Returns a copy with `force_line` set.
    pub fn with_force_line(mut self, force_line: bool) -> Self {
        self.force_line = force_line;
        self
    }

    /// Returns a copy with a different caret width.
    pub fn with_cursor_width(mut self, width: f64) -> Self {
        self.cursor_width = width;
        self
    }

    /// Returns a copy with a different text scale factor.
    pub fn with_text_scale_factor(mut self, factor: f64) -> Self {
        self.text_scale_factor = factor;
        self
    }

    /// The line limit in effect: zero counts as one.
    fn max_lines(&self) -> Option<usize> {
        self.max_lines.map(|lines| lines.max(1))
    }

    /// The minimum line count in effect, clamped to `max_lines`.
    fn min_lines(&self) -> Option<usize> {
        let max = self.max_lines();
        self.min_lines
            .map(|lines| max.map_or(lines, |max| lines.min(max)))
    }

    /// Whether more than one line is allowed, Flutter's `_isMultiline`.
    pub fn is_multiline(&self) -> bool {
        self.max_lines() != Some(1)
    }

    /// The axis the field scrolls along: horizontal for a single line field.
    pub fn scroll_axis(&self) -> Axis {
        if self.is_multiline() {
            Axis::Vertical
        } else {
            Axis::Horizontal
        }
    }

    /// The caret width, never negative or NaN.
    fn caret_width(&self) -> f64 {
        if self.cursor_width.is_finite() {
            self.cursor_width.max(0.0)
        } else {
            0.0
        }
    }

    /// Room kept after the text for the caret, Flutter's `_caretMargin`.
    fn caret_margin(&self) -> f64 {
        CARET_GAP + self.caret_width()
    }

    fn paragraph_style(&self) -> ParagraphStyle {
        ParagraphStyle {
            text_align: self.text_align,
            text_direction: self.text_direction,
            max_lines: if self.is_multiline() { None } else { Some(1) },
            ellipsis: None,
            ..ParagraphStyle::default()
        }
    }
}

/// What a [`RenderEditable`] update invalidated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RenderEditableChange {
    /// Nothing visible changed.
    None,
    /// Only how it looks changed.
    Paint,
    /// The layout changed.
    Layout,
}

/// Where the grapheme clusters of obscured text start, to map offsets
/// between the real text and the bullets shown.
#[derive(Clone, Debug, PartialEq)]
struct ObscureMap {
    /// The start of every grapheme cluster, then the text length.
    starts: Vec<usize>,
    bullet_len: usize,
}

impl ObscureMap {
    fn new(text: &str, bullet: char) -> Self {
        let mut starts: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).collect();
        starts.push(text.len());
        Self {
            starts,
            bullet_len: bullet.len_utf8(),
        }
    }

    /// The display offset of a real offset inside or at the start of a
    /// grapheme cluster.
    fn to_display(&self, offset: usize) -> usize {
        let index = self.starts.partition_point(|&s| s <= offset).saturating_sub(1);
        index * self.bullet_len
    }

    /// The real offset of a display offset.
    fn to_real(&self, offset: usize) -> usize {
        let index = (offset / self.bullet_len.max(1)).min(self.starts.len().saturating_sub(1));
        self.starts.get(index).copied().unwrap_or(0)
    }
}

/// Converts a line count to `f64`.
fn lines_f64(lines: usize) -> f64 {
    f64::from(u32::try_from(lines).unwrap_or(u32::MAX))
}

/// What one layout pass found.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Measured {
    size: Size,
    content_size: Size,
    line_height: f64,
}

/// The height of one line of `config`'s style, Flutter's
/// `preferredLineHeight` (measured on a single space).
fn line_height(fonts: &mut FontCollection, config: &EditableConfig) -> f64 {
    let mut p = Paragraph::new_scaled(
        &TextSpan::text(" ").styled(config.style.clone()),
        &ParagraphStyle::new(),
        &TextStyle::new(),
        config.text_scale_factor,
    );
    p.layout(fonts, f64::INFINITY);
    p.height()
}

/// Lays `paragraph` out as Flutter's `_layoutText` does: single line text
/// never wraps, multi line text wraps at the width minus the caret margin,
/// and with `force_line` the text is laid out to that full width so
/// alignment happens inside it.
fn layout_text(
    paragraph: &mut Paragraph,
    fonts: &mut FontCollection,
    config: &EditableConfig,
    min_width: f64,
    max_width: f64,
) {
    let available_max = (max_width - config.caret_margin()).max(0.0);
    let available_min = min_width.min(available_max);
    let text_max = if config.is_multiline() {
        available_max
    } else {
        f64::INFINITY
    };
    let text_min = if config.force_line && available_max.is_finite() {
        available_max
    } else {
        available_min
    };
    paragraph.layout_with_min_width(fonts, text_min, text_max);
}

/// The height the box wants for text `text_height` tall, Flutter's
/// `_preferredHeight` after layout.
fn preferred_height(config: &EditableConfig, text_height: f64, line_height: f64) -> f64 {
    match config.max_lines() {
        None => text_height.max(line_height * lines_f64(config.min_lines().unwrap_or(0))),
        Some(1) => text_height,
        Some(max) => {
            let min = line_height * lines_f64(config.min_lines().unwrap_or(max));
            text_height.clamp(min, line_height * lines_f64(max))
        }
    }
}

/// Lays `paragraph` out for `constraints` and sizes the box, as
/// Flutter's `performLayout` does.
fn measure(
    paragraph: &mut Paragraph,
    fonts: &mut FontCollection,
    config: &EditableConfig,
    constraints: BoxConstraints,
) -> Measured {
    let line_height = line_height(fonts, config);
    layout_text(
        paragraph,
        fonts,
        config,
        constraints.min_width,
        constraints.max_width,
    );
    let text = Size::new(paragraph.width(), paragraph.height());
    let margin = config.caret_margin();
    let width = if config.force_line && constraints.max_width.is_finite() {
        constraints.max_width
    } else {
        constraints.constrain_width(text.width + margin)
    };
    let height = constraints.constrain_height(preferred_height(config, text.height, line_height));
    Measured {
        size: Size::new(width, height),
        content_size: Size::new(text.width + margin, text.height),
        line_height,
    }
}

/// An editable text field's text, selection, composing underline and caret,
/// Flutter's `RenderEditable`. A leaf: children are ignored.
///
/// The widget layer owns the editing state (see
/// [`TextEditor`](crate::TextEditor)) and pushes it here: the text and
/// layout settings as an [`EditableConfig`], and the selection, caret
/// visibility, caret and selection colors and scroll offset through the
/// paint-only setters, so blinking the caret or moving the selection never
/// lays out again.
///
/// # Layout
///
/// As in Flutter: the box is the max width of its constraints when
/// [`force_line`](EditableConfig::force_line) is set (and the width is
/// finite), else the text width plus [`CARET_GAP`] plus the caret width.
/// Single line fields never wrap. Multi line fields wrap at the width minus
/// that caret margin. The height is the text height, clamped between
/// `min_lines` and `max_lines` times
/// [`preferred_line_height`](Self::preferred_line_height); a single line
/// field is exactly one line tall. Fonts come from the tree's
/// [`FontCollection`] service; without it the box is empty and paints
/// nothing.
///
/// # Scrolling
///
/// Text that does not fit scrolls along [`EditableConfig::scroll_axis`].
/// The widget layer sets [`set_scroll_offset`](Self::set_scroll_offset)
/// (clamped to `0..=max_scroll_extent` when used) and asks
/// [`scroll_offset_to_reveal_caret`](Self::scroll_offset_to_reveal_caret)
/// where to scroll after the caret moves.
///
/// # Paint
///
/// Clipped to the box when anything overflows. Selection highlight boxes
/// first, then the text (with an underline on the composing range), then
/// the caret when [`show_cursor`](Self::show_cursor) is on and the selection
/// is collapsed. Flutter paints the caret below the text on Android and
/// above it on iOS; molt paints it above.
///
/// # Coordinates
///
/// Query methods named for the box ([`position_for_point`](Self::position_for_point),
/// [`caret_rect`](Self::caret_rect), [`selection_boxes`](Self::selection_boxes))
/// use the box's local coordinates, scroll offset applied. The
/// [`EditingLayout`] implementation uses text coordinates, unscrolled.
/// Offsets are always in the real text, also when it is obscured.
#[derive(Debug)]
pub struct RenderEditable {
    config: EditableConfig,
    obscure_map: Option<ObscureMap>,
    paragraph: Paragraph,
    selection: Option<TextSelection>,
    show_cursor: bool,
    cursor_color: Color,
    cursor_radius: Option<f64>,
    cursor_height: Option<f64>,
    selection_color: Color,
    scroll_offset: f64,
    preferred_line_height: f64,
    content_size: Size,
    size: Size,
    max_scroll_extent: f64,
    missing_fonts: bool,
    #[cfg(test)]
    pub(crate) layout_count: usize,
}

impl RenderEditable {
    /// A field showing `config`, with no selection, the caret hidden, a
    /// black caret and Flutter's default selection color.
    pub fn new(config: EditableConfig) -> Self {
        let (paragraph, obscure_map) = Self::build(&config);
        Self {
            config,
            obscure_map,
            paragraph,
            selection: None,
            show_cursor: false,
            cursor_color: Color::BLACK,
            cursor_radius: None,
            cursor_height: None,
            selection_color: DEFAULT_SELECTION_COLOR,
            scroll_offset: 0.0,
            preferred_line_height: 0.0,
            content_size: Size::ZERO,
            size: Size::ZERO,
            max_scroll_extent: 0.0,
            missing_fonts: false,
            #[cfg(test)]
            layout_count: 0,
        }
    }

    /// The text shown: the real text, or one obscuring character per
    /// grapheme cluster.
    fn display_text_for(config: &EditableConfig) -> (String, Option<ObscureMap>) {
        if config.obscure_text {
            let map = ObscureMap::new(&config.text, config.obscuring_character);
            let count = map.starts.len() - 1;
            (config.obscuring_character.to_string().repeat(count), Some(map))
        } else {
            (config.text.clone(), None)
        }
    }

    /// The span for `config`: the text in its style, the composing range
    /// underlined as Flutter's `TextEditingController.buildTextSpan` does.
    fn span_for(config: &EditableConfig, display: &str, map: Option<&ObscureMap>) -> TextSpan {
        let to_display = |offset: usize| {
            let offset = clamp_offset(&config.text, offset);
            map.map_or(offset, |m| m.to_display(offset))
        };
        let composing = config
            .composing
            .map(|c| {
                let c = c.normalized();
                clamp_offset(display, to_display(c.start))..clamp_offset(display, to_display(c.end))
            })
            .filter(|r| r.start < r.end);
        match composing {
            Some(range) => TextSpan::from_children([
                TextSpan::text(&display[..range.start]),
                TextSpan::text(&display[range.clone()])
                    .styled(TextStyle::new().with_decoration(TextDecoration::UNDERLINE)),
                TextSpan::text(&display[range.end..]),
            ])
            .styled(config.style.clone()),
            None => TextSpan::text(display).styled(config.style.clone()),
        }
    }

    fn build(config: &EditableConfig) -> (Paragraph, Option<ObscureMap>) {
        let (display, map) = Self::display_text_for(config);
        let span = Self::span_for(config, &display, map.as_ref());
        let paragraph = Paragraph::new_scaled(
            &span,
            &config.paragraph_style(),
            &TextStyle::new(),
            config.text_scale_factor,
        );
        (paragraph, map)
    }

    /// What this field shows.
    pub fn config(&self) -> &EditableConfig {
        &self.config
    }

    /// The laid out paragraph of the displayed text (bullets when
    /// obscured), in text coordinates.
    pub fn paragraph(&self) -> &Paragraph {
        &self.paragraph
    }

    /// The text shown: the real text, or the obscuring characters.
    pub fn display_text(&self) -> &str {
        self.paragraph.text()
    }

    // Config updates.

    /// What switching to `new` would invalidate.
    pub fn compare(&self, new: &EditableConfig) -> RenderEditableChange {
        let old = &self.config;
        if old.text != new.text
            || old.text_align != new.text_align
            || old.text_direction != new.text_direction
            || old.text_scale_factor != new.text_scale_factor
            || old.max_lines != new.max_lines
            || old.min_lines != new.min_lines
            || old.obscure_text != new.obscure_text
            || old.obscuring_character != new.obscuring_character
            || old.composing != new.composing
            || old.force_line != new.force_line
            || old.cursor_width != new.cursor_width
        {
            return RenderEditableChange::Layout;
        }
        if old.style == new.style {
            return RenderEditableChange::None;
        }
        let span = Self::span_for(new, self.paragraph.text(), self.obscure_map.as_ref());
        match self
            .paragraph
            .content_change(&span, &TextStyle::new(), new.text_scale_factor)
        {
            ContentChange::None => RenderEditableChange::None,
            ContentChange::Paint => RenderEditableChange::Paint,
            ContentChange::Layout => RenderEditableChange::Layout,
        }
    }

    /// Switches to `new` and reports what that invalidated. The selection
    /// is clamped to the new text. The caller marks the node: see
    /// [`update_in`](Self::update_in).
    pub fn update_from(&mut self, new: EditableConfig) -> RenderEditableChange {
        let change = self.compare(&new);
        match change {
            RenderEditableChange::None => self.config = new,
            RenderEditableChange::Paint => {
                let span = Self::span_for(&new, self.paragraph.text(), self.obscure_map.as_ref());
                let restyled = self
                    .paragraph
                    .restyle(&span, &TextStyle::new(), new.text_scale_factor);
                self.config = new;
                if !restyled {
                    self.rebuild();
                    return RenderEditableChange::Layout;
                }
            }
            RenderEditableChange::Layout => {
                self.config = new;
                self.rebuild();
            }
        }
        change
    }

    fn rebuild(&mut self) {
        let (paragraph, map) = Self::build(&self.config);
        self.paragraph = paragraph;
        self.obscure_map = map;
        self.selection = self.selection.map(|s| s.clamped(&self.config.text));
    }

    /// Switches the field at `id` to `new` and marks it as needing layout,
    /// only paint, or nothing. `None` if `id` is not a `RenderEditable`.
    pub fn update_in(
        tree: &mut RenderTree,
        id: RenderId,
        new: EditableConfig,
    ) -> Option<RenderEditableChange> {
        let change = tree.object::<Self>(id)?.compare(&new);
        match change {
            RenderEditableChange::None => Some(change),
            RenderEditableChange::Paint => {
                let mut actual = change;
                tree.update_paint_only::<Self>(id, |e| actual = e.update_from(new));
                if actual == RenderEditableChange::Layout {
                    tree.mark_needs_layout(id);
                }
                Some(actual)
            }
            RenderEditableChange::Layout => {
                tree.update::<Self>(id, |e| {
                    e.update_from(new);
                });
                Some(change)
            }
        }
    }

    // Paint-only state.

    /// The selection, if the field has one.
    pub fn selection(&self) -> Option<TextSelection> {
        self.selection
    }

    /// Sets the selection (clamped to the text). Returns whether it
    /// changed. Paint only.
    pub fn set_selection(&mut self, selection: Option<TextSelection>) -> bool {
        let selection = selection.map(|s| s.clamped(&self.config.text));
        if self.selection == selection {
            return false;
        }
        self.selection = selection;
        true
    }

    /// Whether the caret is shown.
    pub fn show_cursor(&self) -> bool {
        self.show_cursor
    }

    /// Shows or hides the caret, which the widget layer toggles to blink
    /// it. Returns whether it changed. Paint only.
    pub fn set_show_cursor(&mut self, show: bool) -> bool {
        let changed = self.show_cursor != show;
        self.show_cursor = show;
        changed
    }

    /// The caret color.
    pub fn cursor_color(&self) -> Color {
        self.cursor_color
    }

    /// Sets the caret color. Returns whether it changed. Paint only.
    pub fn set_cursor_color(&mut self, color: Color) -> bool {
        let changed = self.cursor_color != color;
        self.cursor_color = color;
        changed
    }

    /// The caret corner radius, if rounded.
    pub fn cursor_radius(&self) -> Option<f64> {
        self.cursor_radius
    }

    /// Rounds the caret's corners. Returns whether it changed. Paint only.
    pub fn set_cursor_radius(&mut self, radius: Option<f64>) -> bool {
        let changed = self.cursor_radius != radius;
        self.cursor_radius = radius;
        changed
    }

    /// The caret height, if not the line height.
    pub fn cursor_height(&self) -> Option<f64> {
        self.cursor_height
    }

    /// Sets the caret height (`None` for the height of its line); the caret
    /// is centered on the line. Returns whether it changed. Paint only.
    pub fn set_cursor_height(&mut self, height: Option<f64>) -> bool {
        let changed = self.cursor_height != height;
        self.cursor_height = height;
        changed
    }

    /// The selection highlight color.
    pub fn selection_color(&self) -> Color {
        self.selection_color
    }

    /// Sets the selection highlight color. Returns whether it changed.
    /// Paint only.
    pub fn set_selection_color(&mut self, color: Color) -> bool {
        let changed = self.selection_color != color;
        self.selection_color = color;
        changed
    }

    /// The scroll offset as set.
    pub fn scroll_offset(&self) -> f64 {
        self.scroll_offset
    }

    /// Sets how far the text is scrolled along the scroll axis. Returns
    /// whether it changed. Paint only.
    pub fn set_scroll_offset(&mut self, offset: f64) -> bool {
        let changed = self.scroll_offset != offset;
        self.scroll_offset = offset;
        changed
    }

    /// Sets the selection of the field at `id`, marking paint only when it
    /// changed. `None` if `id` is not a `RenderEditable`.
    pub fn set_selection_in(
        tree: &mut RenderTree,
        id: RenderId,
        selection: Option<TextSelection>,
    ) -> Option<bool> {
        let object = tree.object::<Self>(id)?;
        if object.selection == selection.map(|s| s.clamped(&object.config.text)) {
            return Some(false);
        }
        tree.update_paint_only::<Self>(id, |e| {
            e.set_selection(selection);
        });
        Some(true)
    }

    /// Shows or hides the caret of the field at `id`, marking paint only
    /// when it changed. `None` if `id` is not a `RenderEditable`.
    pub fn set_show_cursor_in(tree: &mut RenderTree, id: RenderId, show: bool) -> Option<bool> {
        if tree.object::<Self>(id)?.show_cursor == show {
            return Some(false);
        }
        tree.update_paint_only::<Self>(id, |e| {
            e.set_show_cursor(show);
        });
        Some(true)
    }

    /// Sets the scroll offset of the field at `id`, marking paint only when
    /// it changed. `None` if `id` is not a `RenderEditable`.
    pub fn set_scroll_offset_in(tree: &mut RenderTree, id: RenderId, offset: f64) -> Option<bool> {
        if tree.object::<Self>(id)?.scroll_offset == offset {
            return Some(false);
        }
        tree.update_paint_only::<Self>(id, |e| {
            e.set_scroll_offset(offset);
        });
        Some(true)
    }

    // Layout results.

    /// Whether the last layout found no [`FontCollection`] service.
    pub fn missing_fonts(&self) -> bool {
        self.missing_fonts
    }

    /// The height of one line of text in this style, Flutter's
    /// `preferredLineHeight`. Zero before the first layout.
    pub fn preferred_line_height(&self) -> f64 {
        self.preferred_line_height
    }

    /// The size of the text plus the caret margin, Flutter's content size.
    pub fn content_size(&self) -> Size {
        self.content_size
    }

    /// How far the text can scroll along the scroll axis.
    pub fn max_scroll_extent(&self) -> f64 {
        self.max_scroll_extent
    }

    /// The scroll offset in use: the one set, clamped to
    /// `0..=max_scroll_extent`.
    pub fn effective_scroll_offset(&self) -> f64 {
        if self.scroll_offset.is_nan() {
            return 0.0;
        }
        self.scroll_offset.clamp(0.0, self.max_scroll_extent)
    }

    /// Where the text's origin is in the box: minus the scroll offset along
    /// the scroll axis.
    pub fn paint_offset(&self) -> Offset {
        let s = self.effective_scroll_offset();
        match self.config.scroll_axis() {
            Axis::Horizontal => Offset::new(-s, 0.0),
            Axis::Vertical => Offset::new(0.0, -s),
        }
    }

    /// Whether the text overflows the box, so paint clips, Flutter's
    /// `_hasVisualOverflow`.
    pub fn has_visual_overflow(&self) -> bool {
        self.max_scroll_extent > 0.0 || self.paint_offset() != Offset::ZERO
    }

    // Offset mapping for obscured text.

    fn to_display(&self, offset: usize) -> usize {
        let offset = clamp_offset(&self.config.text, offset);
        self.obscure_map.as_ref().map_or(offset, |m| m.to_display(offset))
    }

    fn to_real(&self, offset: usize) -> usize {
        match &self.obscure_map {
            Some(m) => m.to_real(offset),
            None => clamp_offset(&self.config.text, offset),
        }
    }

    fn position_to_display(&self, position: TextPosition) -> TextPosition {
        TextPosition {
            offset: self.to_display(position.offset),
            affinity: position.affinity,
        }
    }

    fn position_to_real(&self, position: TextPosition) -> TextPosition {
        TextPosition {
            offset: self.to_real(position.offset),
            affinity: position.affinity,
        }
    }

    // Queries in text coordinates.

    /// The caret rectangle for `position` in text coordinates: the caret
    /// width wide, the line's height (or the cursor height, centered on
    /// the line).
    fn caret_rect_in_text(&self, position: TextPosition) -> Rect {
        let line = self.paragraph.caret_rect(self.position_to_display(position));
        let line_height = line.height();
        let height = self
            .cursor_height
            .filter(|h| h.is_finite() && *h >= 0.0)
            .unwrap_or(line_height);
        let top = line.top + (line_height - height) / 2.0;
        Rect::from_ltwh(line.left, top, self.config.caret_width(), height)
    }

    // Queries in box coordinates.

    /// The text position under `point`, in this box's coordinates, Flutter's
    /// `getPositionForPoint` (with a local point).
    pub fn position_for_point(&self, point: Offset) -> TextPosition {
        let position = self.paragraph.position_for_offset(point - self.paint_offset());
        self.position_to_real(position)
    }

    /// The caret rectangle for `position` in this box's coordinates,
    /// Flutter's `getLocalRectForCaret`.
    pub fn caret_rect_for(&self, position: TextPosition) -> Rect {
        self.caret_rect_in_text(position).shift(self.paint_offset())
    }

    /// The caret rectangle at the selection's extent in this box's
    /// coordinates, or `None` without a selection. Given whether or not
    /// the caret is shown or the selection is collapsed.
    pub fn caret_rect(&self) -> Option<Rect> {
        self.selection.map(|s| self.caret_rect_for(s.extent_position()))
    }

    /// Boxes around the text in the byte range `range` of the real text, in
    /// this box's coordinates.
    pub fn boxes_for_range(&self, range: Range<usize>) -> Vec<TextBox> {
        let shift = self.paint_offset();
        self.paragraph
            .text_boxes_for_range(self.to_display(range.start), self.to_display(range.end))
            .into_iter()
            .map(|b| TextBox {
                rect: b.rect.shift(shift),
                ..b
            })
            .collect()
    }

    /// Whether the text cannot be edited (see [`EditableConfig::read_only`]).
    pub fn is_read_only(&self) -> bool {
        self.config.read_only
    }

    /// Where the selection handles of `selection` go, in this box's
    /// coordinates, Flutter's `getEndpointsForSelection`: for a selection,
    /// the bottom start of its first box and the bottom end of its last
    /// box (x clamped to the text width), each with its box's direction;
    /// for a caret, one point a [`preferred_line_height`] below the
    /// caret's top left, without a direction.
    ///
    /// [`preferred_line_height`]: Self::preferred_line_height
    pub fn endpoints_for_selection(&self, selection: TextSelection) -> Vec<TextSelectionPoint> {
        let paint_offset = self.paint_offset();
        let boxes = if selection.is_collapsed() {
            Vec::new()
        } else {
            self.paragraph.text_boxes_for_range(
                self.to_display(selection.start()),
                self.to_display(selection.end()),
            )
        };
        let (Some(first), Some(last)) = (boxes.first(), boxes.last()) else {
            let caret = self
                .paragraph
                .caret_rect(self.position_to_display(selection.extent_position()));
            let point = Offset::new(caret.left, caret.top + self.preferred_line_height) + paint_offset;
            return vec![TextSelectionPoint {
                point,
                direction: None,
            }];
        };
        let width = self.paragraph.width();
        let edge = |b: &TextBox, start: bool| {
            let ltr = b.direction == TextDirection::Ltr;
            let x = if ltr == start { b.rect.left } else { b.rect.right };
            Offset::new(x.clamp(0.0, width.max(0.0)), b.rect.bottom) + paint_offset
        };
        vec![
            TextSelectionPoint {
                point: edge(first, true),
                direction: Some(first.direction),
            },
            TextSelectionPoint {
                point: edge(last, false),
                direction: Some(last.direction),
            },
        ]
    }

    /// [`endpoints_for_selection`](Self::endpoints_for_selection) for the
    /// current selection; empty without one.
    pub fn selection_endpoints(&self) -> Vec<TextSelectionPoint> {
        self.selection
            .map(|s| self.endpoints_for_selection(s))
            .unwrap_or_default()
    }

    // Gestures. Points are in this box's coordinates; the results are for
    // the owner to apply (to its `TextEditor` or controller).

    /// Flutter's `selectPositionAt`: from the position under `from` to the
    /// one under `to` (a caret at `from` without `to`).
    pub fn select_position_at(&self, from: Offset, to: Option<Offset>) -> TextSelection {
        let shift = self.paint_offset();
        selection_at_points(self, from - shift, to.map(|to| to - shift))
    }

    /// Flutter's `selectWordEdge`: a caret at the edge of the word under
    /// `point` nearer to it.
    pub fn select_word_edge(&self, point: Offset) -> TextSelection {
        word_edge_selection(&self.config.text, self.position_for_point(point))
    }

    /// Flutter's `selectWordsInRange`: the words under `from` and `to` and
    /// everything between (everything when obscured).
    pub fn select_words_in_range(&self, from: Offset, to: Option<Offset>) -> TextSelection {
        let shift = self.paint_offset();
        words_in_range_selection(
            &self.config.text,
            self.config.obscure_text,
            self,
            from - shift,
            to.map(|to| to - shift),
        )
    }

    /// The selection highlight boxes in this box's coordinates, Flutter's
    /// `getBoxesForSelection`. Empty without a selection or for a caret.
    pub fn selection_boxes(&self) -> Vec<TextBox> {
        match self.selection {
            Some(s) if !s.is_collapsed() => self.boxes_for_range(s.start()..s.end()),
            _ => Vec::new(),
        }
    }

    /// The scroll offset that brings `rect` (in this box's coordinates,
    /// as the current scroll offset places it) fully into view, Flutter's
    /// `EditableText._getOffsetToRevealCaret`.
    ///
    /// Single line: horizontally, the nearest offset that shows the whole
    /// rect, or one that centers it if it is wider than the box. Multi
    /// line: the same vertically, with the rect first grown to at least
    /// [`preferred_line_height`](Self::preferred_line_height). Clamped to
    /// `0..=max_scroll_extent`.
    pub fn scroll_offset_to_reveal(&self, rect: Rect) -> f64 {
        let size = self.size;
        let additional = match self.config.scroll_axis() {
            Axis::Horizontal => {
                if rect.width() >= size.width {
                    size.width / 2.0 - rect.center().dx
                } else {
                    clamp_between(0.0, rect.right - size.width, rect.left)
                }
            }
            Axis::Vertical => {
                let height = rect.height().max(self.preferred_line_height);
                let center = rect.center().dy;
                let (top, bottom) = (center - height / 2.0, center + height / 2.0);
                if height >= size.height {
                    size.height / 2.0 - center
                } else {
                    clamp_between(0.0, bottom - size.height, top)
                }
            }
        };
        let target = additional + self.effective_scroll_offset();
        if target.is_nan() {
            return 0.0;
        }
        target.clamp(0.0, self.max_scroll_extent)
    }

    /// The scroll offset that brings the caret into view. The current
    /// scroll offset without a selection.
    pub fn scroll_offset_to_reveal_caret(&self) -> f64 {
        match self.caret_rect() {
            Some(rect) => self.scroll_offset_to_reveal(rect),
            None => self.effective_scroll_offset(),
        }
    }

    fn scratch_measure(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Option<Measured> {
        let fonts = ctx.service_mut::<FontCollection>()?;
        let mut copy = self.paragraph.clone();
        Some(measure(&mut copy, fonts, &self.config, constraints))
    }

    fn intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.scratch_measure(ctx, BoxConstraints::new(width, width, 0.0, f64::INFINITY))
            .map_or(0.0, |m| m.size.height)
    }

    fn intrinsic_widths(&self, ctx: &mut IntrinsicCtx<'_>) -> Option<(f64, f64)> {
        let fonts = ctx.service_mut::<FontCollection>()?;
        if self.paragraph.is_shaped_with(fonts) {
            return Some((
                self.paragraph.min_intrinsic_width(),
                self.paragraph.max_intrinsic_width(),
            ));
        }
        let mut copy = self.paragraph.clone();
        copy.layout(fonts, f64::INFINITY);
        Some((copy.min_intrinsic_width(), copy.max_intrinsic_width()))
    }
}

/// `value` clamped to `min..=max`. If `min > max` (which the reveal math
/// rules out), `min` wins instead of panicking.
fn clamp_between(value: f64, min: f64, max: f64) -> f64 {
    if min > max {
        return min;
    }
    value.clamp(min, max)
}

impl RenderObject for RenderEditable {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        #[cfg(test)]
        {
            self.layout_count += 1;
        }
        let Some(fonts) = ctx.service_mut::<FontCollection>() else {
            self.missing_fonts = true;
            self.size = constraints.smallest();
            self.content_size = Size::ZERO;
            self.max_scroll_extent = 0.0;
            return self.size;
        };
        self.missing_fonts = false;
        let m = measure(&mut self.paragraph, fonts, &self.config, constraints);
        self.preferred_line_height = m.line_height;
        self.content_size = m.content_size;
        self.size = m.size;
        self.max_scroll_extent = match self.config.scroll_axis() {
            Axis::Horizontal => (m.content_size.width - m.size.width).max(0.0),
            Axis::Vertical => (m.content_size.height - m.size.height).max(0.0),
        };
        m.size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        if self.missing_fonts {
            return;
        }
        let size = ctx.size();
        let clip = self.has_visual_overflow();
        let origin = offset + self.paint_offset();
        let canvas = ctx.canvas();
        if clip {
            canvas.save();
            canvas.clip_rect(Rect::from_ltwh(offset.dx, offset.dy, size.width, size.height));
        }
        if let Some(selection) = self.selection
            && !selection.is_collapsed()
        {
            let paint = Paint::fill(self.selection_color);
            for b in self.paragraph.text_boxes_for_range(
                self.to_display(selection.start()),
                self.to_display(selection.end()),
            ) {
                canvas.draw_rect(b.rect.shift(origin), &paint);
            }
        }
        self.paragraph.paint(canvas, origin);
        if self.show_cursor
            && let Some(selection) = self.selection
            && selection.is_collapsed()
        {
            let rect = self.caret_rect_in_text(selection.extent_position()).shift(origin);
            let paint = Paint::fill(self.cursor_color);
            match self.cursor_radius {
                Some(radius) if radius > 0.0 => {
                    canvas.draw_rrect(
                        RRect::from_rect_and_radius(rect, Radius::circular(radius)),
                        &paint,
                    );
                }
                _ => canvas.draw_rect(rect, &paint),
            }
        }
        if clip {
            canvas.restore();
        }
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        self.intrinsic_widths(ctx).map_or(0.0, |(min, _)| min)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        self.intrinsic_widths(ctx)
            .map_or(0.0, |(_, max)| max + self.config.caret_margin())
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        self.scratch_measure(ctx, constraints)
            .map_or_else(|| constraints.smallest(), |m| m.size)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        _ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        if self.missing_fonts || self.paragraph.line_count() == 0 {
            return None;
        }
        // As in Flutter, the scroll offset is not applied.
        Some(match baseline {
            TextBaseline::Alphabetic => self.paragraph.alphabetic_baseline(),
            TextBaseline::Ideographic => self.paragraph.ideographic_baseline(),
        })
    }

    fn debug_name(&self) -> &'static str {
        "RenderEditable"
    }
}

impl EditingLayout for RenderEditable {
    fn text_direction(&self) -> TextDirection {
        self.config.text_direction
    }

    fn caret_rect(&self, position: TextPosition) -> Rect {
        self.paragraph.caret_rect(self.position_to_display(position))
    }

    fn position_for_offset(&self, offset: Offset) -> TextPosition {
        self.position_to_real(self.paragraph.position_for_offset(offset))
    }

    fn line_boundary(&self, position: TextPosition) -> Range<usize> {
        let line = self.paragraph.line_boundary(self.position_to_display(position));
        self.to_real(line.start)..self.to_real(line.end)
    }

    fn position_above(&self, position: TextPosition, x: f64) -> Option<TextPosition> {
        self.paragraph
            .position_above(self.position_to_display(position), x)
            .map(|p| self.position_to_real(p))
    }

    fn position_below(&self, position: TextPosition, x: f64) -> Option<TextPosition> {
        self.paragraph
            .position_below(self.position_to_display(position), x)
            .map(|p| self.position_to_real(p))
    }

    fn next_visual_position(&self, position: TextPosition) -> TextPosition {
        self.position_to_real(
            self.paragraph
                .next_visual_position(self.position_to_display(position)),
        )
    }

    fn previous_visual_position(&self, position: TextPosition) -> TextPosition {
        self.position_to_real(
            self.paragraph
                .previous_visual_position(self.position_to_display(position)),
        )
    }

    fn next_visual_word_position(&self, position: TextPosition) -> TextPosition {
        self.position_to_real(
            self.paragraph
                .next_visual_word_position(self.position_to_display(position)),
        )
    }

    fn previous_visual_word_position(&self, position: TextPosition) -> TextPosition {
        self.position_to_real(
            self.paragraph
                .previous_visual_word_position(self.position_to_display(position)),
        )
    }
}
