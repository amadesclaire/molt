//! [`RenderEditable`] in a real [`RenderTree`], with the bundled fonts at
//! the default 14 px.

#![allow(clippy::unwrap_used, reason = "test helpers fail the test on a broken tree")]

use molt_core::{BoxConstraints, Color, Offset, Rect, Size};
use molt_paint::{DisplayList, DrawOp};
use molt_render::{RenderId, RenderTree, TextBaseline};

use super::*;

/// Noto Sans line height at 14 px.
const LINE: f64 = 19.068;
/// Width of "Hello world" at 14 px.
const HELLO_WIDTH: f64 = 75.082;
/// [`CARET_GAP`] plus the default 2 px caret.
const MARGIN: f64 = 3.0;
/// Wraps at 80 px into three lines.
const WRAPPING: &str = "The quick brown fox jumps";
const LONG: &str = "A single line that is much too long for its box";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3
}

fn tree() -> RenderTree {
    let mut t = RenderTree::new();
    t.insert_service(FontCollection::with_test_fonts());
    t
}

fn editable(t: &mut RenderTree, config: EditableConfig) -> RenderId {
    t.insert(RenderEditable::new(config))
}

fn object(t: &RenderTree, id: RenderId) -> &RenderEditable {
    t.object::<RenderEditable>(id).unwrap()
}

fn lay_out(t: &mut RenderTree, id: RenderId, width: f64, height: f64) -> Size {
    t.layout(id, BoxConstraints::loose(Size::new(width, height)))
        .unwrap()
}

fn text_width(text: &str) -> f64 {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(&TextSpan::text(text), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut fonts, f64::INFINITY);
    p.width()
}

/// Indices of ops matching `f`.
fn indices(list: &DisplayList, f: impl Fn(&DrawOp) -> bool) -> Vec<usize> {
    list.ops()
        .iter()
        .enumerate()
        .filter(|(_, op)| f(op))
        .map(|(i, _)| i)
        .collect()
}

fn is_glyphs(op: &DrawOp) -> bool {
    matches!(op, DrawOp::DrawGlyphRun { .. })
}

fn is_rect_of(color: Color) -> impl Fn(&DrawOp) -> bool {
    move |op| matches!(op, DrawOp::DrawRect { paint, .. } if paint.color == color)
}

fn rects_of(list: &DisplayList, color: Color) -> Vec<Rect> {
    list.ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, paint } if paint.color == color => Some(*rect),
            _ => None,
        })
        .collect()
}

// Layout.

#[test]
fn single_line_takes_the_full_width_and_one_line() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("Hello world"));
    let size = lay_out(&mut t, e, 200.0, 100.0);
    assert!(close(size.width, 200.0) && close(size.height, LINE), "{size:?}");
    let o = object(&t, e);
    assert!(close(o.preferred_line_height(), LINE));
    // With force_line the text is laid out to the full width minus the
    // margin, as Flutter's TextPainter is, so the content fills the box.
    assert!(close(o.content_size().width, 200.0));
    assert_eq!(o.max_scroll_extent(), 0.0);
    assert!(!o.has_visual_overflow());
    assert!(!o.missing_fonts());
    assert_eq!(o.config().scroll_axis(), molt_core::Axis::Horizontal);
    // Without force_line: the text plus the caret margin.
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("Hello world").with_force_line(false));
    let size = lay_out(&mut t, e, 200.0, 100.0);
    assert!(close(size.width, HELLO_WIDTH + MARGIN), "{size:?}");
    assert!(close(object(&t, e).content_size().width, HELLO_WIDTH + MARGIN));
    // Empty text is still one line tall.
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(""));
    assert!(close(lay_out(&mut t, e, 200.0, 100.0).height, LINE));
}

#[test]
fn single_line_never_wraps_and_scrolls() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(LONG));
    let size = lay_out(&mut t, e, 100.0, 100.0);
    assert!(close(size.width, 100.0) && close(size.height, LINE));
    let o = object(&t, e);
    assert_eq!(o.paragraph().line_count(), 1);
    let width = text_width(LONG);
    assert!(close(o.content_size().width, width + MARGIN));
    assert!(close(o.max_scroll_extent(), width + MARGIN - 100.0));
    assert!(o.has_visual_overflow());
    // A line break in a single line field shows only the first line.
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("one\ntwo"));
    assert!(close(lay_out(&mut t, e, 100.0, 100.0).height, LINE));
}

#[test]
fn multi_line_wraps_inside_the_caret_margin() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(WRAPPING).with_max_lines(None));
    // 83 wide leaves 80 for the text, which wraps WRAPPING into 3 lines.
    let size = lay_out(&mut t, e, 83.0, 500.0);
    assert!(close(size.width, 83.0));
    assert!(close(size.height, 3.0 * LINE), "{size:?}");
    let o = object(&t, e);
    assert_eq!(o.paragraph().line_count(), 3);
    assert_eq!(o.max_scroll_extent(), 0.0);
    assert_eq!(o.config().scroll_axis(), molt_core::Axis::Vertical);
}

#[test]
fn min_and_max_lines() {
    let cases: [(Option<usize>, Option<usize>, &str, f64); 6] = [
        // No limit, at least 3 lines: a short text is 3 lines tall.
        (Some(3), None, "short", 3.0),
        // 2 to 4 lines: 3 lines of text take 3.
        (Some(2), Some(4), WRAPPING, 3.0),
        // 2 to 4 lines: one line of text takes 2.
        (Some(2), Some(4), "short", 2.0),
        // At most 2 lines: 3 lines of text are cut to 2 (and scroll).
        (None, Some(2), WRAPPING, 2.0),
        // min_lines above max_lines is clamped to it.
        (Some(9), Some(2), "short", 2.0),
        // Zero lines count as one.
        (None, Some(0), WRAPPING, 1.0),
    ];
    for (min, max, text, lines) in cases {
        let mut t = tree();
        let e = editable(
            &mut t,
            EditableConfig::new(text).with_min_lines(min).with_max_lines(max),
        );
        let size = lay_out(&mut t, e, 83.0, 500.0);
        assert!(
            close(size.height, lines * LINE),
            "{min:?} {max:?} {text}: {size:?}"
        );
    }
    // Two of three lines visible: one line of vertical scroll.
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(WRAPPING).with_max_lines(Some(2)));
    lay_out(&mut t, e, 83.0, 500.0);
    assert!(close(object(&t, e).max_scroll_extent(), LINE));
    // The constraints still win.
    let mut t = tree();
    let e = editable(
        &mut t,
        EditableConfig::new("x")
            .with_min_lines(Some(5))
            .with_max_lines(None),
    );
    assert!(close(lay_out(&mut t, e, 83.0, 50.0).height, 50.0));
}

#[test]
fn intrinsics_and_dry_layout_match_layout() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(WRAPPING).with_max_lines(None));
    let full = text_width(WRAPPING);
    assert!(close(t.max_intrinsic_width(e, f64::INFINITY), full + MARGIN));
    assert!(t.min_intrinsic_width(e, f64::INFINITY) < full);
    assert!(close(t.min_intrinsic_height(e, 83.0), 3.0 * LINE));
    assert!(close(t.max_intrinsic_height(e, 83.0), 3.0 * LINE));
    let constraints = BoxConstraints::loose(Size::new(83.0, 500.0));
    let dry = t.dry_layout(e, constraints);
    let size = t.layout(e, constraints).unwrap();
    assert_eq!(dry, size);
    assert!(t.distance_to_baseline(e, TextBaseline::Alphabetic).is_some());
}

#[test]
fn missing_font_service_lays_out_empty() {
    let mut t = RenderTree::new();
    let e = editable(&mut t, EditableConfig::new("No fonts"));
    let size = lay_out(&mut t, e, 100.0, 100.0);
    assert_eq!(size, Size::ZERO);
    assert!(object(&t, e).missing_fonts());
    assert!(t.paint(e).unwrap().ops().is_empty());
}

// Caret geometry and scrolling.

#[test]
fn caret_rect_has_the_caret_width_and_line_height() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("Hello world"));
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(5)));
    });
    lay_out(&mut t, e, 200.0, 100.0);
    let o = object(&t, e);
    let caret = o.caret_rect().unwrap();
    assert!(close(caret.left, 33.964) && close(caret.top, 0.0));
    assert!(close(caret.width(), 2.0) && close(caret.height(), LINE));
    // A shorter caret is centered on the line.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_cursor_height(Some(10.0));
    });
    let caret = object(&t, e).caret_rect().unwrap();
    assert!(close(caret.top, (LINE - 10.0) / 2.0) && close(caret.height(), 10.0));
    // Right aligned: the caret at the end stays inside the box.
    let mut t = tree();
    let e = editable(
        &mut t,
        EditableConfig::new("Hello world").with_text_align(TextAlign::Right),
    );
    lay_out(&mut t, e, 200.0, 100.0);
    let caret = object(&t, e).caret_rect_for(TextPosition::new(11));
    assert!(close(caret.left, 200.0 - MARGIN), "{caret:?}");
}

#[test]
fn reveal_offset_single_line() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(LONG));
    lay_out(&mut t, e, 100.0, 100.0);
    let width = text_width(LONG);
    let len = LONG.len();
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(len)));
    });
    // The caret's right edge (width + 2) lands on the box's right edge.
    let reveal = object(&t, e).scroll_offset_to_reveal_caret();
    assert!(close(reveal, width + 2.0 - 100.0), "{reveal}");
    assert_eq!(
        RenderEditable::set_scroll_offset_in(&mut t, e, reveal),
        Some(true)
    );
    let o = object(&t, e);
    assert!(close(o.caret_rect().unwrap().right, 100.0));
    assert!(close(o.paint_offset().dx, -reveal));
    // Already visible: no change.
    assert!(close(o.scroll_offset_to_reveal_caret(), reveal));
    // Back to the start: scroll to zero.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(0)));
    });
    assert_eq!(object(&t, e).scroll_offset_to_reveal_caret(), 0.0);
    // A caret just left of the view: its left edge goes to the box's left.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(10)));
    });
    let o = object(&t, e);
    let left_in_text = o.caret_rect().unwrap().left + reveal;
    assert!(close(o.scroll_offset_to_reveal_caret(), left_in_text));
    // A scroll offset past the end is clamped when used.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_scroll_offset(1e6);
    });
    let o = object(&t, e);
    assert!(close(o.effective_scroll_offset(), o.max_scroll_extent()));
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_scroll_offset(f64::NAN);
    });
    assert_eq!(object(&t, e).effective_scroll_offset(), 0.0);
}

#[test]
fn reveal_offset_multi_line() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(WRAPPING).with_max_lines(Some(2)));
    lay_out(&mut t, e, 83.0, 500.0);
    // The caret on the third line: scroll so its bottom (3 lines) is at
    // the box's bottom (2 lines).
    let len = WRAPPING.len();
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(len)));
    });
    let reveal = object(&t, e).scroll_offset_to_reveal_caret();
    assert!(close(reveal, LINE), "{reveal}");
    RenderEditable::set_scroll_offset_in(&mut t, e, reveal);
    let o = object(&t, e);
    assert!(close(o.paint_offset().dy, -LINE));
    let caret = o.caret_rect().unwrap();
    assert!(close(caret.top, LINE) && close(caret.bottom, 2.0 * LINE));
    // The first line is above the view now: back to zero.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(2)));
    });
    assert_eq!(object(&t, e).scroll_offset_to_reveal_caret(), 0.0);
    // Scrolled points map back into the text.
    let o = object(&t, e);
    assert_eq!(o.position_for_point(Offset::new(0.0, 1.0)).offset, 10);
}

// Invalidation.

#[test]
fn caret_blink_and_selection_only_repaint() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("Hello world"));
    lay_out(&mut t, e, 200.0, 100.0);
    t.flush_paint(e).unwrap();
    assert_eq!(object(&t, e).layout_count, 1);
    assert!(!t.needs_layout(e) && !t.needs_paint(e));

    assert_eq!(
        RenderEditable::set_selection_in(&mut t, e, Some(TextSelection::collapsed(3))),
        Some(true)
    );
    assert!(t.needs_paint(e) && !t.needs_layout(e));
    t.flush_layout().unwrap();
    t.flush_paint(e).unwrap();
    // Same value again: nothing marked.
    assert_eq!(
        RenderEditable::set_selection_in(&mut t, e, Some(TextSelection::collapsed(3))),
        Some(false)
    );
    assert!(!t.needs_paint(e));

    for show in [true, false, true, false, true] {
        assert_eq!(RenderEditable::set_show_cursor_in(&mut t, e, show), Some(true));
        assert!(t.needs_paint(e) && !t.needs_layout(e));
        t.flush_layout().unwrap();
        let list = t.flush_paint(e).unwrap();
        assert_eq!(rects_of(&list, Color::BLACK).len(), usize::from(show));
    }
    assert_eq!(RenderEditable::set_show_cursor_in(&mut t, e, true), Some(false));
    RenderEditable::set_scroll_offset_in(&mut t, e, 4.0);
    assert!(t.needs_paint(e) && !t.needs_layout(e));
    t.flush_layout().unwrap();
    assert_eq!(object(&t, e).layout_count, 1, "no layout for paint-only changes");

    // A color-only style change repaints; a text change lays out.
    let red = EditableConfig::new("Hello world").with_style(TextStyle::new().with_color(Color::RED));
    assert_eq!(
        RenderEditable::update_in(&mut t, e, red.clone()),
        Some(RenderEditableChange::Paint)
    );
    assert!(t.needs_paint(e) && !t.needs_layout(e));
    assert_eq!(
        RenderEditable::update_in(&mut t, e, red.clone()),
        Some(RenderEditableChange::None)
    );
    let mut longer = red;
    longer.text.push('!');
    assert_eq!(
        RenderEditable::update_in(&mut t, e, longer),
        Some(RenderEditableChange::Layout)
    );
    assert!(t.needs_layout(e));
    t.flush_layout().unwrap();
    assert_eq!(object(&t, e).layout_count, 2);
    let mut t2 = RenderTree::new();
    let other = t2.insert(molt_render::RenderPadding::new(molt_core::EdgeInsets::all(1.0)));
    assert_eq!(RenderEditable::set_show_cursor_in(&mut t2, other, true), None);
    assert_eq!(
        RenderEditable::update_in(&mut t2, other, EditableConfig::new("")),
        None
    );
}

#[test]
fn composing_and_obscuring_changes_lay_out() {
    let r = RenderEditable::new(EditableConfig::new("abc"));
    let composing = EditableConfig::new("abc").with_composing(Some(TextRange::new(0, 2)));
    assert_eq!(r.compare(&composing), RenderEditableChange::Layout);
    assert_eq!(
        r.compare(&EditableConfig::new("abc").with_obscure_text(true)),
        RenderEditableChange::Layout
    );
    let mut r = RenderEditable::new(EditableConfig::new("abcdef"));
    r.set_selection(Some(TextSelection::new(1, 6)));
    r.update_from(EditableConfig::new("ab"));
    assert_eq!(r.selection(), Some(TextSelection::new(1, 2)));
}

// Paint.

#[test]
fn selection_paints_before_glyphs_and_caret_after() {
    let highlight = Color::from_rgba8(200, 220, 255, 255);
    let caret = Color::from_rgba8(255, 0, 128, 255);
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(WRAPPING).with_max_lines(None));
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::new(4, 20)));
        o.set_selection_color(highlight);
        o.set_cursor_color(caret);
        o.set_show_cursor(true);
    });
    lay_out(&mut t, e, 83.0, 500.0);
    let list = t.paint(e).unwrap();
    let selection = indices(&list, is_rect_of(highlight));
    let glyphs = indices(&list, is_glyphs);
    assert_eq!(selection.len(), 2, "one box per line");
    assert!(!glyphs.is_empty());
    assert!(selection.iter().all(|&s| s < glyphs[0]));
    // A selection hides the caret.
    assert!(indices(&list, is_rect_of(caret)).is_empty());
    assert_eq!(object(&t, e).selection_boxes().len(), 2);

    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::collapsed(7)));
    });
    let list = t.paint(e).unwrap();
    let carets = indices(&list, is_rect_of(caret));
    let glyphs = indices(&list, is_glyphs);
    assert_eq!(carets.len(), 1);
    assert!(carets[0] > *glyphs.last().unwrap());
    assert!(indices(&list, is_rect_of(highlight)).is_empty());
    assert!(object(&t, e).selection_boxes().is_empty());

    // A rounded caret is a rounded rectangle.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_cursor_radius(Some(1.0));
    });
    let list = t.paint(e).unwrap();
    assert!(
        list.ops()
            .iter()
            .any(|op| matches!(op, DrawOp::DrawRRect { paint, .. } if paint.color == caret))
    );
}

#[test]
fn composing_range_is_underlined() {
    let mut t = tree();
    let plain = editable(&mut t, EditableConfig::new("Hello world"));
    lay_out(&mut t, plain, 200.0, 100.0);
    assert!(rects_of(&t.paint(plain).unwrap(), Color::BLACK).is_empty());
    let mut t = tree();
    let e = editable(
        &mut t,
        EditableConfig::new("Hello world").with_composing(Some(TextRange::new(6, 11))),
    );
    lay_out(&mut t, e, 200.0, 100.0);
    let underline = rects_of(&t.paint(e).unwrap(), Color::BLACK);
    assert_eq!(underline.len(), 1);
    // Under "world": from the caret at 6 to the end of the text, below the
    // baseline.
    assert!(close(underline[0].left, 37.604) && close(underline[0].right, HELLO_WIDTH));
    assert!(underline[0].top > 14.966 && underline[0].bottom < LINE);
}

#[test]
fn scrolled_single_line_clips_and_shifts() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(LONG));
    lay_out(&mut t, e, 100.0, 100.0);
    RenderEditable::set_scroll_offset_in(&mut t, e, 30.0);
    let list = t.paint(e).unwrap();
    assert_eq!(list.ops()[0], DrawOp::Save);
    let DrawOp::ClipRect(clip) = list.ops()[1] else {
        panic!("{:?}", list.ops()[1]);
    };
    assert!(clip.left == 0.0 && clip.top == 0.0 && clip.right == 100.0 && close(clip.bottom, LINE));
    let first_glyph_x = list
        .ops()
        .iter()
        .find_map(|op| match op {
            DrawOp::DrawGlyphRun { origin, .. } => Some(origin.dx),
            _ => None,
        })
        .unwrap();
    assert!(close(first_glyph_x, -30.0));
}

// Obscured text.

#[test]
fn obscured_text_shows_one_bullet_per_cluster() {
    let text = "a\u{1F44D}\u{1F3FD}b"; // "a", thumbs up with a skin tone, "b"
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new(text).with_obscure_text(true));
    lay_out(&mut t, e, 200.0, 100.0);
    let o = object(&t, e);
    assert_eq!(o.display_text(), "\u{2022}\u{2022}\u{2022}");
    let bullet = o.paragraph().caret_rect(TextPosition::new(3)).left;
    assert!(bullet > 0.0);
    // Real offsets map to bullets and back.
    assert!(close(o.caret_rect_for(TextPosition::new(9)).left, 2.0 * bullet));
    assert!(
        close(o.caret_rect_for(TextPosition::new(3)).left, bullet),
        "inside a cluster"
    );
    assert_eq!(
        o.position_for_point(Offset::new(2.0 * bullet + 0.2, 5.0)).offset,
        9
    );
    assert_eq!(o.position_for_point(Offset::new(190.0, 5.0)).offset, text.len());
    // Editing through the render object moves over real clusters.
    let mut editor = TextEditor::new(text);
    editor.obscured = true;
    editor.move_to_document_start(false);
    let mut seen = vec![0];
    for _ in 0..3 {
        editor.move_right(o, false);
        seen.push(editor.selection().extent);
    }
    assert_eq!(seen, [0, 1, 9, 10]);
    editor.move_to_line_start(o, true);
    assert_eq!(editor.selection().extent, 0);
    // Selection boxes cover bullets.
    t.update_paint_only::<RenderEditable>(e, |o| {
        o.set_selection(Some(TextSelection::new(1, 9)));
    });
    let boxes = object(&t, e).selection_boxes();
    assert_eq!(boxes.len(), 1);
    assert!(close(boxes[0].rect.left, bullet) && close(boxes[0].rect.right, 2.0 * bullet));
}

#[test]
fn hit_test_claims_the_whole_box() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("Hi"));
    lay_out(&mut t, e, 200.0, 100.0);
    assert!(t.hit_test(e, Offset::new(150.0, 10.0)).contains(e));
    assert!(t.hit_test(e, Offset::new(5.0, 5.0)).contains(e));
    assert!(!t.hit_test(e, Offset::new(250.0, 5.0)).contains(e));
}

#[test]
fn editor_drives_the_render_object() {
    let mut t = tree();
    let e = editable(&mut t, EditableConfig::new("first\nsecond").with_max_lines(None));
    lay_out(&mut t, e, 200.0, 100.0);
    let mut editor = TextEditor::new("first\nsecond");
    editor.move_to_document_start(false);
    editor.move_down(object(&t, e), false);
    assert_eq!(editor.selection().extent, 6);
    editor.move_to_line_end(object(&t, e), true);
    assert_eq!((editor.selection().base, editor.selection().extent), (6, 12));
    editor.move_to_point(object(&t, e), Offset::new(0.0, 1.0), false);
    assert_eq!(editor.selection().extent, 0);
    assert!(close(object(&t, e).preferred_line_height(), LINE));
}
