//! The text editing model: ranges, selections, editing values and deltas.
//!
//! A port of Flutter's `services/text_editing.dart` (`TextRange`,
//! `TextSelection`), the `TextEditingValue` part of `text_input.dart` and
//! `text_editing_delta.dart`, plus the boundary helpers of
//! `text_boundary.dart` that do not need a layout.
//!
//! Offsets are UTF-8 byte offsets, as everywhere in this crate. Every
//! offset that comes from outside is clamped: past the end it becomes the
//! text length, inside a code point it moves back to the start of that code
//! point. Nothing here panics on bad offsets. Platform text input APIs count
//! UTF-16 code units; convert with [`utf8_to_utf16_offset`],
//! [`utf16_to_utf8_offset`] and the `to_utf16` / `from_utf16` methods.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::paragraph::{TextAffinity, TextPosition};

/// `offset` clamped to `text`: at most `text.len()`, and moved back to the
/// start of the code point it falls inside.
pub fn clamp_offset(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The code point boundary after `offset`, or the text length.
fn next_char_boundary(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    text[offset..]
        .chars()
        .next()
        .map_or(text.len(), |c| offset + c.len_utf8())
}

/// The code point boundary before `offset`, or zero.
fn previous_char_boundary(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    text[..offset]
        .chars()
        .next_back()
        .map_or(0, |c| offset - c.len_utf8())
}

/// The first extended grapheme cluster boundary after `offset`, or the text
/// length. Flutter's `CharacterBoundary` going forward.
pub fn next_grapheme_boundary(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    if offset >= text.len() {
        return text.len();
    }
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    match cursor.next_boundary(text, 0) {
        Ok(Some(boundary)) => boundary,
        Ok(None) => text.len(),
        Err(_) => next_char_boundary(text, offset),
    }
}

/// The last extended grapheme cluster boundary before `offset`, or zero.
/// Flutter's `CharacterBoundary` going backward.
pub fn previous_grapheme_boundary(text: &str, offset: usize) -> usize {
    let raw = offset.min(text.len());
    let offset = clamp_offset(text, raw);
    if offset != raw {
        // `raw` was inside a code point: the boundary at or before the
        // start of that code point is already before `raw`.
        return floor_grapheme_boundary(text, offset);
    }
    if offset == 0 {
        return 0;
    }
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    match cursor.prev_boundary(text, 0) {
        Ok(Some(boundary)) => boundary,
        Ok(None) => 0,
        Err(_) => previous_char_boundary(text, offset),
    }
}

/// Whether `offset` is an extended grapheme cluster boundary of `text`.
/// Offsets past the end or inside a code point are not.
pub fn is_grapheme_boundary(text: &str, offset: usize) -> bool {
    if offset > text.len() || !text.is_char_boundary(offset) {
        return false;
    }
    let mut cursor = GraphemeCursor::new(offset, text.len(), true);
    cursor.is_boundary(text, 0).unwrap_or(true)
}

/// `offset` moved back to the start of the grapheme cluster it falls inside.
pub fn floor_grapheme_boundary(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    if is_grapheme_boundary(text, offset) {
        offset
    } else {
        previous_grapheme_boundary(text, offset)
    }
}

/// The number of extended grapheme clusters, Flutter's
/// `text.characters.length`.
pub fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// The byte offset just past the first `count` grapheme clusters, or the
/// text length when there are fewer.
pub fn nth_grapheme_offset(text: &str, count: usize) -> usize {
    text.grapheme_indices(true)
        .nth(count)
        .map_or(text.len(), |(index, _)| index)
}

/// Whether a word segment is whitespace only.
fn is_whitespace_segment(segment: &str) -> bool {
    segment.chars().all(char::is_whitespace)
}

/// The Unicode word segment (UAX #29) at `offset`: a word, a run of
/// whitespace, or a punctuation character. At the end of the text, the
/// segment before it. Empty for empty text.
pub fn word_segment_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clamp_offset(text, offset);
    let mut last = 0..0;
    for (start, segment) in text.split_word_bound_indices() {
        let end = start + segment.len();
        if offset < end {
            return start..end;
        }
        last = start..end;
    }
    last
}

/// The end of the word at or after `offset`, skipping whitespace first.
/// Where moving one word forward goes, as Flutter's
/// `ExtendSelectionToNextWordBoundaryIntent(forward: true)` does.
/// Punctuation counts as a word of its own.
pub fn next_word_end(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    for (start, segment) in text.split_word_bound_indices() {
        let end = start + segment.len();
        if end <= offset || is_whitespace_segment(segment) {
            continue;
        }
        return end;
    }
    text.len()
}

/// The start of the word before or at `offset`, skipping whitespace first.
/// Where moving one word backward goes.
pub fn previous_word_start(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    let mut result = 0;
    for (start, segment) in text.split_word_bound_indices() {
        if start >= offset {
            break;
        }
        if !is_whitespace_segment(segment) {
            result = start;
        }
    }
    result
}

/// The start of the hard line (after the previous `\n`) holding `offset`.
pub fn hard_line_start(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the hard line (before the next `\n`) holding `offset`.
pub fn hard_line_end(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    text[offset..].find('\n').map_or(text.len(), |i| offset + i)
}

/// The UTF-16 offset of the UTF-8 byte offset `offset`, which is clamped
/// first.
pub fn utf8_to_utf16_offset(text: &str, offset: usize) -> usize {
    let offset = clamp_offset(text, offset);
    text[..offset].encode_utf16().count()
}

/// The UTF-8 byte offset of the UTF-16 offset `offset`. An offset between
/// the two halves of a surrogate pair maps to the start of that character,
/// and one past the end to the text length.
pub fn utf16_to_utf8_offset(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, c) in text.char_indices() {
        let width = c.len_utf16();
        if units + width > offset {
            return index;
        }
        units += width;
    }
    text.len()
}

/// A range of text, Flutter's `TextRange`.
///
/// `start` may be greater than `end` when a selection runs backward;
/// [`to_range`](Self::to_range) and the text accessors normalize. Flutter
/// marks "no range" with offsets of -1. molt uses `Option<TextRange>`
/// instead, as in [`TextEditingValue::composing`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextRange {
    /// Byte offset where the range starts.
    pub start: usize,
    /// Byte offset where the range ends.
    pub end: usize,
}

impl TextRange {
    /// The range `start..end`.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// An empty range at `offset`.
    pub const fn collapsed(offset: usize) -> Self {
        Self {
            start: offset,
            end: offset,
        }
    }

    /// Whether the range is empty.
    pub const fn is_collapsed(self) -> bool {
        self.start == self.end
    }

    /// Whether `start <= end`.
    pub const fn is_normalized(self) -> bool {
        self.start <= self.end
    }

    /// The same range with `start <= end`.
    pub fn normalized(self) -> Self {
        Self::new(self.start.min(self.end), self.start.max(self.end))
    }

    /// The number of bytes the range covers.
    pub fn len(self) -> usize {
        self.start.abs_diff(self.end)
    }

    /// Whether the range is empty, the same as
    /// [`is_collapsed`](Self::is_collapsed).
    pub const fn is_empty(self) -> bool {
        self.is_collapsed()
    }

    /// The normalized range as a `Range<usize>`.
    pub fn to_range(self) -> Range<usize> {
        let n = self.normalized();
        n.start..n.end
    }

    /// Whether `offset` is inside the normalized range, ends included.
    pub fn contains(self, offset: usize) -> bool {
        let n = self.normalized();
        n.start <= offset && offset <= n.end
    }

    /// Whether both ends are inside `text` and on code point boundaries.
    pub fn is_valid_for(self, text: &str) -> bool {
        self.start <= text.len()
            && self.end <= text.len()
            && text.is_char_boundary(self.start)
            && text.is_char_boundary(self.end)
    }

    /// Both ends clamped to `text` with [`clamp_offset`]. The direction is
    /// kept.
    pub fn clamped(self, text: &str) -> Self {
        Self::new(clamp_offset(text, self.start), clamp_offset(text, self.end))
    }

    /// The text before the range. The range is clamped and normalized first.
    pub fn text_before(self, text: &str) -> &str {
        &text[..self.clamped(text).normalized().start]
    }

    /// The text inside the range. The range is clamped and normalized first.
    pub fn text_inside(self, text: &str) -> &str {
        &text[self.clamped(text).to_range()]
    }

    /// The text after the range. The range is clamped and normalized first.
    pub fn text_after(self, text: &str) -> &str {
        &text[self.clamped(text).normalized().end..]
    }

    /// The range in UTF-16 code units of `text`.
    pub fn to_utf16(self, text: &str) -> Self {
        Self::new(
            utf8_to_utf16_offset(text, self.start),
            utf8_to_utf16_offset(text, self.end),
        )
    }

    /// A range given in UTF-16 code units of `text`, in UTF-8 bytes.
    pub fn from_utf16(self, text: &str) -> Self {
        Self::new(
            utf16_to_utf8_offset(text, self.start),
            utf16_to_utf8_offset(text, self.end),
        )
    }
}

impl From<Range<usize>> for TextRange {
    fn from(range: Range<usize>) -> Self {
        Self::new(range.start, range.end)
    }
}

/// A selection: a range with a fixed end (`base`) and a moving end
/// (`extent`), Flutter's `TextSelection`.
///
/// A collapsed selection is a caret. `base` may be after `extent`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextSelection {
    /// Byte offset of the end that stays put when the selection is
    /// extended (Flutter's `baseOffset`).
    pub base: usize,
    /// Byte offset of the end that moves (Flutter's `extentOffset`). The
    /// caret is drawn here.
    pub extent: usize,
    /// Which side of a collapsed selection the caret belongs to, where that
    /// matters (at a soft line break).
    pub affinity: TextAffinity,
    /// Whether the selection has a direction the user chose, so that
    /// extending it keeps `base` fixed even when it moves past it. Kept
    /// for the widget layer; the operations here always keep `base` fixed.
    pub is_directional: bool,
}

impl TextSelection {
    /// The selection from `base` to `extent`, downstream, not directional.
    pub const fn new(base: usize, extent: usize) -> Self {
        Self {
            base,
            extent,
            affinity: TextAffinity::Downstream,
            is_directional: false,
        }
    }

    /// A caret at `offset`, downstream.
    pub const fn collapsed(offset: usize) -> Self {
        Self::new(offset, offset)
    }

    /// A caret at `position`, with its affinity.
    pub const fn from_position(position: TextPosition) -> Self {
        Self {
            base: position.offset,
            extent: position.offset,
            affinity: position.affinity,
            is_directional: false,
        }
    }

    /// Returns a copy with a different affinity.
    pub const fn with_affinity(mut self, affinity: TextAffinity) -> Self {
        self.affinity = affinity;
        self
    }

    /// Returns a copy with `is_directional` set.
    pub const fn with_directional(mut self, is_directional: bool) -> Self {
        self.is_directional = is_directional;
        self
    }

    /// The smaller of `base` and `extent`.
    pub fn start(self) -> usize {
        self.base.min(self.extent)
    }

    /// The larger of `base` and `extent`.
    pub fn end(self) -> usize {
        self.base.max(self.extent)
    }

    /// Whether the selection is a caret.
    pub const fn is_collapsed(self) -> bool {
        self.base == self.extent
    }

    /// Whether `base <= extent`.
    pub const fn is_normalized(self) -> bool {
        self.base <= self.extent
    }

    /// The selected range, `start..end`.
    pub fn range(self) -> TextRange {
        TextRange::new(self.start(), self.end())
    }

    /// The base as a position. As in Flutter, its affinity points into the
    /// selection when there is one.
    pub fn base_position(self) -> TextPosition {
        let affinity = match self.base.cmp(&self.extent) {
            std::cmp::Ordering::Equal => self.affinity,
            std::cmp::Ordering::Less => TextAffinity::Downstream,
            std::cmp::Ordering::Greater => TextAffinity::Upstream,
        };
        TextPosition {
            offset: self.base,
            affinity,
        }
    }

    /// The extent as a position. As in Flutter, its affinity points into
    /// the selection when there is one.
    pub fn extent_position(self) -> TextPosition {
        let affinity = match self.base.cmp(&self.extent) {
            std::cmp::Ordering::Equal => self.affinity,
            std::cmp::Ordering::Less => TextAffinity::Upstream,
            std::cmp::Ordering::Greater => TextAffinity::Downstream,
        };
        TextPosition {
            offset: self.extent,
            affinity,
        }
    }

    /// The selection with its extent moved to `position`, Flutter's
    /// `extendTo`.
    pub fn extend_to(self, position: TextPosition) -> Self {
        Self {
            extent: position.offset,
            affinity: position.affinity,
            ..self
        }
    }

    /// The selection grown to include `position`, Flutter's `expandTo`.
    ///
    /// Nothing changes if `position` is already inside. Otherwise the end
    /// nearer to `position` moves to it. With `extent_at_index` the extent
    /// always ends up at `position`.
    pub fn expand_to(self, position: TextPosition, extent_at_index: bool) -> Self {
        let offset = position.offset;
        if offset >= self.start() && offset <= self.end() {
            return self;
        }
        let normalized = self.base <= self.extent;
        if offset <= self.start() {
            if extent_at_index {
                return Self {
                    base: self.end(),
                    extent: offset,
                    affinity: position.affinity,
                    ..self
                };
            }
            return Self {
                base: if normalized { self.end() } else { self.base },
                extent: offset,
                ..self
            };
        }
        if extent_at_index {
            return Self {
                base: self.start(),
                extent: offset,
                affinity: position.affinity,
                ..self
            };
        }
        Self {
            base: if normalized { self.base } else { self.start() },
            extent: offset,
            ..self
        }
    }

    /// Whether both ends are inside `text` and on code point boundaries.
    pub fn is_valid_for(self, text: &str) -> bool {
        TextRange::new(self.base, self.extent).is_valid_for(text)
    }

    /// Both ends clamped to `text` with [`clamp_offset`].
    pub fn clamped(self, text: &str) -> Self {
        Self {
            base: clamp_offset(text, self.base),
            extent: clamp_offset(text, self.extent),
            ..self
        }
    }

    /// The selection in UTF-16 code units of `text`.
    pub fn to_utf16(self, text: &str) -> Self {
        Self {
            base: utf8_to_utf16_offset(text, self.base),
            extent: utf8_to_utf16_offset(text, self.extent),
            ..self
        }
    }

    /// A selection given in UTF-16 code units of `text`, in UTF-8 bytes.
    pub fn from_utf16(self, text: &str) -> Self {
        Self {
            base: utf16_to_utf8_offset(text, self.base),
            extent: utf16_to_utf8_offset(text, self.extent),
            ..self
        }
    }
}

/// Moves `index` across the replacement of `range` by `inserted_len`
/// bytes, as Flutter's `TextEditingValue.replaced` does: offsets before the
/// range stay, offsets after it shift, and offsets inside it go to the end
/// of the replacement. An offset at the start of an empty range goes after
/// the insertion.
fn adjust_index(index: usize, range: TextRange, inserted_len: usize) -> usize {
    let added = if index <= range.start && index < range.end {
        0
    } else {
        inserted_len
    };
    let removed = index.clamp(range.start, range.end) - range.start;
    index + added - removed
}

/// The text, selection and composing region of an editable field, Flutter's
/// `TextEditingValue`.
///
/// Unlike Flutter, the selection is always a real one (Flutter allows an
/// invalid selection of -1 for an unfocused field), and "not composing" is
/// `None`. Use [`is_valid`](Self::is_valid) to check a value built by hand
/// and [`clamped`](Self::clamped) to repair one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextEditingValue {
    /// The text.
    pub text: String,
    /// The selection or caret.
    pub selection: TextSelection,
    /// The range an input method is still composing, if any. Never empty.
    pub composing: Option<TextRange>,
}

impl TextEditingValue {
    /// `text` with the caret at its end and nothing composing.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let len = text.len();
        Self {
            text,
            selection: TextSelection::collapsed(len),
            composing: None,
        }
    }

    /// Returns a copy with `selection`, clamped to the text.
    pub fn with_selection(mut self, selection: TextSelection) -> Self {
        self.selection = selection.clamped(&self.text);
        self
    }

    /// Returns a copy with `composing`, clamped to the text and normalized.
    /// An empty range means not composing.
    pub fn with_composing(mut self, composing: Option<TextRange>) -> Self {
        self.composing = normalize_composing(&self.text, composing);
        self
    }

    /// Whether the selection and the composing range are inside the text
    /// and on code point boundaries, and the composing range is normalized
    /// and not empty.
    pub fn is_valid(&self) -> bool {
        self.selection.is_valid_for(&self.text)
            && self
                .composing
                .is_none_or(|c| c.is_valid_for(&self.text) && c.start < c.end)
    }

    /// The value with its selection and composing range clamped to the
    /// text, the composing range normalized, and an empty one dropped.
    pub fn clamped(mut self) -> Self {
        self.clamp_in_place();
        self
    }

    /// [`clamped`](Self::clamped) in place.
    pub fn clamp_in_place(&mut self) {
        self.selection = self.selection.clamped(&self.text);
        self.composing = normalize_composing(&self.text, self.composing);
    }

    /// The selected text.
    pub fn selected_text(&self) -> &str {
        self.selection.range().text_inside(&self.text)
    }

    /// The text being composed, if any.
    pub fn composing_text(&self) -> Option<&str> {
        self.composing.map(|c| c.text_inside(&self.text))
    }

    /// Whether an input method is composing.
    pub fn is_composing(&self) -> bool {
        self.composing.is_some()
    }

    /// The value with `range` replaced by `replacement`, Flutter's
    /// `TextEditingValue.replaced`.
    ///
    /// The selection and composing range follow the edit: offsets before
    /// the range stay, offsets after it shift by the change in length, and
    /// offsets inside it move to the end of the replacement. The range is
    /// clamped and normalized first; the selection's affinity and direction
    /// are kept.
    pub fn replaced(&self, range: TextRange, replacement: &str) -> Self {
        let value = self.clone().clamped();
        let range = range.clamped(&value.text).normalized();
        let mut text = String::with_capacity(value.text.len() - range.len() + replacement.len());
        text.push_str(&value.text[..range.start]);
        text.push_str(replacement);
        text.push_str(&value.text[range.end..]);
        let adjust = |index| adjust_index(index, range, replacement.len());
        let selection = TextSelection {
            base: adjust(value.selection.base),
            extent: adjust(value.selection.extent),
            ..value.selection
        };
        let composing = value
            .composing
            .map(|c| TextRange::new(adjust(c.start), adjust(c.end)));
        Self {
            text,
            selection,
            composing: None,
        }
        .with_composing(composing)
    }
}

/// `composing` clamped to `text` and normalized, `None` when empty.
fn normalize_composing(text: &str, composing: Option<TextRange>) -> Option<TextRange> {
    composing
        .map(|c| c.clamped(text).normalized())
        .filter(|c| !c.is_collapsed())
}

/// One change an input method made to a [`TextEditingValue`], Flutter's
/// `TextEditingDelta` subclasses.
///
/// Every variant carries the text it was made against (`old_text`, kept for
/// diagnostics as in Flutter) and the selection and composing range after
/// the change. [`apply`](Self::apply) applies it to the value it is given,
/// clamping every offset, so a delta made against stale text cannot panic.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextEditingDelta {
    /// Text inserted at an offset, Flutter's `TextEditingDeltaInsertion`.
    Insertion {
        /// The text before the change.
        old_text: String,
        /// The inserted text.
        inserted: String,
        /// Where it was inserted.
        offset: usize,
        /// The selection after the change.
        selection: TextSelection,
        /// The composing range after the change.
        composing: Option<TextRange>,
    },
    /// A range deleted, Flutter's `TextEditingDeltaDeletion`.
    Deletion {
        /// The text before the change.
        old_text: String,
        /// The deleted range of `old_text`.
        deleted_range: TextRange,
        /// The selection after the change.
        selection: TextSelection,
        /// The composing range after the change.
        composing: Option<TextRange>,
    },
    /// A range replaced, Flutter's `TextEditingDeltaReplacement`.
    Replacement {
        /// The text before the change.
        old_text: String,
        /// The new text for the range.
        replacement: String,
        /// The replaced range of `old_text`.
        replaced_range: TextRange,
        /// The selection after the change.
        selection: TextSelection,
        /// The composing range after the change.
        composing: Option<TextRange>,
    },
    /// Only the selection or composing range changed, Flutter's
    /// `TextEditingDeltaNonTextUpdate`.
    NonTextUpdate {
        /// The text, unchanged.
        old_text: String,
        /// The new selection.
        selection: TextSelection,
        /// The new composing range.
        composing: Option<TextRange>,
    },
}

impl TextEditingDelta {
    /// The text the delta was made against.
    pub fn old_text(&self) -> &str {
        match self {
            Self::Insertion { old_text, .. }
            | Self::Deletion { old_text, .. }
            | Self::Replacement { old_text, .. }
            | Self::NonTextUpdate { old_text, .. } => old_text,
        }
    }

    /// The selection after the change.
    pub fn selection(&self) -> TextSelection {
        match self {
            Self::Insertion { selection, .. }
            | Self::Deletion { selection, .. }
            | Self::Replacement { selection, .. }
            | Self::NonTextUpdate { selection, .. } => *selection,
        }
    }

    /// The composing range after the change.
    pub fn composing(&self) -> Option<TextRange> {
        match self {
            Self::Insertion { composing, .. }
            | Self::Deletion { composing, .. }
            | Self::Replacement { composing, .. }
            | Self::NonTextUpdate { composing, .. } => *composing,
        }
    }

    /// `value` with this change applied: the text edited, then the delta's
    /// selection and composing range, all clamped to the new text.
    pub fn apply(&self, value: &TextEditingValue) -> TextEditingValue {
        let mut text = value.text.clone();
        match self {
            Self::Insertion { inserted, offset, .. } => {
                let offset = clamp_offset(&text, *offset);
                text.insert_str(offset, inserted);
            }
            Self::Deletion { deleted_range, .. } => {
                text.replace_range(deleted_range.clamped(&value.text).to_range(), "");
            }
            Self::Replacement {
                replacement,
                replaced_range,
                ..
            } => {
                text.replace_range(replaced_range.clamped(&value.text).to_range(), replacement);
            }
            Self::NonTextUpdate { .. } => {}
        }
        TextEditingValue {
            text,
            selection: self.selection(),
            composing: self.composing(),
        }
        .clamped()
    }

    /// The delta that turns `old` into `new`: the smallest single edit
    /// found from the common prefix and suffix of the two texts.
    pub fn between(old: &TextEditingValue, new: &TextEditingValue) -> Self {
        let new = new.clone().clamped();
        let old_text = old.text.clone();
        if old.text == new.text {
            return Self::NonTextUpdate {
                old_text,
                selection: new.selection,
                composing: new.composing,
            };
        }
        let prefix = common_prefix(&old.text, &new.text);
        let suffix = common_suffix(&old.text[prefix..], &new.text[prefix..]);
        let removed = TextRange::new(prefix, old.text.len() - suffix);
        let inserted = new.text[prefix..new.text.len() - suffix].to_owned();
        if removed.is_collapsed() {
            Self::Insertion {
                old_text,
                inserted,
                offset: prefix,
                selection: new.selection,
                composing: new.composing,
            }
        } else if inserted.is_empty() {
            Self::Deletion {
                old_text,
                deleted_range: removed,
                selection: new.selection,
                composing: new.composing,
            }
        } else {
            Self::Replacement {
                old_text,
                replacement: inserted,
                replaced_range: removed,
                selection: new.selection,
                composing: new.composing,
            }
        }
    }
}

/// The length in bytes of the longest common prefix of whole code points.
fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or_else(|| a.len().min(b.len()), |((i, _), _)| i)
}

/// The length in bytes of the longest common suffix of whole code points.
fn common_suffix(a: &str, b: &str) -> usize {
    let mut len = 0;
    for (x, y) in a.chars().rev().zip(b.chars().rev()) {
        if x != y {
            break;
        }
        len += x.len_utf8();
    }
    len
}
