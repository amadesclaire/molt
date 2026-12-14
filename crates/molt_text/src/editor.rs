//! Editing operations on a [`TextEditingValue`], the behavior behind
//! Flutter's default text editing shortcuts and intents
//! (`widgets/editable_text.dart`, `widgets/default_text_editing_shortcuts.dart`,
//! `services/text_boundary.dart`).

use std::ops::Range;
use std::time::Duration;

use molt_core::{Offset, Rect, TextDirection};

use crate::editing::{
    TextEditingDelta, TextEditingValue, TextRange, TextSelection, clamp_offset, hard_line_end,
    hard_line_start, is_grapheme_boundary, next_grapheme_boundary, next_word_end, previous_grapheme_boundary,
    previous_word_start, word_segment_at,
};
use crate::formatter::{TextInputFormatter, format_edit_update};
use crate::paragraph::{Paragraph, TextAffinity, TextPosition};
use crate::undo::UndoHistory;

/// The layout queries editing operations need, in the layout's own
/// coordinates (the top left of the text is the origin).
///
/// Implemented by [`Paragraph`] and by
/// [`RenderEditable`](crate::RenderEditable), which maps positions between
/// the real text and the bullets it shows for obscured text. The layout
/// must show the same text as the editor's value; results are clamped to
/// that text anyway, so a stale layout gives wrong positions, not panics.
pub trait EditingLayout {
    /// The base direction of the text.
    fn text_direction(&self) -> TextDirection;
    /// The zero-width caret rectangle for `position`.
    fn caret_rect(&self, position: TextPosition) -> Rect;
    /// The text position closest to `offset`.
    fn position_for_offset(&self, offset: Offset) -> TextPosition;
    /// The visual line holding the caret for `position`, without a final
    /// line break.
    fn line_boundary(&self, position: TextPosition) -> Range<usize>;
    /// The position closest to `x` on the line above, `None` on the first
    /// line.
    fn position_above(&self, position: TextPosition, x: f64) -> Option<TextPosition>;
    /// The position closest to `x` on the line below, `None` on the last
    /// line.
    fn position_below(&self, position: TextPosition, x: f64) -> Option<TextPosition>;
    /// One grapheme cluster to the right on screen.
    fn next_visual_position(&self, position: TextPosition) -> TextPosition;
    /// One grapheme cluster to the left on screen.
    fn previous_visual_position(&self, position: TextPosition) -> TextPosition;
    /// The next word boundary to the right on screen.
    fn next_visual_word_position(&self, position: TextPosition) -> TextPosition;
    /// The next word boundary to the left on screen.
    fn previous_visual_word_position(&self, position: TextPosition) -> TextPosition;
}

impl EditingLayout for Paragraph {
    fn text_direction(&self) -> TextDirection {
        self.paragraph_style().text_direction
    }

    fn caret_rect(&self, position: TextPosition) -> Rect {
        Paragraph::caret_rect(self, position)
    }

    fn position_for_offset(&self, offset: Offset) -> TextPosition {
        Paragraph::position_for_offset(self, offset)
    }

    fn line_boundary(&self, position: TextPosition) -> Range<usize> {
        Paragraph::line_boundary(self, position)
    }

    fn position_above(&self, position: TextPosition, x: f64) -> Option<TextPosition> {
        Paragraph::position_above(self, position, x)
    }

    fn position_below(&self, position: TextPosition, x: f64) -> Option<TextPosition> {
        Paragraph::position_below(self, position, x)
    }

    fn next_visual_position(&self, position: TextPosition) -> TextPosition {
        Paragraph::next_visual_position(self, position)
    }

    fn previous_visual_position(&self, position: TextPosition) -> TextPosition {
        Paragraph::previous_visual_position(self, position)
    }

    fn next_visual_word_position(&self, position: TextPosition) -> TextPosition {
        Paragraph::next_visual_word_position(self, position)
    }

    fn previous_visual_word_position(&self, position: TextPosition) -> TextPosition {
        Paragraph::previous_visual_word_position(self, position)
    }
}

/// An editable value plus the state editing needs between operations: the
/// column of a run of vertical moves and the undo history.
///
/// Operations follow Flutter's default text editing actions:
///
/// - Deleting with a selection deletes the selection. Otherwise
///   [`delete_backward`](Self::delete_backward) (backspace) and
///   [`delete_forward`](Self::delete_forward) remove a whole grapheme
///   cluster, so an emoji ZWJ sequence or a letter with combining marks goes
///   at once.
/// - Moving without `extend_selection` collapses a selection to its edge
///   on the side of the move (character moves) or moves from the extent
///   (word, line and document moves). With `extend_selection` the base
///   stays and the extent moves.
/// - Logical moves (`*_forward`, `*_backward`) need no layout. Visual moves
///   (`move_left`, `move_right`, `move_word_left`, `move_word_right`), line
///   moves and vertical moves take an [`EditingLayout`] showing the text.
/// - With [`obscured`](Self::obscured) set, word moves and word deletion go
///   to the start or end of the text, a word selection selects everything,
///   and copy and cut return nothing, as in Flutter's `obscureText` fields.
///
/// With [`read_only`](Self::read_only) set, every operation that would
/// change the text (typing, deleting, cutting, pasting, input method
/// composing, undo and redo) is refused and leaves the value as it is
/// (clamped); moving, selecting and copying still work, and
/// [`apply_delta`](Self::apply_delta) and
/// [`apply_formatted`](Self::apply_formatted) take only the new selection,
/// as Flutter's `EditableText` does for a `readOnly` field.
///
/// Text changes are not recorded in [`history`](Self::history) by
/// themselves: call [`record_history`](Self::record_history) after each
/// change (or once per event or frame), as Flutter's `UndoHistory` listens
/// to the controller.
#[derive(Clone, Debug, Default)]
pub struct TextEditor {
    /// The text, selection and composing range.
    pub value: TextEditingValue,
    /// Whether the field hides its text.
    pub obscured: bool,
    /// Whether the text cannot be changed. See the type docs.
    pub read_only: bool,
    /// The undo stack.
    pub history: UndoHistory,
    /// The caret x a run of vertical moves keeps, Flutter's
    /// `VerticalCaretMovementRun`.
    vertical_x: Option<f64>,
}

impl TextEditor {
    /// An editor showing `text` with the caret at its end.
    pub fn new(text: impl Into<String>) -> Self {
        Self::from_value(TextEditingValue::new(text))
    }

    /// An editor showing `value`, clamped.
    pub fn from_value(value: TextEditingValue) -> Self {
        Self {
            value: value.clamped(),
            ..Self::default()
        }
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.value.text
    }

    /// The selection.
    pub fn selection(&self) -> TextSelection {
        self.value.selection
    }

    /// Replaces the whole value, clamped. Ends any vertical move run.
    pub fn set_value(&mut self, value: TextEditingValue) {
        self.value = value.clamped();
        self.vertical_x = None;
    }

    /// Sets the selection, clamped. Ends any vertical move run.
    pub fn set_selection(&mut self, selection: TextSelection) {
        self.value.selection = selection.clamped(&self.value.text);
        self.vertical_x = None;
    }

    /// Clamps the value and ends any vertical move run, before an operation.
    fn begin(&mut self) {
        self.value.clamp_in_place();
        self.vertical_x = None;
    }

    /// Starts an operation that changes the text. Returns false, after
    /// clamping, when the editor is read only.
    fn begin_edit(&mut self) -> bool {
        self.begin();
        !self.read_only
    }

    fn len(&self) -> usize {
        self.value.text.len()
    }

    fn extent(&self) -> TextPosition {
        self.value.selection.extent_position()
    }

    /// Moves the extent to `target` (clamped), keeping the base when
    /// `extend` is set and collapsing otherwise.
    fn move_extent(&mut self, target: TextPosition, extend: bool) {
        let target = TextPosition {
            offset: clamp_offset(&self.value.text, target.offset),
            affinity: target.affinity,
        };
        self.value.selection = if extend {
            self.value.selection.extend_to(target)
        } else {
            TextSelection::from_position(target)
        };
    }

    /// Replaces `range` with `text` and puts a caret after the inserted
    /// text. Keeps the composing range as `replaced` moves it.
    fn replace_and_collapse(&mut self, range: TextRange, text: &str) {
        let range = range.clamped(&self.value.text).normalized();
        let mut value = self.value.replaced(range, text);
        value.selection = TextSelection::collapsed(range.start + text.len());
        self.value = value;
    }

    /// Deletes `range` and puts the caret where it was.
    fn delete_range(&mut self, range: TextRange) {
        let range = range.clamped(&self.value.text).normalized();
        if range.is_collapsed() {
            return;
        }
        let mut value = self.value.replaced(range, "");
        value.selection = TextSelection::collapsed(range.start);
        self.value = value;
    }

    // Typing and deleting.

    /// Replaces the selection with `text` and puts the caret after it, as
    /// typing or pasting does. Clears the composing range.
    pub fn insert_text(&mut self, text: &str) {
        if !self.begin_edit() {
            return;
        }
        self.replace_and_collapse(self.value.selection.range(), text);
        self.value.composing = None;
    }

    /// Deletes the selection. Does nothing for a caret.
    pub fn delete_selection(&mut self) {
        if !self.begin_edit() {
            return;
        }
        self.delete_range(self.value.selection.range());
    }

    /// Deletes until `target` from the caret, or the selection if there is
    /// one.
    fn delete_to(&mut self, target: impl FnOnce(&Self, usize) -> usize) {
        if !self.begin_edit() {
            return;
        }
        let selection = self.value.selection;
        if !selection.is_collapsed() {
            self.delete_range(selection.range());
            return;
        }
        let caret = selection.extent;
        let to = clamp_offset(&self.value.text, target(self, caret));
        self.delete_range(TextRange::new(caret.min(to), caret.max(to)));
    }

    /// Backspace: deletes the selection, or the grapheme cluster before the
    /// caret (Flutter's `DeleteCharacterIntent(forward: false)`).
    pub fn delete_backward(&mut self) {
        self.delete_grapheme(false);
    }

    /// Delete: deletes the selection, or the grapheme cluster after the
    /// caret.
    pub fn delete_forward(&mut self) {
        self.delete_grapheme(true);
    }

    /// Deletes the selection, or one grapheme cluster next to the caret. A
    /// caret inside a cluster (set from outside) deletes that whole
    /// cluster, so no broken sequence is left behind.
    fn delete_grapheme(&mut self, forward: bool) {
        if !self.begin_edit() {
            return;
        }
        let selection = self.value.selection;
        if !selection.is_collapsed() {
            self.delete_range(selection.range());
            return;
        }
        let text = &self.value.text;
        let caret = selection.extent;
        let range = if !is_grapheme_boundary(text, caret) {
            TextRange::new(
                previous_grapheme_boundary(text, caret),
                next_grapheme_boundary(text, caret),
            )
        } else if forward {
            TextRange::new(caret, next_grapheme_boundary(text, caret))
        } else {
            TextRange::new(previous_grapheme_boundary(text, caret), caret)
        };
        self.delete_range(range);
    }

    /// Deletes the selection, or back to the start of the word before the
    /// caret, whitespace included (Flutter's
    /// `DeleteToNextWordBoundaryIntent(forward: false)`).
    pub fn delete_word_backward(&mut self) {
        self.delete_to(|e, caret| {
            if e.obscured {
                0
            } else {
                previous_word_start(&e.value.text, caret)
            }
        });
    }

    /// Deletes the selection, or forward to the end of the word after the
    /// caret, whitespace included.
    pub fn delete_word_forward(&mut self) {
        self.delete_to(|e, caret| {
            if e.obscured {
                e.len()
            } else {
                next_word_end(&e.value.text, caret)
            }
        });
    }

    /// Deletes the selection, or back to the start of the visual line
    /// (Flutter's `DeleteToLineBreakIntent(forward: false)`). At the start
    /// of a line, deletes the line break before it instead.
    pub fn delete_to_line_start(&mut self, layout: &impl EditingLayout) {
        let line = layout.line_boundary(self.extent());
        self.delete_to(|e, caret| {
            if line.start < caret {
                line.start
            } else {
                previous_grapheme_boundary(&e.value.text, caret)
            }
        });
    }

    /// Deletes the selection, or forward to the end of the visual line. At
    /// the end of a line, deletes the line break after it instead.
    pub fn delete_to_line_end(&mut self, layout: &impl EditingLayout) {
        let line = layout.line_boundary(self.extent());
        self.delete_to(|e, caret| {
            if line.end > caret {
                line.end
            } else {
                next_grapheme_boundary(&e.value.text, caret)
            }
        });
    }

    // Moving by character.

    /// Moves one grapheme cluster back in logical order. Without
    /// `extend_selection`, a selection collapses to its start instead.
    pub fn move_backward(&mut self, extend_selection: bool) {
        self.begin();
        let selection = self.value.selection;
        if !extend_selection && !selection.is_collapsed() {
            self.move_extent(TextPosition::new(selection.start()), false);
            return;
        }
        let target = previous_grapheme_boundary(&self.value.text, selection.extent);
        self.move_extent(TextPosition::new(target), extend_selection);
    }

    /// Moves one grapheme cluster forward in logical order. Without
    /// `extend_selection`, a selection collapses to its end instead.
    pub fn move_forward(&mut self, extend_selection: bool) {
        self.begin();
        let selection = self.value.selection;
        if !extend_selection && !selection.is_collapsed() {
            self.move_extent(TextPosition::upstream(selection.end()), false);
            return;
        }
        let target = next_grapheme_boundary(&self.value.text, selection.extent);
        self.move_extent(TextPosition::new(target), extend_selection);
    }

    /// The edge of the selection that is further left (`left`) or right on
    /// screen.
    fn visual_edge(&self, layout: &impl EditingLayout, left: bool) -> TextPosition {
        let selection = self.value.selection;
        let start = TextPosition::new(selection.start());
        let end = TextPosition::upstream(selection.end());
        let start_x = layout.caret_rect(start).left;
        let end_x = layout.caret_rect(end).left;
        if (start_x <= end_x) == left { start } else { end }
    }

    /// Arrow left: moves one grapheme cluster left on screen, which is
    /// backward in left-to-right text and forward in right-to-left text.
    /// Without `extend_selection`, a selection collapses to its left edge.
    pub fn move_left(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.begin();
        if !extend_selection && !self.value.selection.is_collapsed() {
            let edge = self.visual_edge(layout, true);
            self.move_extent(edge, false);
            return;
        }
        let target = layout.previous_visual_position(self.extent());
        self.move_extent(target, extend_selection);
    }

    /// Arrow right: moves one grapheme cluster right on screen. Without
    /// `extend_selection`, a selection collapses to its right edge.
    pub fn move_right(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.begin();
        if !extend_selection && !self.value.selection.is_collapsed() {
            let edge = self.visual_edge(layout, false);
            self.move_extent(edge, false);
            return;
        }
        let target = layout.next_visual_position(self.extent());
        self.move_extent(target, extend_selection);
    }

    // Moving by word.

    /// Moves to the start of the previous word in logical order, skipping
    /// whitespace (to the start of the text when obscured).
    pub fn move_word_backward(&mut self, extend_selection: bool) {
        self.begin();
        let target = if self.obscured {
            0
        } else {
            previous_word_start(&self.value.text, self.value.selection.extent)
        };
        self.move_extent(TextPosition::new(target), extend_selection);
    }

    /// Moves to the end of the next word in logical order, skipping
    /// whitespace (to the end of the text when obscured).
    pub fn move_word_forward(&mut self, extend_selection: bool) {
        self.begin();
        let target = if self.obscured {
            self.len()
        } else {
            next_word_end(&self.value.text, self.value.selection.extent)
        };
        self.move_extent(TextPosition::upstream(target), extend_selection);
    }

    /// Moves to the next word boundary to the left on screen.
    pub fn move_word_left(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.begin();
        if self.obscured {
            let target = self.document_edge(layout, true);
            self.move_extent(target, extend_selection);
            return;
        }
        let target = layout.previous_visual_word_position(self.extent());
        self.move_extent(target, extend_selection);
    }

    /// Moves to the next word boundary to the right on screen.
    pub fn move_word_right(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.begin();
        if self.obscured {
            let target = self.document_edge(layout, false);
            self.move_extent(target, extend_selection);
            return;
        }
        let target = layout.next_visual_word_position(self.extent());
        self.move_extent(target, extend_selection);
    }

    /// The start or end of the text, whichever is on the `left` side for
    /// the layout's direction.
    fn document_edge(&self, layout: &impl EditingLayout, left: bool) -> TextPosition {
        let at_start = left == (layout.text_direction() == TextDirection::Ltr);
        if at_start {
            TextPosition::new(0)
        } else {
            TextPosition::new(self.len())
        }
    }

    // Moving by line.

    /// Arrow up: moves to the line above, keeping the caret's column across
    /// a run of vertical moves. On the first line, moves to the start of
    /// the text.
    pub fn move_up(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.move_vertically(layout, extend_selection, false);
    }

    /// Arrow down: moves to the line below, keeping the caret's column
    /// across a run of vertical moves. On the last line, moves to the end
    /// of the text.
    pub fn move_down(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.move_vertically(layout, extend_selection, true);
    }

    fn move_vertically(&mut self, layout: &impl EditingLayout, extend_selection: bool, down: bool) {
        let x = self.vertical_x;
        self.begin();
        let extent = self.extent();
        let x = x.unwrap_or_else(|| layout.caret_rect(extent).left);
        let target = if down {
            layout
                .position_below(extent, x)
                .unwrap_or(TextPosition::new(self.len()))
        } else {
            layout.position_above(extent, x).unwrap_or(TextPosition::new(0))
        };
        self.move_extent(target, extend_selection);
        self.vertical_x = Some(x);
    }

    /// Moves to the start of the visual line.
    pub fn move_to_line_start(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.begin();
        let line = layout.line_boundary(self.extent());
        self.move_extent(TextPosition::new(line.start), extend_selection);
    }

    /// Moves to the end of the visual line. At a soft wrap the caret stays
    /// at the end of this line (upstream) rather than the start of the
    /// next.
    pub fn move_to_line_end(&mut self, layout: &impl EditingLayout, extend_selection: bool) {
        self.begin();
        let line = layout.line_boundary(self.extent());
        let soft_wrap = line.end < self.len() && !self.value.text[line.end..].starts_with(['\n', '\r']);
        let target = if soft_wrap && line.end > line.start {
            TextPosition::upstream(line.end)
        } else {
            TextPosition::new(line.end)
        };
        self.move_extent(target, extend_selection);
    }

    /// Moves to the start of the text.
    pub fn move_to_document_start(&mut self, extend_selection: bool) {
        self.begin();
        self.move_extent(TextPosition::new(0), extend_selection);
    }

    /// Moves to the end of the text.
    pub fn move_to_document_end(&mut self, extend_selection: bool) {
        self.begin();
        let len = self.len();
        self.move_extent(TextPosition::new(len), extend_selection);
    }

    /// Moves the caret to the text position under `offset` in the layout,
    /// as a tap does, or extends the selection there.
    pub fn move_to_point(&mut self, layout: &impl EditingLayout, offset: Offset, extend_selection: bool) {
        self.begin();
        let target = layout.position_for_offset(offset);
        self.move_extent(target, extend_selection);
    }

    /// Moves to the start of the hard line (paragraph) holding the extent,
    /// just after the previous line break. Already there, moves on to the
    /// start of the previous paragraph, as Flutter's
    /// `ExtendSelectionToNextParagraphBoundaryIntent(forward: false)` does.
    pub fn move_to_paragraph_start(&mut self, extend_selection: bool) {
        self.begin();
        let text = &self.value.text;
        let extent = self.value.selection.extent;
        let mut target = hard_line_start(text, extent);
        if target == extent && extent > 0 {
            target = hard_line_start(text, previous_grapheme_boundary(text, extent));
        }
        self.move_extent(TextPosition::new(target), extend_selection);
    }

    /// Moves to the end of the hard line (paragraph) holding the extent,
    /// just before its line break. Already there, moves on to the end of
    /// the next paragraph.
    ///
    /// Flutter's paragraph boundary puts the caret after the line break,
    /// at the start of the next paragraph; molt stops before it, as native
    /// macOS text fields do for option-down.
    pub fn move_to_paragraph_end(&mut self, extend_selection: bool) {
        self.begin();
        let text = &self.value.text;
        let extent = self.value.selection.extent;
        let mut target = hard_line_end(text, extent);
        if target == extent && extent < text.len() {
            target = hard_line_end(text, next_grapheme_boundary(text, extent));
        }
        self.move_extent(TextPosition::new(target), extend_selection);
    }

    // Gestures (Flutter's `TextSelectionGestureDetectorBuilder` calls
    // these on `RenderEditable`).

    /// Selects from the text position under `from` to the one under `to`
    /// (a caret at `from` without `to`), Flutter's `selectPositionAt`, as a
    /// tap or a drag does. Points are in the layout's coordinates.
    pub fn select_position_at(&mut self, layout: &impl EditingLayout, from: Offset, to: Option<Offset>) {
        self.begin();
        self.value.selection = selection_at_points(layout, from, to).clamped(&self.value.text);
    }

    /// Puts a caret at the edge of the word under `point` nearer to it,
    /// Flutter's `selectWordEdge`, as a tap on iOS does.
    pub fn select_word_edge(&mut self, layout: &impl EditingLayout, point: Offset) {
        self.begin();
        let position = layout.position_for_offset(point);
        self.value.selection = word_edge_selection(&self.value.text, position).clamped(&self.value.text);
    }

    /// Selects the words under `from` and `to` and everything between,
    /// Flutter's `selectWordsInRange`, as a long press or a drag after a
    /// double tap does (the drag passes where it started as `from`).
    pub fn select_words_in_range(&mut self, layout: &impl EditingLayout, from: Offset, to: Option<Offset>) {
        self.begin();
        let selection = words_in_range_selection(&self.value.text, self.obscured, layout, from, to);
        self.value.selection = selection.clamped(&self.value.text);
    }

    // Selecting.

    /// Selects all the text.
    pub fn select_all(&mut self) {
        self.begin();
        self.value.selection = TextSelection::new(0, self.len());
    }

    /// Selects the word at `offset`: a word, a run of whitespace, or a
    /// punctuation character (Unicode word segments), as a double tap does.
    /// Selects everything when obscured.
    pub fn select_word_at(&mut self, offset: usize) {
        self.begin();
        if self.obscured {
            self.value.selection = TextSelection::new(0, self.len());
            return;
        }
        let word = word_segment_at(&self.value.text, offset);
        self.value.selection = TextSelection::new(word.start, word.end);
    }

    /// Selects the visual line holding `offset`, without its line break.
    pub fn select_line_at(&mut self, layout: &impl EditingLayout, offset: usize) {
        self.begin();
        let offset = clamp_offset(&self.value.text, offset);
        let line = layout.line_boundary(TextPosition::new(offset));
        self.value.selection = TextSelection::new(line.start, line.end).clamped(&self.value.text);
    }

    /// Collapses the selection to its extent.
    pub fn collapse(&mut self) {
        self.begin();
        let extent = self.extent();
        self.value.selection = TextSelection::from_position(extent);
    }

    // Clipboard.

    /// The selected text, for the clipboard. `None` for a caret or when
    /// obscured.
    pub fn copy(&self) -> Option<String> {
        let selection = self.value.selection.clamped(&self.value.text);
        if self.obscured || selection.is_collapsed() {
            return None;
        }
        Some(selection.range().text_inside(&self.value.text).to_owned())
    }

    /// Removes the selected text and returns it, for the clipboard. `None`,
    /// changing only the clamping of the value, for a caret, when obscured
    /// or when read only.
    pub fn cut(&mut self) -> Option<String> {
        if !self.begin_edit() {
            return None;
        }
        let text = self.copy()?;
        self.delete_selection();
        Some(text)
    }

    /// Replaces the selection with `text`, caret after it.
    pub fn paste(&mut self, text: &str) {
        self.insert_text(text);
    }

    // Input methods.

    /// Replaces the composing text (or the selection, when not composing)
    /// with `text` and marks it as composing, as an input method's preedit
    /// update does. The caret goes to byte `cursor` inside `text` (clamped),
    /// or after it. An empty `text` ends composing.
    pub fn set_composing_text(&mut self, text: &str, cursor: Option<usize>) {
        if !self.begin_edit() {
            return;
        }
        let range = self
            .value
            .composing
            .unwrap_or_else(|| self.value.selection.range());
        let range = range.clamped(&self.value.text).normalized();
        self.replace_and_collapse(range, text);
        self.value.composing = if text.is_empty() {
            None
        } else {
            Some(TextRange::new(range.start, range.start + text.len()))
        };
        let caret = range.start + cursor.map_or(text.len(), |c| clamp_offset(text, c));
        self.value.selection = TextSelection::collapsed(caret);
    }

    /// Marks `region` of the existing text as composing (clamped), or ends
    /// composing with `None`, as Android input methods do.
    pub fn set_composing_region(&mut self, region: Option<TextRange>) {
        if !self.begin_edit() {
            return;
        }
        self.value = std::mem::take(&mut self.value).with_composing(region);
    }

    /// Keeps the composing text as it is and ends composing.
    pub fn commit_composing(&mut self) {
        self.begin();
        self.value.composing = None;
    }

    /// Replaces the composing text (or the selection, when not composing)
    /// with the final `text`, puts the caret after it and ends composing.
    pub fn commit_text(&mut self, text: &str) {
        if !self.begin_edit() {
            return;
        }
        let range = self
            .value
            .composing
            .unwrap_or_else(|| self.value.selection.range());
        self.replace_and_collapse(range, text);
        self.value.composing = None;
    }

    /// Removes the composing text and ends composing, as cancelling an
    /// input method's preedit does. The caret goes where the text was.
    pub fn clear_composing(&mut self) {
        if !self.begin_edit() {
            return;
        }
        if let Some(range) = self.value.composing.take() {
            self.delete_range(range);
        }
    }

    /// Applies an input method's change.
    pub fn apply_delta(&mut self, delta: &TextEditingDelta) {
        if !self.begin_edit() {
            self.value.selection = delta.selection().clamped(&self.value.text);
            return;
        }
        self.value = delta.apply(&self.value);
    }

    /// Takes `new_value` as the result of an edit, passing it through
    /// `formatters` first when its text differs from the current text, as
    /// Flutter's `EditableText` does.
    pub fn apply_formatted(&mut self, new_value: TextEditingValue, formatters: &[&dyn TextInputFormatter]) {
        if !self.begin_edit() {
            self.value.selection = new_value.selection.clamped(&self.value.text);
            return;
        }
        let new_value = new_value.clamped();
        self.value = if formatters.is_empty() || new_value.text == self.value.text {
            new_value
        } else {
            format_edit_update(formatters, &self.value, &new_value).clamped()
        };
    }

    // Undo.

    /// Records the current value in the undo history at time `now`.
    pub fn record_history(&mut self, now: Duration) {
        self.history.record(&self.value, now);
    }

    /// Undoes the last step. Returns whether the value changed (never when
    /// read only).
    pub fn undo(&mut self, now: Duration) -> bool {
        self.restore(|history| history.undo(now))
    }

    /// Redoes the last undone step. Returns whether the value changed.
    pub fn redo(&mut self, now: Duration) -> bool {
        self.restore(|history| history.redo(now))
    }

    fn restore(&mut self, step: impl FnOnce(&mut UndoHistory) -> Option<TextEditingValue>) -> bool {
        self.vertical_x = None;
        if self.read_only {
            return false;
        }
        match step(&mut self.history) {
            Some(value) if value != self.value => {
                self.value = value.clamped();
                true
            }
            _ => false,
        }
    }
}

/// The word at `position`, as `dart:ui`'s `Paragraph.getWordBoundary`
/// finds it: an upstream position looks at the character before it.
pub(crate) fn word_boundary_at(text: &str, position: TextPosition) -> Range<usize> {
    let offset = match position.affinity {
        TextAffinity::Upstream => clamp_offset(text, position.offset.saturating_sub(1)),
        TextAffinity::Downstream => clamp_offset(text, position.offset),
    };
    word_segment_at(text, offset)
}

/// Flutter's `RenderEditable.getWordAtOffset` (the non-mobile branch): a
/// caret at the end past the text, everything when obscured, else the word.
pub(crate) fn word_at_position(text: &str, obscured: bool, position: TextPosition) -> TextSelection {
    if position.offset >= text.len() {
        return TextSelection::from_position(TextPosition::upstream(text.len()));
    }
    if obscured {
        return TextSelection::new(0, text.len());
    }
    let word = word_boundary_at(text, position);
    TextSelection::new(word.start, word.end)
}

/// Flutter's `selectPositionAt`.
pub(crate) fn selection_at_points(
    layout: &impl EditingLayout,
    from: Offset,
    to: Option<Offset>,
) -> TextSelection {
    let from = layout.position_for_offset(from);
    let extent = to.map_or(from.offset, |to| layout.position_for_offset(to).offset);
    TextSelection::new(from.offset, extent).with_affinity(from.affinity)
}

/// Flutter's `selectWordEdge`.
pub(crate) fn word_edge_selection(text: &str, position: TextPosition) -> TextSelection {
    let word = word_boundary_at(text, position);
    if position.offset <= word.start {
        TextSelection::collapsed(word.start)
    } else {
        TextSelection::from_position(TextPosition::upstream(word.end))
    }
}

/// Flutter's `selectWordsInRange`.
pub(crate) fn words_in_range_selection(
    text: &str,
    obscured: bool,
    layout: &impl EditingLayout,
    from: Offset,
    to: Option<Offset>,
) -> TextSelection {
    let from_position = layout.position_for_offset(from);
    let from_word = word_at_position(text, obscured, from_position);
    let to_position = to.map_or(from_position, |to| layout.position_for_offset(to));
    let to_word = if to_position == from_position {
        from_word
    } else {
        word_at_position(text, obscured, to_position)
    };
    let before = from_word.start() < to_word.end();
    TextSelection::new(
        if before { from_word.base } else { from_word.extent },
        if before { to_word.extent } else { to_word.base },
    )
    .with_affinity(from_word.affinity)
}
