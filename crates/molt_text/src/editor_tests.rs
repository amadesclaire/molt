//! Paragraph editing queries and [`TextEditor`] operations against the
//! bundled Noto Sans at the default 14 px.

use molt_core::{Offset, Rect};

use super::*;

/// Noto Sans line height at 14 px: (1069 + 293) / 1000 * 14.
const LINE: f64 = 19.068;

/// Three hard lines, the middle one short. Lines are 0..16, 16..19, 19..34.
const THREE_LINES: &str = "first long line\nab\nthird long line";

/// "a", a family ZWJ sequence, "b", a space, "e" with two combining marks,
/// "x". Grapheme boundaries: 0, 1, 19, 20, 21, 26, 27.
const CLUSTERS: &str = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b e\u{301}\u{302}x";
const CLUSTER_BOUNDARIES: [usize; 7] = [0, 1, 19, 20, 21, 26, 27];

/// Wraps at 80 px into "The quick " (0..10), "brown fox " (10..20) and
/// "jumps" (20..25).
const WRAPPING: &str = "The quick brown fox jumps";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3
}

fn assert_rect(actual: Rect, expected: (f64, f64, f64, f64)) {
    let (l, t, r, b) = expected;
    assert!(
        close(actual.left, l) && close(actual.top, t) && close(actual.right, r) && close(actual.bottom, b),
        "{actual:?} != {expected:?}"
    );
}

fn laid_out(text: &str, width: f64) -> Paragraph {
    laid_out_with(text, width, &ParagraphStyle::new())
}

fn laid_out_with(text: &str, width: f64, style: &ParagraphStyle) -> Paragraph {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(&TextSpan::text(text), style, &TextStyle::new());
    p.layout(&mut fonts, width);
    p
}

fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut out = vec![0];
    let mut offset = 0;
    while offset < text.len() {
        offset = next_grapheme_boundary(text, offset);
        out.push(offset);
    }
    out
}

fn editor_at(text: &str, selection: TextSelection) -> TextEditor {
    let mut e = TextEditor::new(text);
    e.set_selection(selection);
    e
}

fn caret(e: &TextEditor) -> usize {
    assert!(e.selection().is_collapsed(), "{:?}", e.selection());
    e.selection().extent
}

fn sel(e: &TextEditor) -> (usize, usize) {
    (e.selection().base, e.selection().extent)
}

// Paragraph queries.

#[test]
fn caret_rects_at_start_middle_end() {
    let p = laid_out("Hello world", f64::INFINITY);
    assert_rect(p.caret_rect(TextPosition::new(0)), (0.0, 0.0, 0.0, LINE));
    assert_rect(p.caret_rect(TextPosition::new(5)), (33.964, 0.0, 33.964, LINE));
    assert_rect(p.caret_rect(TextPosition::new(11)), (75.082, 0.0, 75.082, LINE));
    assert!(close(p.offset_for_caret(TextPosition::new(5)).dx, 33.964));
}

#[test]
fn caret_rect_on_empty_paragraph_and_after_trailing_newline() {
    let empty = laid_out("", f64::INFINITY);
    assert_rect(empty.caret_rect(TextPosition::new(0)), (0.0, 0.0, 0.0, LINE));
    assert_rect(empty.caret_rect(TextPosition::new(7)), (0.0, 0.0, 0.0, LINE));
    let p = laid_out("ab\n", f64::INFINITY);
    assert_eq!(p.line_count(), 2);
    // Before the newline: end of the first line.
    assert_rect(p.caret_rect(TextPosition::new(2)), (16.464, 0.0, 16.464, LINE));
    // After it: start of the empty second line.
    assert_rect(p.caret_rect(TextPosition::new(3)), (0.0, LINE, 0.0, 2.0 * LINE));
    assert_eq!(p.line_index_for_position(TextPosition::new(3)), Some(1));
    assert_eq!(p.line_boundary(TextPosition::new(3)), 3..3);
}

#[test]
fn position_for_offset_round_trips_every_grapheme_boundary() {
    let text = "Caf\u{e9} au lait\ne\u{301}t\u{e9} \u{1F44D}\u{1F3FD} ok\n\nend";
    let p = laid_out(text, f64::INFINITY);
    assert_eq!(p.line_count(), 4);
    let boundaries = grapheme_boundaries(text);
    for &offset in &boundaries {
        for position in [TextPosition::new(offset), TextPosition::upstream(offset)] {
            let rect = p.caret_rect(position);
            let back = p.position_for_offset(Offset::new(rect.left, rect.center().dy));
            assert_eq!(back.offset, offset, "{position:?} at {rect:?}");
        }
    }
    // And no point ever maps inside a cluster.
    for y in [5.0, 25.0, 45.0, 65.0] {
        for x in 0..120 {
            let position = p.position_for_offset(Offset::new(f64::from(x), y));
            assert!(boundaries.contains(&position.offset), "{x},{y} -> {position:?}");
        }
    }
}

#[test]
fn text_boxes_across_a_wrap_one_per_line() {
    let p = laid_out(WRAPPING, 80.0);
    assert_eq!(p.line_count(), 3);
    let boxes = p.text_boxes_for_range(4, 20);
    assert_eq!(boxes.len(), 2);
    assert_rect(boxes[0].rect, (27.972, 0.0, 66.682, LINE));
    assert_rect(boxes[1].rect, (0.0, LINE, 69.650, 2.0 * LINE));
    assert!(boxes.iter().all(|b| b.direction == TextDirection::Ltr));
    // The same rectangles as boxes_for_range.
    let rects: Vec<Rect> = boxes.iter().map(|b| b.rect).collect();
    assert_eq!(rects, p.boxes_for_range(4, 20));
    // All the text: one box per line.
    let all = p.text_boxes_for_range(0, WRAPPING.len());
    assert_eq!(all.len(), 3);
    for (i, b) in all.iter().enumerate() {
        assert!(
            close(b.rect.top, LINE * f64::from(u8::try_from(i).unwrap())),
            "{b:?}"
        );
    }
    assert!(p.text_boxes_for_range(5, 5).is_empty());
    assert!(p.text_boxes_for_range(9, 3).is_empty());
}

#[test]
fn text_boxes_report_direction_runs() {
    let p = laid_out("abc \u{5d0}\u{5d1}\u{5d2} def", f64::INFINITY);
    let boxes = p.text_boxes_for_range(0, p.text().len());
    let directions: Vec<TextDirection> = boxes.iter().map(|b| b.direction).collect();
    assert_eq!(
        directions,
        [TextDirection::Ltr, TextDirection::Rtl, TextDirection::Ltr]
    );
    assert_rect(boxes[0].rect, (0.0, 0.0, 26.824, LINE));
    assert_rect(boxes[1].rect, (26.824, 0.0, 52.024, LINE));
    assert_rect(boxes[2].rect, (52.024, 0.0, 76.986, LINE));
    // Only the second Hebrew letter: inside the right-to-left run.
    let one = p.text_boxes_for_range(6, 8);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].direction, TextDirection::Rtl);
    assert_rect(one[0].rect, (35.224, 0.0, 43.624, LINE));
}

#[test]
fn visual_moves_follow_screen_order_through_rtl_text() {
    // "abc " (0..4), three Hebrew letters (4..10, shown right to left),
    // " def" (10..14).
    let p = laid_out("abc \u{5d0}\u{5d1}\u{5d2} def", f64::INFINITY);
    let mut position = TextPosition::new(0);
    let mut offsets = vec![0];
    let mut xs = vec![0.0];
    for _ in 0..13 {
        position = p.next_visual_position(position);
        offsets.push(position.offset);
        xs.push(p.caret_rect(position).left);
    }
    // Inside the Hebrew run, moving right walks the offsets backward.
    assert_eq!(offsets, [0, 1, 2, 3, 4, 8, 6, 4, 11, 12, 13, 14, 14, 14]);
    assert!(xs.windows(2).all(|w| w[1] >= w[0]), "{xs:?}");
    // And left walks back over the same caret spots.
    let mut back = vec![position.offset];
    for _ in 0..11 {
        position = p.previous_visual_position(position);
        back.push(position.offset);
    }
    // Going left, the spots at the run's edges are reported with the
    // logical offset on the run's side (10 instead of 4).
    assert_eq!(back, [14, 13, 12, 11, 10, 6, 8, 10, 3, 2, 1, 0]);
}

#[test]
fn word_boundary_with_punctuation() {
    let text = "Hello, world! It's 3.14 o'clock";
    let p = laid_out(text, f64::INFINITY);
    let cases = [
        (0, 0..5),
        (3, 0..5),
        (5, 5..6),
        (6, 6..7),
        (7, 7..12),
        (12, 12..13),
        (16, 14..18),
        (21, 19..23),
        (24, 24..31),
    ];
    for (offset, expected) in cases {
        assert_eq!(p.word_boundary(TextPosition::new(offset)), expected, "{offset}");
        assert_eq!(word_segment_at(text, offset), expected, "{offset}");
    }
}

#[test]
fn line_boundaries_hard_and_soft() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    assert_eq!(p.line_boundary(TextPosition::new(0)), 0..15);
    assert_eq!(p.line_boundary(TextPosition::new(15)), 0..15);
    assert_eq!(p.line_boundary(TextPosition::new(16)), 16..18);
    assert_eq!(p.line_boundary(TextPosition::new(34)), 19..34);
    let wrapped = laid_out(WRAPPING, 80.0);
    // At the soft break, upstream is the end of the first line.
    assert_eq!(wrapped.line_boundary(TextPosition::upstream(10)), 0..10);
    assert_eq!(wrapped.line_boundary(TextPosition::new(10)), 10..20);
    assert_eq!(
        wrapped.line_index_for_position(TextPosition::upstream(10)),
        Some(0)
    );
    assert_eq!(wrapped.line_index_for_position(TextPosition::new(10)), Some(1));
    assert_rect(
        wrapped.caret_rect(TextPosition::upstream(10)),
        (66.682, 0.0, 66.682, LINE),
    );
}

#[test]
fn position_above_and_below() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let x = p.caret_rect(TextPosition::new(9)).left;
    assert!(close(x, 50.344));
    assert_eq!(p.position_above(TextPosition::new(9), x), None);
    let below = p.position_below(TextPosition::new(9), x);
    assert_eq!(below.map(|b| b.offset), Some(18));
    assert_eq!(
        p.position_below(TextPosition::new(18), x).map(|b| b.offset),
        Some(27)
    );
    assert_eq!(p.position_below(TextPosition::new(27), x), None);
    assert_eq!(
        p.position_above(TextPosition::new(27), x).map(|b| b.offset),
        Some(18)
    );
}

#[test]
fn queries_never_panic_on_bad_offsets() {
    let p = laid_out(CLUSTERS, f64::INFINITY);
    let unlaid = Paragraph::new(
        &TextSpan::text(CLUSTERS),
        &ParagraphStyle::new(),
        &TextStyle::new(),
    );
    for q in [&p, &unlaid] {
        for offset in [2, 5, 6, 22, 27, 28, 999, usize::MAX] {
            for position in [TextPosition::new(offset), TextPosition::upstream(offset)] {
                let _ = q.caret_rect(position);
                let _ = q.line_boundary(position);
                let _ = q.word_boundary(position);
                let _ = q.line_index_for_position(position);
                let n = q.next_visual_position(position);
                let v = q.previous_visual_position(position);
                let w = q.next_visual_word_position(position);
                let pw = q.previous_visual_word_position(position);
                let _ = q.position_above(position, 10.0);
                let _ = q.position_below(position, 10.0);
                for result in [n, v, w, pw] {
                    assert!(result.offset <= CLUSTERS.len());
                    assert!(CLUSTERS.is_char_boundary(result.offset));
                }
            }
            let _ = q.text_boxes_for_range(offset, 3);
            let _ = q.text_boxes_for_range(1, offset);
            let _ = q.boxes_for_range(offset, offset.saturating_add(4));
            assert!(q.next_grapheme_boundary(offset) <= CLUSTERS.len());
            assert!(q.previous_grapheme_boundary(offset) <= CLUSTERS.len());
        }
        let _ = q.position_for_offset(Offset::new(f64::NAN, f64::INFINITY));
        let _ = q.position_for_offset(Offset::new(-1e9, -1e9));
    }
    // Caret positions inside a cluster snap to its start.
    assert_eq!(
        p.caret_rect(TextPosition::new(5)),
        p.caret_rect(TextPosition::new(1))
    );
}

// Grapheme safety in the editor.

#[test]
fn backspace_removes_whole_clusters() {
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(19));
    e.delete_backward();
    assert_eq!(e.text(), "ab e\u{301}\u{302}x");
    assert_eq!(caret(&e), 1);
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(26));
    e.delete_backward();
    assert_eq!(e.text(), "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b x");
    assert_eq!(caret(&e), 21);
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(21));
    e.delete_forward();
    assert_eq!(e.text(), "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b x");
    // A caret inside the ZWJ sequence (set from outside) deletes all of it.
    for inside in [5, 6] {
        for forward in [false, true] {
            let mut e = editor_at(CLUSTERS, TextSelection::collapsed(inside));
            if forward {
                e.delete_forward();
            } else {
                e.delete_backward();
            }
            assert_eq!(e.text(), "ab e\u{301}\u{302}x", "{inside} {forward}");
            assert_eq!(caret(&e), 1);
        }
    }
}

#[test]
fn caret_never_lands_inside_a_cluster() {
    let p = laid_out(CLUSTERS, f64::INFINITY);
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(0));
    let mut seen = vec![0];
    for _ in 0..8 {
        e.move_forward(false);
        seen.push(caret(&e));
    }
    assert_eq!(seen[..7], CLUSTER_BOUNDARIES);
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(0));
    let mut seen = vec![0];
    for _ in 0..6 {
        e.move_right(&p, false);
        seen.push(caret(&e));
    }
    assert_eq!(seen, CLUSTER_BOUNDARIES);
    for _ in 0..6 {
        e.move_left(&p, false);
        assert!(CLUSTER_BOUNDARIES.contains(&caret(&e)));
    }
    assert_eq!(caret(&e), 0);
    // From inside a cluster, logical moves go to its edges.
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(6));
    e.move_forward(false);
    assert_eq!(caret(&e), 19);
    let mut e = editor_at(CLUSTERS, TextSelection::collapsed(6));
    e.move_backward(false);
    assert_eq!(caret(&e), 1);
    // Taps inside the emoji land on its edges.
    let mut e = TextEditor::new(CLUSTERS);
    for x in [9.0, 15.0, 20.0, 25.0, 31.0] {
        e.move_to_point(&p, Offset::new(x, 8.0), false);
        assert!([1, 19].contains(&caret(&e)), "{x}");
    }
}

// Moving.

#[test]
fn move_by_character_with_and_without_extend() {
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(0));
    e.move_forward(false);
    assert_eq!(caret(&e), 1);
    e.move_forward(true);
    assert_eq!(sel(&e), (1, 2));
    e.move_forward(true);
    assert_eq!(sel(&e), (1, 3));
    // Without extend, a selection collapses to its end.
    e.move_forward(false);
    assert_eq!(caret(&e), 3);
    e.move_backward(true);
    e.move_backward(true);
    assert_eq!(sel(&e), (3, 1));
    // And to its start going back.
    e.move_backward(false);
    assert_eq!(caret(&e), 1);
    // Across the line break.
    e.set_selection(TextSelection::collapsed(15));
    e.move_forward(false);
    assert_eq!(caret(&e), 16);
    e.move_backward(false);
    assert_eq!(caret(&e), 15);
    // At the ends nothing moves.
    e.move_to_document_start(false);
    e.move_backward(false);
    assert_eq!(caret(&e), 0);
    e.move_to_document_end(false);
    e.move_forward(false);
    assert_eq!(caret(&e), 34);
}

#[test]
fn move_left_and_right_on_screen() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(2));
    e.move_right(&p, false);
    assert_eq!(caret(&e), 3);
    e.move_left(&p, false);
    assert_eq!(caret(&e), 2);
    e.move_right(&p, true);
    e.move_right(&p, true);
    assert_eq!(sel(&e), (2, 4));
    // Collapse to the left edge, then from a reversed selection to the right.
    e.move_left(&p, false);
    assert_eq!(caret(&e), 2);
    e.set_selection(TextSelection::new(6, 3));
    e.move_right(&p, false);
    assert_eq!(caret(&e), 6);
    // Right at the end of a line goes to the next line.
    e.set_selection(TextSelection::collapsed(15));
    e.move_right(&p, false);
    assert_eq!(caret(&e), 16);
    assert!(close(p.caret_rect(e.selection().extent_position()).top, LINE));
}

#[test]
fn move_left_in_rtl_text_goes_forward_in_logical_order() {
    let style = ParagraphStyle::new().with_text_direction(TextDirection::Rtl);
    let text = "\u{5d0}\u{5d1}\u{5d2}";
    let p = laid_out_with(text, f64::INFINITY, &style);
    let mut e = editor_at(text, TextSelection::collapsed(0));
    let mut seen = vec![0];
    for _ in 0..3 {
        e.move_left(&p, false);
        seen.push(caret(&e));
    }
    assert_eq!(seen, [0, 2, 4, 6]);
    e.move_right(&p, false);
    assert_eq!(caret(&e), 4);
    // A selection collapses to its left edge, the logical end here.
    e.set_selection(TextSelection::new(2, 4));
    e.move_left(&p, false);
    assert_eq!(caret(&e), 4);
}

#[test]
fn move_by_word() {
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(0));
    let mut stops = Vec::new();
    for _ in 0..8 {
        e.move_word_forward(false);
        stops.push(caret(&e));
    }
    assert_eq!(stops, [5, 10, 15, 18, 24, 29, 34, 34]);
    let mut stops = Vec::new();
    for _ in 0..8 {
        e.move_word_backward(false);
        stops.push(caret(&e));
    }
    assert_eq!(stops, [30, 25, 19, 16, 11, 6, 0, 0]);
    e.set_selection(TextSelection::collapsed(7));
    e.move_word_forward(true);
    assert_eq!(sel(&e), (7, 10));
    e.move_word_backward(true);
    e.move_word_backward(true);
    assert_eq!(sel(&e), (7, 0));
}

#[test]
fn move_by_word_on_screen() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(0));
    let mut stops = Vec::new();
    for _ in 0..4 {
        e.move_word_right(&p, false);
        stops.push(caret(&e));
    }
    assert_eq!(stops, [5, 10, 15, 16]);
    e.move_word_left(&p, true);
    assert_eq!(sel(&e), (16, 15));
    e.set_selection(TextSelection::collapsed(12));
    e.move_word_left(&p, false);
    assert_eq!(caret(&e), 11);
}

#[test]
fn up_and_down_keep_the_column_across_a_short_line() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(9));
    e.move_down(&p, false);
    assert_eq!(caret(&e), 18, "end of the short line");
    e.move_down(&p, false);
    assert_eq!(caret(&e), 27, "back under the starting column");
    e.move_up(&p, false);
    assert_eq!(caret(&e), 18);
    e.move_up(&p, false);
    assert_eq!(caret(&e), 9);
    // A fresh run from the short line uses that line's x.
    e.set_selection(TextSelection::collapsed(18));
    e.move_down(&p, false);
    assert_eq!(caret(&e), 22);
    // Up on the first line goes to the start, down on the last to the end.
    e.set_selection(TextSelection::collapsed(4));
    e.move_up(&p, false);
    assert_eq!(caret(&e), 0);
    e.set_selection(TextSelection::collapsed(22));
    e.move_down(&p, false);
    assert_eq!(caret(&e), 34);
    // Extending.
    e.set_selection(TextSelection::collapsed(9));
    e.move_down(&p, true);
    e.move_down(&p, true);
    assert_eq!(sel(&e), (9, 27));
    // Any other operation ends the run.
    e.move_forward(true);
    e.move_up(&p, true);
    assert_eq!(e.selection().base, 9);
    assert_eq!(e.selection().extent, 18);
}

#[test]
fn line_start_end_and_document_moves() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(12));
    e.move_to_line_end(&p, false);
    assert_eq!(caret(&e), 15);
    e.move_to_line_start(&p, false);
    assert_eq!(caret(&e), 0);
    e.set_selection(TextSelection::collapsed(17));
    e.move_to_line_start(&p, true);
    assert_eq!(sel(&e), (17, 16));
    e.move_to_line_end(&p, true);
    assert_eq!(sel(&e), (17, 18));
    e.move_to_document_end(true);
    assert_eq!(sel(&e), (17, 34));
    e.move_to_document_start(true);
    assert_eq!(sel(&e), (17, 0));
    e.move_to_document_end(false);
    assert_eq!(caret(&e), 34);
}

#[test]
fn line_end_at_a_soft_wrap_stays_on_the_line() {
    let p = laid_out(WRAPPING, 80.0);
    let mut e = editor_at(WRAPPING, TextSelection::collapsed(5));
    e.move_to_line_end(&p, false);
    assert_eq!(e.selection().extent_position(), TextPosition::upstream(10));
    assert_rect(
        p.caret_rect(e.selection().extent_position()),
        (66.682, 0.0, 66.682, LINE),
    );
    // Line start from there is the start of the same line.
    e.move_to_line_start(&p, false);
    assert_eq!(caret(&e), 0);
    e.set_selection(TextSelection::collapsed(12));
    e.move_to_line_start(&p, false);
    assert_eq!(caret(&e), 10);
    e.move_to_line_end(&p, false);
    assert_eq!(caret(&e), 20);
    e.move_to_line_end(&p, false);
    assert_eq!(caret(&e), 20, "already at the end of the line");
}

// Deleting.

#[test]
fn delete_by_character() {
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(16));
    e.delete_backward();
    assert_eq!(e.text(), "first long lineab\nthird long line");
    assert_eq!(caret(&e), 15);
    e.delete_forward();
    assert_eq!(e.text(), "first long lineb\nthird long line");
    assert_eq!(caret(&e), 15);
    e.move_to_document_start(false);
    e.delete_backward();
    assert_eq!(caret(&e), 0);
    assert_eq!(e.text().len(), 32);
    e.move_to_document_end(false);
    e.delete_forward();
    assert_eq!(e.text().len(), 32);
    // A selection is deleted whole, either way.
    e.set_selection(TextSelection::new(20, 2));
    e.delete_forward();
    assert_eq!(e.text(), "fird long line");
    assert_eq!(caret(&e), 2);
}

#[test]
fn delete_by_word() {
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(10));
    e.delete_word_backward();
    assert_eq!(e.text(), "first  line\nab\nthird long line");
    assert_eq!(caret(&e), 6);
    e.delete_word_backward();
    assert_eq!(e.text(), " line\nab\nthird long line");
    assert_eq!(caret(&e), 0);
    e.delete_word_forward();
    assert_eq!(e.text(), "\nab\nthird long line");
    e.delete_word_forward();
    assert_eq!(e.text(), "\nthird long line");
    e.set_selection(TextSelection::new(1, 3));
    e.delete_word_forward();
    assert_eq!(e.text(), "\nird long line");
}

#[test]
fn delete_to_line_start_and_end() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(12));
    e.delete_to_line_start(&p);
    assert_eq!(e.text(), "ine\nab\nthird long line");
    assert_eq!(caret(&e), 0);
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(12));
    e.delete_to_line_end(&p);
    assert_eq!(e.text(), "first long l\nab\nthird long line");
    assert_eq!(caret(&e), 12);
    // At a line's start or end, the line break goes.
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(16));
    e.delete_to_line_start(&p);
    assert_eq!(e.text(), "first long lineab\nthird long line");
    let mut e = editor_at(THREE_LINES, TextSelection::collapsed(15));
    e.delete_to_line_end(&p);
    assert_eq!(e.text(), "first long lineab\nthird long line");
    // A selection is deleted instead.
    let mut e = editor_at(THREE_LINES, TextSelection::new(1, 4));
    e.delete_to_line_end(&p);
    assert_eq!(e.text(), "ft long line\nab\nthird long line");
}

// Selecting, clipboard.

#[test]
fn select_all_word_line_and_collapse() {
    let p = laid_out(THREE_LINES, f64::INFINITY);
    let mut e = TextEditor::new(THREE_LINES);
    e.select_all();
    assert_eq!(sel(&e), (0, 34));
    e.select_word_at(8);
    assert_eq!(sel(&e), (6, 10));
    e.select_word_at(5);
    assert_eq!(sel(&e), (5, 6), "the space");
    e.select_line_at(&p, 17);
    assert_eq!(sel(&e), (16, 18));
    e.select_line_at(&p, 999);
    assert_eq!(sel(&e), (19, 34));
    e.collapse();
    assert_eq!(caret(&e), 34);
    let mut e = TextEditor::new("Hi, you!");
    e.select_word_at(2);
    assert_eq!(sel(&e), (2, 3), "the comma");
    e.obscured = true;
    e.select_word_at(5);
    assert_eq!(sel(&e), (0, 8));
}

#[test]
fn copy_cut_paste() {
    let mut e = editor_at("hello world", TextSelection::new(0, 5));
    assert_eq!(e.copy().as_deref(), Some("hello"));
    assert_eq!(e.cut().as_deref(), Some("hello"));
    assert_eq!(e.text(), " world");
    assert_eq!(e.copy(), None);
    assert_eq!(e.cut(), None);
    e.move_to_document_end(false);
    e.paste("!!");
    assert_eq!(e.text(), " world!!");
    assert_eq!(caret(&e), 8);
    e.set_selection(TextSelection::new(1, 6));
    e.paste("there");
    assert_eq!(e.text(), " there!!");
    assert_eq!(caret(&e), 6);
    e.obscured = true;
    e.select_all();
    assert_eq!(e.copy(), None);
    assert_eq!(e.cut(), None);
    assert_eq!(e.text(), " there!!");
}

#[test]
fn obscured_word_moves_go_to_the_ends() {
    let p = laid_out("one two", f64::INFINITY);
    let mut e = editor_at("one two", TextSelection::collapsed(4));
    e.obscured = true;
    e.move_word_forward(false);
    assert_eq!(caret(&e), 7);
    e.move_word_backward(false);
    assert_eq!(caret(&e), 0);
    e.move_word_right(&p, false);
    assert_eq!(caret(&e), 7);
    e.move_word_left(&p, false);
    assert_eq!(caret(&e), 0);
    e.set_selection(TextSelection::collapsed(4));
    e.delete_word_backward();
    assert_eq!(e.text(), "two");
    e.delete_word_forward();
    assert_eq!(e.text(), "");
}

// Input methods.

#[test]
fn composing_region_lifecycle() {
    let mut e = TextEditor::new("Hi ");
    e.set_composing_text("n", None);
    assert_eq!(e.text(), "Hi n");
    assert_eq!(e.value.composing, Some(TextRange::new(3, 4)));
    assert_eq!(caret(&e), 4);
    e.set_composing_text("ni", None);
    assert_eq!(e.text(), "Hi ni");
    assert_eq!(e.value.composing, Some(TextRange::new(3, 5)));
    // The input method converts the preedit.
    e.set_composing_text("\u{4f60}", Some(0));
    assert_eq!(e.text(), "Hi \u{4f60}");
    assert_eq!(e.value.composing, Some(TextRange::new(3, 6)));
    assert_eq!(caret(&e), 3, "cursor at the start of the preedit");
    e.commit_composing();
    assert_eq!(e.value.composing, None);
    assert_eq!(e.text(), "Hi \u{4f60}");
    // A new preedit, cancelled.
    e.move_to_document_end(false);
    e.set_composing_text("hao", None);
    assert_eq!(e.text(), "Hi \u{4f60}hao");
    e.clear_composing();
    assert_eq!(e.text(), "Hi \u{4f60}");
    assert_eq!(caret(&e), 6);
    assert_eq!(e.value.composing, None);
    // Android style: mark existing text, then commit a replacement.
    e.set_composing_region(Some(TextRange::new(0, 2)));
    assert_eq!(e.value.composing_text(), Some("Hi"));
    e.commit_text("Hello");
    assert_eq!(e.text(), "Hello \u{4f60}");
    assert_eq!(caret(&e), 5);
    assert_eq!(e.value.composing, None);
    // Empty preedit ends composing; a bad region is clamped.
    e.set_composing_text("", None);
    assert_eq!(e.value.composing, None);
    e.set_composing_region(Some(TextRange::new(7, 99)));
    assert_eq!(e.value.composing, Some(TextRange::new(6, 9)));
    e.set_composing_region(None);
    assert!(!e.value.is_composing());
    // Typing commits.
    e.set_composing_text("x", None);
    e.insert_text("y");
    assert_eq!(e.value.composing, None);
}

#[test]
fn deltas_and_formatters_through_the_editor() {
    let mut e = TextEditor::new("ab");
    e.apply_delta(&TextEditingDelta::Insertion {
        old_text: "ab".into(),
        inserted: "c".into(),
        offset: 2,
        selection: TextSelection::collapsed(3),
        composing: None,
    });
    assert_eq!(e.text(), "abc");
    let digits = FilteringTextInputFormatter::digits_only();
    let limit = LengthLimitingTextInputFormatter::new(Some(4));
    e.set_value(TextEditingValue::new("12"));
    e.apply_formatted(TextEditingValue::new("12a34567"), &[&digits, &limit]);
    assert_eq!(e.text(), "1234");
    // A selection-only change skips the formatters.
    e.apply_formatted(
        TextEditingValue::new("1234").with_selection(TextSelection::new(0, 2)),
        &[&digits, &limit],
    );
    assert_eq!(sel(&e), (0, 2));
}

#[test]
fn undo_and_redo_through_the_editor() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let mut e = TextEditor::new("");
    e.record_history(ms(0));
    for (i, c) in ["h", "i"].iter().enumerate() {
        e.insert_text(c);
        e.record_history(ms(100 * (u64::try_from(i).unwrap() + 1)));
    }
    e.insert_text(" there");
    e.record_history(ms(1000));
    assert!(e.undo(ms(1100)));
    assert_eq!(e.text(), "hi");
    assert!(e.undo(ms(1200)));
    assert_eq!(e.text(), "");
    assert!(!e.undo(ms(1300)));
    assert!(e.redo(ms(1400)));
    assert_eq!(e.text(), "hi");
    assert_eq!(caret(&e), 2);
}

// Bad input.

/// One editing operation, for table-driven tests.
type EditorOp = fn(&mut TextEditor, &Paragraph);

#[test]
fn operations_never_panic_on_bad_selections() {
    let p = laid_out(CLUSTERS, f64::INFINITY);
    let selections = [
        TextSelection::new(999, 2),
        TextSelection::new(6, 6),
        TextSelection::new(usize::MAX, 0),
        TextSelection::collapsed(23),
    ];
    let ops: Vec<(&str, EditorOp)> = vec![
        ("insert", |e, _| e.insert_text("z")),
        ("backspace", |e, _| e.delete_backward()),
        ("delete", |e, _| e.delete_forward()),
        ("word back", |e, _| e.delete_word_backward()),
        ("word fwd", |e, _| e.delete_word_forward()),
        ("line start", |e, p| e.delete_to_line_start(p)),
        ("line end", |e, p| e.delete_to_line_end(p)),
        ("back", |e, _| e.move_backward(true)),
        ("fwd", |e, _| e.move_forward(false)),
        ("left", |e, p| e.move_left(p, true)),
        ("right", |e, p| e.move_right(p, false)),
        ("word left", |e, p| e.move_word_left(p, false)),
        ("word right", |e, p| e.move_word_right(p, true)),
        ("word back move", |e, _| e.move_word_backward(false)),
        ("word fwd move", |e, _| e.move_word_forward(true)),
        ("up", |e, p| e.move_up(p, true)),
        ("down", |e, p| e.move_down(p, false)),
        ("home", |e, p| e.move_to_line_start(p, true)),
        ("end", |e, p| e.move_to_line_end(p, false)),
        ("select word", |e, _| e.select_word_at(9999)),
        ("select line", |e, p| e.select_line_at(p, 7)),
        ("compose", |e, _| e.set_composing_text("\u{e9}", Some(1))),
        ("region", |e, _| {
            e.set_composing_region(Some(TextRange::new(3, 999)));
        }),
        ("commit", |e, _| e.commit_text("q")),
        ("clear", |e, _| e.clear_composing()),
        ("cut", |e, _| {
            let _ = e.cut();
        }),
        ("collapse", |e, _| e.collapse()),
    ];
    for selection in selections {
        for (name, op) in &ops {
            let mut e = TextEditor::from_value(TextEditingValue {
                text: CLUSTERS.into(),
                selection,
                composing: Some(TextRange::new(7, 4000)),
            });
            // Bypass the clamping of set_selection to feed raw offsets.
            e.value.selection = selection;
            op(&mut e, &p);
            assert!(e.value.is_valid(), "{name} {selection:?} -> {:?}", e.value);
        }
    }
}
