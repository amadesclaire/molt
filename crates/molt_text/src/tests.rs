//! Layout, hit testing and paint tests against the bundled Noto Sans.

use molt_core::{Color, Offset, Rect};
use molt_paint::{Canvas, DrawOp};

use super::*;

/// Noto Sans ascent plus descent, per em (1069 + 293 units of 1000).
const NOTO_LINE_HEIGHT_PER_EM: f64 = 1.362;

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog while the cat watches";

fn fonts() -> FontCollection {
    FontCollection::with_test_fonts()
}

fn laid_out(fonts: &mut FontCollection, span: &TextSpan, style: &ParagraphStyle, width: f64) -> Paragraph {
    let mut p = Paragraph::new(span, style, &TextStyle::new());
    p.layout(fonts, width);
    p
}

fn plain(fonts: &mut FontCollection, text: &str, width: f64) -> Paragraph {
    laid_out(fonts, &TextSpan::text(text), &ParagraphStyle::new(), width)
}

fn sized(fonts: &mut FontCollection, text: &str, size: f64) -> Paragraph {
    let span = TextSpan::text(text).styled(TextStyle::new().with_font_size(size));
    laid_out(fonts, &span, &ParagraphStyle::new(), f64::INFINITY)
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

fn painted(p: &Paragraph, offset: Offset) -> molt_paint::DisplayList {
    let mut canvas = Canvas::new();
    p.paint(&mut canvas, offset);
    canvas.finish()
}

// Single line metrics.

#[test]
fn single_line_metrics_are_positive_and_stable() {
    let mut fonts = fonts();
    let a = plain(&mut fonts, "Hello world", f64::INFINITY);
    let b = plain(&mut fonts, "Hello world", f64::INFINITY);
    assert!(a.width() > 0.0);
    assert!(a.height() > 0.0);
    assert_eq!(a.line_count(), 1);
    assert_eq!(a.width(), b.width());
    assert_eq!(a.height(), b.height());
    assert_eq!(a.width(), a.longest_line());
    assert!(a.alphabetic_baseline() > 0.0 && a.alphabetic_baseline() < a.height());
}

#[test]
fn height_matches_font_metrics() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, "Hello", f64::INFINITY);
    assert!(
        close(p.height(), 14.0 * NOTO_LINE_HEIGHT_PER_EM, 0.05),
        "{}",
        p.height()
    );
    assert!(close(p.alphabetic_baseline(), 14.0 * 1.069, 0.05));
}

#[test]
fn metrics_scale_linearly_with_font_size() {
    let mut fonts = fonts();
    let small = sized(&mut fonts, "Scaling text", 14.0);
    let large = sized(&mut fonts, "Scaling text", 28.0);
    assert!(close(large.width(), small.width() * 2.0, 0.05));
    assert!(close(large.height(), small.height() * 2.0, 0.05));
    assert!(close(
        large.alphabetic_baseline(),
        small.alphabetic_baseline() * 2.0,
        0.05
    ));
}

#[test]
fn height_multiplier_sets_line_height() {
    let mut fonts = fonts();
    let span = TextSpan::text("Tall").styled(TextStyle::new().with_font_size(10.0).with_height(3.0));
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    assert!(close(p.height(), 30.0, 0.01), "{}", p.height());
}

// Wrapping.

#[test]
fn narrow_width_wraps_into_more_lines() {
    let mut fonts = fonts();
    let wide = plain(&mut fonts, SENTENCE, 1000.0);
    let narrow = plain(&mut fonts, SENTENCE, 120.0);
    assert_eq!(wide.line_count(), 1);
    assert!(narrow.line_count() > 2);
    assert!(narrow.height() > wide.height());
    assert_eq!(narrow.width(), 120.0);
    for line in narrow.line_metrics() {
        assert!(line.width <= 120.0, "{line:?}");
    }
    assert!(narrow.longest_line() <= 120.0);
}

#[test]
fn lines_cover_the_text_in_order() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, 120.0);
    let lines = p.line_metrics();
    assert_eq!(lines[0].start_index, 0);
    assert_eq!(lines.last().map(|l| l.end_index), Some(SENTENCE.len()));
    for pair in lines.windows(2) {
        assert_eq!(pair[0].end_index, pair[1].start_index);
        assert!(close(pair[0].top + pair[0].height, pair[1].top, 1e-3));
        assert!(pair[1].baseline > pair[0].baseline);
    }
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(line.line_number, i);
        assert!(close(line.ascent + line.descent, line.height, 1e-3));
    }
}

#[test]
fn unbounded_width_is_one_line() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, f64::INFINITY);
    assert_eq!(p.line_count(), 1);
    assert!(p.width().is_finite());
    assert_eq!(p.width(), p.longest_line());
}

#[test]
fn newline_breaks_lines() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, "one\ntwo\nthree", f64::INFINITY);
    assert_eq!(p.line_count(), 3);
    let lines = p.line_metrics();
    assert_eq!(&p.text()[lines[1].start_index..lines[1].end_index], "two\n");
    assert!(close(p.height(), 3.0 * 14.0 * NOTO_LINE_HEIGHT_PER_EM, 0.1));
}

#[test]
fn relayout_at_new_width_rebreaks() {
    let mut fonts = fonts();
    let mut p = plain(&mut fonts, SENTENCE, 120.0);
    let narrow_lines = p.line_count();
    p.layout(&mut fonts, f64::INFINITY);
    assert_eq!(p.line_count(), 1);
    p.layout(&mut fonts, 120.0);
    assert_eq!(p.line_count(), narrow_lines);
    assert_eq!(p.glyph_runs(), plain(&mut fonts, SENTENCE, 120.0).glyph_runs());
}

#[test]
fn new_fonts_trigger_reshaping() {
    let mut empty = FontCollection::new();
    let mut p = Paragraph::new(&TextSpan::text("Hi"), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut empty, 100.0);
    assert!(p.glyph_runs().is_empty());
    assert_eq!(p.line_count(), 1);
    empty.register_font(test_fonts::REGULAR);
    p.layout(&mut empty, 100.0);
    assert_eq!(p.glyph_runs().len(), 1);
}

// Intrinsic widths.

#[test]
fn intrinsic_widths() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, 120.0);
    assert!(p.min_intrinsic_width() <= p.max_intrinsic_width());
    let unbounded = plain(&mut fonts, SENTENCE, f64::INFINITY);
    assert!(close(p.max_intrinsic_width(), unbounded.longest_line(), 0.01));
    let widest_word = SENTENCE
        .split(' ')
        .map(|word| plain(&mut fonts, word, f64::INFINITY).longest_line())
        .fold(0.0, f64::max);
    assert!(p.min_intrinsic_width() >= widest_word - 0.01);
    // Laying out at the min intrinsic width wraps without overflow.
    let tight = plain(&mut fonts, SENTENCE, p.min_intrinsic_width());
    assert!(tight.line_count() > 5);
    for line in tight.line_metrics() {
        assert!(line.width <= p.min_intrinsic_width() + 0.01, "{line:?}");
    }
}

// Alignment.

#[test]
fn alignment_shifts_line_left() {
    let mut fonts = fonts();
    let width = 300.0;
    let line = |fonts: &mut FontCollection, align| {
        let p = laid_out(
            fonts,
            &TextSpan::text("Short"),
            &ParagraphStyle::new().with_text_align(align),
            width,
        );
        p.line_metrics()[0]
    };
    let left = line(&mut fonts, TextAlign::Left);
    let center = line(&mut fonts, TextAlign::Center);
    let right = line(&mut fonts, TextAlign::Right);
    let start = line(&mut fonts, TextAlign::Start);
    let end = line(&mut fonts, TextAlign::End);
    assert_eq!(left.left, 0.0);
    assert!(close(center.left, (width - left.width) / 2.0, 0.01));
    assert!(close(right.left, width - left.width, 0.01));
    assert_eq!(start.left, left.left);
    assert_eq!(end.left, right.left);
}

#[test]
fn rtl_start_aligns_right() {
    let mut fonts = fonts();
    let style = ParagraphStyle::new()
        .with_text_direction(TextDirection::Rtl)
        .with_text_align(TextAlign::Start);
    let p = laid_out(&mut fonts, &TextSpan::text("Short"), &style, 300.0);
    let line = p.line_metrics()[0];
    assert!(close(line.left + line.width, 300.0, 0.01), "{line:?}");
}

#[test]
fn justify_fills_all_but_last_line() {
    let mut fonts = fonts();
    let style = ParagraphStyle::new().with_text_align(TextAlign::Justify);
    let p = laid_out(&mut fonts, &TextSpan::text(SENTENCE), &style, 150.0);
    assert!(p.line_count() > 2);
    let runs = p.glyph_runs();
    for line in 0..p.line_count() - 1 {
        let right = runs
            .iter()
            .filter(|r| r.line_index == line)
            .map(|r| r.origin.dx + r.advance)
            .fold(0.0, f64::max);
        // The trailing space hangs past the edge, so allow for one space.
        assert!(right >= 150.0 - 0.5, "line {line} ends at {right}");
    }
}

// Styles.

#[test]
fn bold_is_wider_than_regular() {
    let mut fonts = fonts();
    let regular = plain(&mut fonts, "Weighty words", f64::INFINITY);
    let bold_span =
        TextSpan::text("Weighty words").styled(TextStyle::new().with_font_weight(FontWeight::BOLD));
    let bold = laid_out(&mut fonts, &bold_span, &ParagraphStyle::new(), f64::INFINITY);
    assert!(bold.width() > regular.width() + 1.0);
    let regular_font = &regular.glyph_runs()[0].run.font;
    let bold_font = &bold.glyph_runs()[0].run.font;
    assert_ne!(regular_font.id(), bold_font.id());
    assert!(!bold.glyph_runs()[0].synthetic_embolden);
}

#[test]
fn italic_is_synthesized_by_skewing() {
    let mut fonts = fonts();
    let span = TextSpan::text("Slanted").styled(TextStyle::new().with_font_style(FontStyle::Italic));
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    let skew = p.glyph_runs()[0].run.synthetic_skew;
    assert!(skew.is_some_and(|s| s > 0.0), "{skew:?}");
    assert_eq!(
        plain(&mut fonts, "Upright", f64::INFINITY).glyph_runs()[0]
            .run
            .synthetic_skew,
        None
    );
}

#[test]
fn skewed_run_bounds_cover_the_slant() {
    // Synthetic italic slants glyph tops to the right and descenders to the
    // left, so the run's bounds must widen on both sides.
    let mut fonts = fonts();
    let italic = TextStyle::new()
        .with_font_size(20.0)
        .with_font_style(FontStyle::Italic);
    let upright = TextStyle::new().with_font_size(20.0);
    let slanted = laid_out(
        &mut fonts,
        &TextSpan::text("Hill").styled(italic),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    let straight = laid_out(
        &mut fonts,
        &TextSpan::text("Hill").styled(upright),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    let run = &slanted.glyph_runs()[0];
    let skew = f64::from(run.run.synthetic_skew.expect("italic is synthesized"));
    let s = run.run.bounds;
    let u = straight.glyph_runs()[0].run.bounds;
    assert_eq!((s.top, s.bottom), (u.top, u.bottom));
    assert!(
        close(s.right - u.right, -s.top * skew.tan(), 1e-4),
        "{s:?} vs {u:?}"
    );
    assert!(
        close(u.left - s.left, s.bottom * skew.tan(), 1e-4),
        "{s:?} vs {u:?}"
    );
}

#[test]
fn span_colors_reach_runs_in_order() {
    let mut fonts = fonts();
    let span = TextSpan::text("red ")
        .styled(TextStyle::new().with_color(Color::RED))
        .with_children([
            TextSpan::text("green ").styled(TextStyle::new().with_color(Color::GREEN)),
            TextSpan::text("still red "),
            TextSpan::text("blue").styled(TextStyle::new().with_color(Color::BLUE)),
        ]);
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    let colors: Vec<Color> = p.glyph_runs().iter().map(|r| r.color).collect();
    assert_eq!(colors, [Color::RED, Color::GREEN, Color::RED, Color::BLUE]);
    let texts: Vec<&str> = p
        .glyph_runs()
        .iter()
        .map(|r| &p.text()[r.text_range.clone()])
        .collect();
    assert_eq!(texts, ["red ", "green ", "still red ", "blue"]);
    for pair in p.glyph_runs().windows(2) {
        assert!(close(
            pair[0].origin.dx + pair[0].advance,
            pair[1].origin.dx,
            1e-3
        ));
    }
    let ops = painted(&p, Offset::ZERO);
    let paints: Vec<Color> = ops
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawGlyphRun { paint, .. } => Some(paint.color),
            _ => None,
        })
        .collect();
    assert_eq!(paints, colors);
}

#[test]
fn base_style_applies_under_span_style() {
    let mut fonts = fonts();
    let base = TextStyle::new().with_color(Color::BLUE).with_font_size(20.0);
    let mut p = Paragraph::new(&TextSpan::text("Base"), &ParagraphStyle::new(), &base);
    p.layout(&mut fonts, f64::INFINITY);
    assert_eq!(p.glyph_runs()[0].color, Color::BLUE);
    assert_eq!(p.glyph_runs()[0].run.font_size, 20.0);
}

#[test]
fn letter_spacing_widens_by_spacing_per_glyph() {
    let mut fonts = fonts();
    let text = "spacing";
    let normal = plain(&mut fonts, text, f64::INFINITY);
    let span = TextSpan::text(text).styled(TextStyle::new().with_letter_spacing(2.0));
    let spaced = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    // Seven letters, each followed by 2 px.
    let expected = normal.width() + 2.0 * 7.0;
    assert!(
        close(spaced.width(), expected, 2.0 + 0.01),
        "{} vs {expected}",
        spaced.width()
    );
    assert!(spaced.width() > normal.width() + 2.0 * 6.0 - 0.01);
}

#[test]
fn word_spacing_widens_by_spacing_per_space() {
    let mut fonts = fonts();
    let normal = plain(&mut fonts, "a b c", f64::INFINITY);
    let span = TextSpan::text("a b c").styled(TextStyle::new().with_word_spacing(5.0));
    let spaced = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    assert!(close(spaced.width(), normal.width() + 10.0, 0.01));
}

#[test]
fn unknown_family_falls_back_to_default() {
    let mut fonts = fonts();
    let span = TextSpan::text("Fallback").styled(TextStyle::new().with_font_family("No Such Family"));
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    let reference = plain(&mut fonts, "Fallback", f64::INFINITY);
    assert_eq!(p.width(), reference.width());
    assert_eq!(p.glyph_runs()[0].run.font, reference.glyph_runs()[0].run.font);
}

// Max lines.

#[test]
fn max_lines_truncates() {
    let mut fonts = fonts();
    let style = ParagraphStyle::new().with_max_lines(2).with_ellipsis("…");
    let p = laid_out(&mut fonts, &TextSpan::text(SENTENCE), &style, 120.0);
    let full = plain(&mut fonts, SENTENCE, 120.0);
    assert!(full.line_count() > 2);
    assert_eq!(p.line_count(), 2);
    assert!(p.did_exceed_max_lines());
    assert!(!full.did_exceed_max_lines());
    assert!(close(
        p.height(),
        full.line_metrics()[1].top + full.line_metrics()[1].height,
        1e-3
    ));
    assert!(p.glyph_runs().iter().all(|r| r.line_index < 2));
}

#[test]
fn max_lines_not_exceeded_when_text_fits() {
    let mut fonts = fonts();
    let style = ParagraphStyle::new().with_max_lines(2);
    let one = laid_out(&mut fonts, &TextSpan::text("short"), &style, 120.0);
    assert_eq!(one.line_count(), 1);
    assert!(!one.did_exceed_max_lines());
    let two = laid_out(&mut fonts, &TextSpan::text("one\ntwo"), &style, 120.0);
    assert_eq!(two.line_count(), 2);
    assert!(!two.did_exceed_max_lines());
}

// Hit testing.

#[test]
fn position_at_line_edges() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, 120.0);
    for line in p.line_metrics() {
        let y = line.top + line.height / 2.0;
        let left = p.position_for_offset(Offset::new(-10.0, y));
        let right = p.position_for_offset(Offset::new(1000.0, y));
        assert_eq!(left.offset, line.start_index, "{line:?}");
        assert_eq!(right.offset, line.end_index, "{line:?}");
    }
    // Above and below the paragraph clamp to the first and last line.
    assert_eq!(p.position_for_offset(Offset::new(-10.0, -50.0)).offset, 0);
    assert_eq!(
        p.position_for_offset(Offset::new(1000.0, p.height() + 50.0))
            .offset,
        SENTENCE.len()
    );
}

#[test]
fn caret_moves_right_across_a_line() {
    let mut fonts = fonts();
    let text = "Hello world";
    let p = plain(&mut fonts, text, f64::INFINITY);
    let xs: Vec<f64> = (0..=text.len())
        .map(|i| p.caret_rect(TextPosition::new(i)).left)
        .collect();
    assert_eq!(xs[0], 0.0);
    for pair in xs.windows(2) {
        assert!(pair[1] > pair[0], "{xs:?}");
    }
    assert!(close(xs[text.len()], p.width(), 1e-3));
    let caret = p.caret_rect(TextPosition::new(3));
    assert_eq!(caret.width(), 0.0);
    assert!(close(caret.height(), p.height(), 1e-3));
    assert_eq!(p.offset_for_caret(TextPosition::new(3)), caret.top_left());
}

#[test]
fn offset_rect_offset_round_trip() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, 120.0);
    for (i, _) in SENTENCE.char_indices() {
        let rect = p.caret_rect(TextPosition::new(i));
        let back = p.position_for_offset(rect.center());
        assert_eq!(back.offset, i, "offset {i} caret {rect:?}");
    }
}

#[test]
fn boxes_for_wrapped_range_one_per_line() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, 120.0);
    let boxes = p.boxes_for_range(0, SENTENCE.len());
    assert_eq!(boxes.len(), p.line_count());
    for (b, line) in boxes.iter().zip(p.line_metrics()) {
        assert!(close(b.top, line.top, 1e-3));
        assert!(close(b.bottom, line.top + line.height, 1e-3));
        assert!(b.width() > 0.0);
    }
    let lines = p.line_metrics();
    // A range from the middle of line 0 to the middle of line 1.
    let start = lines[0].start_index + 2;
    let end = lines[1].start_index + 2;
    let partial = p.boxes_for_range(start, end);
    assert_eq!(partial.len(), 2);
    assert!(partial[0].left > 0.0);
    assert!(close(partial[1].left, 0.0, 1e-3));
    assert!(p.boxes_for_range(5, 5).is_empty());
    assert!(p.boxes_for_range(7, 3).is_empty());
}

#[test]
fn word_boundaries() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, "The quick brown", f64::INFINITY);
    assert_eq!(p.word_boundary(TextPosition::new(6)), 4..9);
    assert_eq!(p.word_boundary(TextPosition::new(0)), 0..3);
    assert_eq!(p.word_boundary(TextPosition::new(12)), 10..15);
    assert_eq!(p.word_boundary(TextPosition::new(15)), 15..15);
}

// Paint.

#[test]
fn paint_records_glyph_runs() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, SENTENCE, 120.0);
    let list = painted(&p, Offset::new(10.0, 20.0));
    let runs: Vec<_> = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawGlyphRun { run, origin, .. } => Some((run, *origin)),
            _ => None,
        })
        .collect();
    assert_eq!(runs.len(), p.glyph_runs().len());
    assert!(runs.len() >= p.line_count());
    for ((run, origin), positioned) in runs.iter().zip(p.glyph_runs()) {
        assert!(!run.glyphs.is_empty());
        assert_eq!(*origin, positioned.origin + Offset::new(10.0, 20.0));
        assert_eq!(run.font_size, 14.0);
        assert!(run.normalized_coords.is_empty());
        assert!(run.bounds.width() > 0.0 && run.bounds.height() > 0.0);
        assert!(run.glyphs.windows(2).all(|g| g[1].x > g[0].x));
        assert!(run.glyphs.iter().all(|g| g.y == 0.0));
    }
}

#[test]
fn same_font_reuses_font_blob() {
    let mut fonts = fonts();
    let a = plain(&mut fonts, "First", f64::INFINITY);
    let b = plain(&mut fonts, "Second paragraph", f64::INFINITY);
    let font_a = &a.glyph_runs()[0].run.font;
    let font_b = &b.glyph_runs()[0].run.font;
    assert_eq!(font_a.id(), font_b.id());
    assert_eq!(font_a.data().len(), test_fonts::REGULAR.len());
    assert_eq!(font_a.index(), 0);
}

#[test]
fn decorations_add_rects() {
    let mut fonts = fonts();
    let count_rects = |p: &Paragraph| {
        painted(p, Offset::ZERO)
            .ops()
            .iter()
            .filter(|op| matches!(op, DrawOp::DrawRect { .. }))
            .count()
    };
    let plain_p = plain(&mut fonts, "Decorated", f64::INFINITY);
    assert_eq!(count_rects(&plain_p), 0);
    let deco = |fonts: &mut FontCollection, decoration| {
        let span = TextSpan::text("Decorated").styled(
            TextStyle::new()
                .with_decoration(decoration)
                .with_decoration_color(Color::RED),
        );
        laid_out(fonts, &span, &ParagraphStyle::new(), f64::INFINITY)
    };
    let rect_of = |p: &Paragraph| {
        painted(p, Offset::ZERO)
            .ops()
            .iter()
            .find_map(|op| match op {
                DrawOp::DrawRect { rect, paint } => Some((*rect, paint.color)),
                _ => None,
            })
            .unwrap()
    };
    let under = deco(&mut fonts, TextDecoration::Underline);
    let over = deco(&mut fonts, TextDecoration::Overline);
    let through = deco(&mut fonts, TextDecoration::LineThrough);
    assert_eq!(count_rects(&under), 1);
    let baseline = under.alphabetic_baseline();
    let (u, color) = rect_of(&under);
    assert_eq!(color, Color::RED);
    assert!(u.top > baseline && u.bottom < under.height(), "{u:?}");
    assert!(close(u.width(), under.width(), 1e-3));
    let (o, _) = rect_of(&over);
    assert!(o.top < baseline - 10.0, "{o:?}");
    let (t, _) = rect_of(&through);
    assert!(t.bottom < baseline && t.top > o.bottom, "{t:?}");
}

#[test]
fn display_list_bounds_stay_inside_paragraph() {
    let mut fonts = fonts();
    let span = TextSpan::text(SENTENCE).styled(TextStyle::new().with_decoration(TextDecoration::Underline));
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), 150.0);
    let offset = Offset::new(5.0, 7.0);
    let bounds = painted(&p, offset).bounds();
    let paragraph = Rect::from_ltwh(offset.dx, offset.dy, p.width(), p.height()).inflate(1.0);
    assert!(bounds.width() > 0.0);
    assert_eq!(paragraph.intersect(bounds), bounds, "{bounds:?} vs {paragraph:?}");
}

// Empty and whitespace text.

#[test]
fn empty_text_has_one_line() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, "", 100.0);
    let reference = plain(&mut fonts, "x", 100.0);
    assert_eq!(p.line_count(), 1);
    assert_eq!(p.height(), reference.height());
    assert_eq!(p.longest_line(), 0.0);
    assert_eq!(p.min_intrinsic_width(), 0.0);
    assert_eq!(p.max_intrinsic_width(), 0.0);
    assert!(p.glyph_runs().is_empty());
    assert_eq!(p.position_for_offset(Offset::new(50.0, 5.0)).offset, 0);
    assert_eq!(p.caret_rect(TextPosition::new(0)).left, 0.0);
    assert!(p.boxes_for_range(0, 10).is_empty());
    assert_eq!(p.word_boundary(TextPosition::new(0)), 0..0);
    assert!(painted(&p, Offset::ZERO).is_empty());
    // An empty span tree behaves the same.
    let tree = laid_out(&mut fonts, &TextSpan::default(), &ParagraphStyle::new(), 100.0);
    assert_eq!(tree.line_count(), 1);
    assert_eq!(tree.height(), p.height());
}

#[test]
fn whitespace_only_text() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, "   ", 100.0);
    assert_eq!(p.line_count(), 1);
    assert!(p.height() > 0.0);
    assert_eq!(p.min_intrinsic_width(), 0.0);
    let p = plain(&mut fonts, " \n \n", 0.0);
    assert_eq!(p.line_count(), 3);
}

#[test]
fn before_layout_everything_is_empty() {
    let p = Paragraph::new(&TextSpan::text("Hi"), &ParagraphStyle::new(), &TextStyle::new());
    assert_eq!(p.line_count(), 0);
    assert_eq!(p.height(), 0.0);
    assert_eq!(p.width(), 0.0);
    assert!(p.line_metrics().is_empty());
    assert_eq!(p.position_for_offset(Offset::new(1.0, 1.0)).offset, 0);
    assert_eq!(p.caret_rect(TextPosition::new(1)), Rect::ZERO);
    assert!(p.boxes_for_range(0, 2).is_empty());
}

#[test]
fn odd_widths_do_not_panic() {
    let mut fonts = fonts();
    for width in [0.0, -5.0, f64::NAN, 1e-6, 1e300] {
        let p = plain(&mut fonts, SENTENCE, width);
        assert!(p.line_count() >= 1);
        assert!(p.height().is_finite());
    }
}

// Determinism.

#[test]
fn layout_is_deterministic() {
    let mut fonts = fonts();
    let span = TextSpan::text("Deterministic ").with_children([TextSpan::text("layout").styled(
        TextStyle::new()
            .with_font_weight(FontWeight::BOLD)
            .with_color(Color::RED),
    )]);
    let a = laid_out(&mut fonts, &span, &ParagraphStyle::new(), 80.0);
    let b = laid_out(&mut fonts, &span, &ParagraphStyle::new(), 80.0);
    assert_eq!(a.glyph_runs(), b.glyph_runs());
    assert_eq!(a.line_metrics(), b.line_metrics());
    assert_eq!(painted(&a, Offset::ZERO), painted(&b, Offset::ZERO));
    // A separate collection shapes the same glyphs, with different blob ids.
    let mut other = FontCollection::with_test_fonts();
    let c = laid_out(&mut other, &span, &ParagraphStyle::new(), 80.0);
    for (x, y) in a.glyph_runs().iter().zip(c.glyph_runs()) {
        assert_eq!(x.run.glyphs, y.run.glyphs);
        assert_eq!(x.origin, y.origin);
        assert_ne!(x.run.font.id(), y.run.font.id());
    }
}

// Ellipsis.

fn ellipsis_style(max_lines: Option<usize>) -> ParagraphStyle {
    let style = ParagraphStyle::new().with_ellipsis("\u{2026}");
    match max_lines {
        Some(n) => style.with_max_lines(n),
        None => style,
    }
}

fn runs_on_line(p: &Paragraph, line: usize) -> Vec<&PositionedGlyphRun> {
    p.glyph_runs().iter().filter(|r| r.line_index == line).collect()
}

/// The right edge of the rightmost run on `line`.
fn line_right(p: &Paragraph, line: usize) -> f64 {
    runs_on_line(p, line)
        .iter()
        .map(|r| r.origin.dx + r.advance)
        .fold(0.0, f64::max)
}

#[test]
fn ellipsis_ends_the_last_line_when_max_lines_cuts() {
    let mut fonts = fonts();
    let p = laid_out(
        &mut fonts,
        &TextSpan::text(SENTENCE),
        &ellipsis_style(Some(2)),
        120.0,
    );
    assert_eq!(p.line_count(), 2);
    assert!(p.did_exceed_max_lines());
    assert_eq!(p.ellipsized_line(), Some(1));
    let last = runs_on_line(&p, 1);
    let ellipsis = last.last().expect("runs on the last line");
    assert!(ellipsis.is_ellipsis);
    assert_eq!(ellipsis.run.glyphs.len(), 1);
    assert!(ellipsis.text_range.is_empty());
    assert_eq!(p.glyph_runs().iter().filter(|r| r.is_ellipsis).count(), 1);
    // Everything on the line, ellipsis included, fits the width.
    assert!(line_right(&p, 1) <= 120.0 + 1e-3, "{}", line_right(&p, 1));
    let metrics = p.line_metrics();
    assert!(metrics[1].width <= 120.0 + 1e-3);
    assert!(close(metrics[1].left + metrics[1].width, line_right(&p, 1), 1e-3));
    // The ellipsis directly follows the kept text, with no space before it.
    let text_run = last[last.len() - 2];
    assert!(close(
        text_run.origin.dx + text_run.advance,
        ellipsis.origin.dx,
        1e-3
    ));
    assert!(!p.text()[text_run.text_range.clone()].ends_with(' '));
    // Line 0 is untouched.
    let full = laid_out(
        &mut fonts,
        &TextSpan::text(SENTENCE),
        &ParagraphStyle::new(),
        120.0,
    );
    assert_eq!(runs_on_line(&p, 0), runs_on_line(&full, 0));
}

#[test]
fn no_ellipsis_when_nothing_is_cut() {
    let mut fonts = fonts();
    for text in ["short", "one\ntwo"] {
        let p = laid_out(&mut fonts, &TextSpan::text(text), &ellipsis_style(Some(2)), 120.0);
        assert_eq!(p.ellipsized_line(), None, "{text}");
        assert!(p.glyph_runs().iter().all(|r| !r.is_ellipsis));
        let plain_p = laid_out(&mut fonts, &TextSpan::text(text), &ParagraphStyle::new(), 120.0);
        assert_eq!(p.glyph_runs(), plain_p.glyph_runs());
    }
    // Truncation without an ellipsis string adds none.
    let cut = laid_out(
        &mut fonts,
        &TextSpan::text(SENTENCE),
        &ParagraphStyle::new().with_max_lines(2),
        120.0,
    );
    assert!(cut.did_exceed_max_lines());
    assert_eq!(cut.ellipsized_line(), None);
}

#[test]
fn ellipsis_without_max_lines_is_one_line() {
    let mut fonts = fonts();
    let p = laid_out(
        &mut fonts,
        &TextSpan::text(SENTENCE),
        &ellipsis_style(None),
        150.0,
    );
    assert_eq!(p.line_count(), 1);
    assert!(p.did_exceed_max_lines());
    assert_eq!(p.ellipsized_line(), Some(0));
    assert!(line_right(&p, 0) <= 150.0 + 1e-3);
}

#[test]
fn ellipsis_cuts_a_word_too_long_for_the_line() {
    let mut fonts = fonts();
    let word = "Supercalifragilisticexpialidocious";
    let p = laid_out(&mut fonts, &TextSpan::text(word), &ellipsis_style(Some(1)), 80.0);
    assert!(!p.did_exceed_max_lines());
    assert_eq!(p.ellipsized_line(), Some(0));
    assert!(line_right(&p, 0) <= 80.0 + 1e-3);
    let kept = &p.glyph_runs()[0];
    assert!(!kept.is_ellipsis);
    assert!(kept.text_range.end < word.len() && kept.text_range.end > 3);
}

#[test]
fn ellipsis_at_very_narrow_widths() {
    let mut fonts = fonts();
    let ellipsis_width = {
        let p = plain(&mut fonts, "\u{2026}", f64::INFINITY);
        p.longest_line()
    };
    for width in [0.0, 1.0, ellipsis_width - 0.5, ellipsis_width + 0.5, 12.0] {
        let p = laid_out(
            &mut fonts,
            &TextSpan::text(SENTENCE),
            &ellipsis_style(Some(1)),
            width,
        );
        assert_eq!(p.line_count(), 1);
        assert_eq!(p.ellipsized_line(), Some(0));
        let runs = runs_on_line(&p, 0);
        assert!(runs.last().is_some_and(|r| r.is_ellipsis), "width {width}");
        if width >= ellipsis_width {
            assert!(line_right(&p, 0) <= width + 1e-3, "width {width}");
        } else {
            // Only the ellipsis is left, overflowing.
            assert_eq!(runs.len(), 1, "width {width}");
            assert_eq!(runs[0].origin.dx, 0.0);
        }
    }
}

#[test]
fn ellipsis_with_empty_text() {
    let mut fonts = fonts();
    let p = laid_out(&mut fonts, &TextSpan::text(""), &ellipsis_style(Some(1)), 50.0);
    assert_eq!(p.line_count(), 1);
    assert_eq!(p.ellipsized_line(), None);
    assert!(p.glyph_runs().is_empty());
}

#[test]
fn ellipsis_after_a_hard_break_at_unbounded_width() {
    let mut fonts = fonts();
    let p = laid_out(
        &mut fonts,
        &TextSpan::text("one\ntwo\nthree"),
        &ellipsis_style(Some(2)),
        f64::INFINITY,
    );
    assert_eq!(p.line_count(), 2);
    assert_eq!(p.ellipsized_line(), Some(1));
    let line = runs_on_line(&p, 1);
    assert_eq!(&p.text()[line[0].text_range.clone()], "two");
    assert!(line[1].is_ellipsis);
}

#[test]
fn ellipsis_takes_the_style_at_the_cut() {
    let mut fonts = fonts();
    let span = TextSpan::text("Red words then ")
        .styled(TextStyle::new().with_color(Color::RED))
        .with_children([TextSpan::text("blue words that go on and on")
            .styled(TextStyle::new().with_color(Color::BLUE).with_font_size(20.0))]);
    let p = laid_out(&mut fonts, &span, &ellipsis_style(Some(1)), 200.0);
    let ellipsis = p.glyph_runs().iter().find(|r| r.is_ellipsis).expect("ellipsis");
    assert_eq!(ellipsis.color, Color::BLUE);
    assert_eq!(ellipsis.run.font_size, 20.0);
}

#[test]
fn ellipsized_line_is_realigned() {
    let mut fonts = fonts();
    let width = 150.0;
    for (align, expected) in [
        (TextAlign::Center, 0.5),
        (TextAlign::Right, 1.0),
        (TextAlign::Left, 0.0),
    ] {
        let style = ellipsis_style(Some(1)).with_text_align(align);
        let p = laid_out(&mut fonts, &TextSpan::text(SENTENCE), &style, width);
        let line = p.line_metrics()[0];
        assert!(
            close(line.left, (width - line.width) * expected, 1e-3),
            "{align:?} {line:?}"
        );
        let runs = runs_on_line(&p, 0);
        assert!(close(runs[0].origin.dx, line.left, 1e-3), "{align:?}");
        assert!(
            close(line_right(&p, 0), line.left + line.width, 1e-3),
            "{align:?}"
        );
    }
}

#[test]
fn rtl_ellipsis_goes_on_the_left() {
    let mut fonts = fonts();
    let style = ellipsis_style(Some(1)).with_text_direction(TextDirection::Rtl);
    let p = laid_out(&mut fonts, &TextSpan::text(SENTENCE), &style, 150.0);
    assert_eq!(p.ellipsized_line(), Some(0));
    let runs = runs_on_line(&p, 0);
    let ellipsis = runs.iter().find(|r| r.is_ellipsis).expect("ellipsis");
    let text_left = runs
        .iter()
        .filter(|r| !r.is_ellipsis)
        .map(|r| r.origin.dx)
        .fold(f64::INFINITY, f64::min);
    assert!(ellipsis.origin.dx < text_left);
    assert!(close(ellipsis.origin.dx + ellipsis.advance, text_left, 1e-3));
    assert!(line_right(&p, 0) <= 150.0 + 1e-3);
    // Start alignment in RTL is the right edge.
    assert!(close(line_right(&p, 0), 150.0, 1e-3));
}

#[test]
fn ellipsis_is_painted_and_decorated() {
    let mut fonts = fonts();
    let span = TextSpan::text(SENTENCE).styled(TextStyle::new().with_decoration(TextDecoration::UNDERLINE));
    let p = laid_out(&mut fonts, &span, &ellipsis_style(Some(1)), 150.0);
    let list = painted(&p, Offset::ZERO);
    let glyph_runs = list
        .ops()
        .iter()
        .filter(|op| matches!(op, DrawOp::DrawGlyphRun { .. }))
        .count();
    assert_eq!(glyph_runs, p.glyph_runs().len());
    let underline_right = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, .. } => Some(rect.right),
            _ => None,
        })
        .fold(0.0, f64::max);
    assert!(close(underline_right, line_right(&p, 0), 1e-3));
}

// Width between a minimum and a maximum.

#[test]
fn layout_with_min_width_takes_the_text_width() {
    let mut fonts = fonts();
    let mut p = Paragraph::new(
        &TextSpan::text("Short"),
        &ParagraphStyle::new(),
        &TextStyle::new(),
    );
    p.layout_with_min_width(&mut fonts, 0.0, 300.0);
    assert!(close(p.width(), p.max_intrinsic_width(), 1e-6));
    assert!(p.width() < 100.0);
    assert_eq!(p.line_count(), 1);
    // A min width above the text width wins.
    p.layout_with_min_width(&mut fonts, 120.0, 300.0);
    assert_eq!(p.width(), 120.0);
    // Tight.
    p.layout_with_min_width(&mut fonts, 200.0, 200.0);
    assert_eq!(p.width(), 200.0);
    // Min above max counts as max.
    p.layout_with_min_width(&mut fonts, 500.0, 50.0);
    assert_eq!(p.width(), 50.0);

    // Wrapped text takes the max width.
    let mut long = Paragraph::new(
        &TextSpan::text(SENTENCE),
        &ParagraphStyle::new(),
        &TextStyle::new(),
    );
    long.layout_with_min_width(&mut fonts, 0.0, 120.0);
    assert_eq!(long.width(), 120.0);
    assert!(long.line_count() > 2);
}

#[test]
fn layout_with_min_width_centers_inside_the_text_width() {
    let mut fonts = fonts();
    let style = ParagraphStyle::new().with_text_align(TextAlign::Center);
    let mut p = Paragraph::new(&TextSpan::text("Wide line\nab"), &style, &TextStyle::new());
    p.layout_with_min_width(&mut fonts, 0.0, 500.0);
    let lines = p.line_metrics();
    assert!(close(lines[0].left, 0.0, 0.5), "{lines:?}");
    assert!(close(lines[1].left, (p.width() - lines[1].width) / 2.0, 0.01));
}

#[test]
fn layout_with_min_width_keeps_truncation() {
    let mut fonts = fonts();
    let mut p = Paragraph::new(
        &TextSpan::text("one\ntwo\nthree"),
        &ellipsis_style(Some(1)),
        &TextStyle::new(),
    );
    p.layout_with_min_width(&mut fonts, 0.0, 300.0);
    assert_eq!(p.ellipsized_line(), Some(0));
    assert!(p.width() < 100.0);
    assert!(close(p.width(), p.line_metrics()[0].width, 1e-3));
    assert_eq!(&p.text()[p.glyph_runs()[0].text_range.clone()], "one");
}

// Text scale.

#[test]
fn text_scale_factor_scales_font_sizes() {
    let mut fonts = fonts();
    let span = TextSpan::text("Scaled").styled(TextStyle::new().with_font_size(10.0));
    let mut p = Paragraph::new_scaled(&span, &ParagraphStyle::new(), &TextStyle::new(), 2.0);
    p.layout(&mut fonts, f64::INFINITY);
    assert_eq!(p.glyph_runs()[0].run.font_size, 20.0);
    let reference = sized(&mut fonts, "Scaled", 20.0);
    assert!(close(p.width(), reference.width(), 1e-3));
    for bad in [0.0, -1.0, f64::NAN] {
        let mut q = Paragraph::new_scaled(&span, &ParagraphStyle::new(), &TextStyle::new(), bad);
        q.layout(&mut fonts, f64::INFINITY);
        assert_eq!(q.glyph_runs()[0].run.font_size, 10.0);
    }
}

#[test]
fn ideographic_baseline_is_below_alphabetic() {
    let mut fonts = fonts();
    let p = plain(&mut fonts, "Base", f64::INFINITY);
    let line = p.line_metrics()[0];
    assert!(close(
        p.ideographic_baseline(),
        p.alphabetic_baseline() + line.descent,
        1e-9
    ));
    assert!(p.ideographic_baseline() > p.alphabetic_baseline());
}

// Decorations and backgrounds.

fn rects(p: &Paragraph) -> Vec<(Rect, Color)> {
    painted(p, Offset::ZERO)
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, paint } => Some((*rect, paint.color)),
            _ => None,
        })
        .collect()
}

fn decorated(fonts: &mut FontCollection, style: TextStyle) -> Paragraph {
    let span = TextSpan::text("Decorated").styled(style.with_decoration_color(Color::RED));
    laid_out(fonts, &span, &ParagraphStyle::new(), f64::INFINITY)
}

#[test]
fn combined_decorations_draw_one_line_each() {
    let mut fonts = fonts();
    let both = TextDecoration::combine([TextDecoration::UNDERLINE, TextDecoration::LINE_THROUGH]);
    let p = decorated(&mut fonts, TextStyle::new().with_decoration(both));
    let lines = rects(&p);
    assert_eq!(lines.len(), 2);
    let under = decorated(
        &mut fonts,
        TextStyle::new().with_decoration(TextDecoration::UNDERLINE),
    );
    let through = decorated(
        &mut fonts,
        TextStyle::new().with_decoration(TextDecoration::LINE_THROUGH),
    );
    assert_eq!(lines[0], rects(&under)[0]);
    assert_eq!(lines[1], rects(&through)[0]);
    let all = TextDecoration::UNDERLINE | TextDecoration::OVERLINE | TextDecoration::LINE_THROUGH;
    assert_eq!(
        rects(&decorated(&mut fonts, TextStyle::new().with_decoration(all))).len(),
        3
    );
    assert!(
        rects(&decorated(
            &mut fonts,
            TextStyle::new().with_decoration(TextDecoration::NONE)
        ))
        .is_empty()
    );
}

#[test]
fn double_decoration_draws_two_lines() {
    let mut fonts = fonts();
    let style = TextStyle::new()
        .with_decoration(TextDecoration::UNDERLINE)
        .with_decoration_style(TextDecorationStyle::Double);
    let p = decorated(&mut fonts, style);
    let lines = rects(&p);
    assert_eq!(lines.len(), 2);
    let (a, b) = (lines[0].0, lines[1].0);
    assert_eq!(a.height(), b.height());
    assert!(close(b.top - a.top, 2.0 * a.height(), 1e-9));
    assert_eq!((a.left, a.right), (b.left, b.right));
    let solid = decorated(
        &mut fonts,
        TextStyle::new().with_decoration(TextDecoration::UNDERLINE),
    );
    assert_eq!(a, rects(&solid)[0].0);
}

#[test]
fn decoration_thickness_multiplies() {
    let mut fonts = fonts();
    let thin = rects(&decorated(
        &mut fonts,
        TextStyle::new().with_decoration(TextDecoration::UNDERLINE),
    ))[0]
        .0;
    let style = TextStyle::new()
        .with_decoration(TextDecoration::UNDERLINE)
        .with_decoration_thickness(3.0);
    let thick = rects(&decorated(&mut fonts, style))[0].0;
    assert!(close(thick.height(), thin.height() * 3.0, 1e-9));
    assert_eq!(thick.top, thin.top);
    let through = |fonts: &mut FontCollection, t: f64| {
        let style = TextStyle::new()
            .with_decoration(TextDecoration::LINE_THROUGH)
            .with_decoration_thickness(t);
        rects(&decorated(fonts, style))[0].0
    };
    let a = through(&mut fonts, 1.0);
    let b = through(&mut fonts, 4.0);
    assert!(close(a.center().dy, b.center().dy, 1e-9));
    let none = TextStyle::new()
        .with_decoration(TextDecoration::UNDERLINE)
        .with_decoration_thickness(0.0);
    assert!(rects(&decorated(&mut fonts, none)).is_empty());
}

#[test]
fn dotted_dashed_and_wavy_decorations() {
    let mut fonts = fonts();
    let with = |fonts: &mut FontCollection, style| {
        decorated(
            fonts,
            TextStyle::new()
                .with_decoration(TextDecoration::UNDERLINE)
                .with_decoration_style(style),
        )
    };
    let solid = rects(&with(&mut fonts, TextDecorationStyle::Solid))[0].0;
    for style in [TextDecorationStyle::Dotted, TextDecorationStyle::Dashed] {
        let dashes = rects(&with(&mut fonts, style));
        assert!(dashes.len() > 3, "{style:?}");
        assert_eq!(dashes[0].0.left, solid.left);
        assert!(dashes.iter().all(|(r, c)| {
            *c == Color::RED
                && r.right <= solid.right + 1e-9
                && r.top == solid.top
                && r.height() == solid.height()
        }));
        for pair in dashes.windows(2) {
            assert!(pair[1].0.left > pair[0].0.right, "{style:?} gaps");
        }
    }
    let wavy = with(&mut fonts, TextDecorationStyle::Wavy);
    let list = painted(&wavy, Offset::ZERO);
    let paths: Vec<_> = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawPath { path, paint } => Some((path.bounds(), paint.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 1);
    let (bounds, paint) = &paths[0];
    assert!(paint.is_stroke());
    assert_eq!(paint.color, Color::RED);
    assert!(close(bounds.left, solid.left, 1e-9) && close(bounds.right, solid.right, 1e-9));
    assert!(bounds.height() > solid.height());
}

#[test]
fn background_colors_paint_behind_the_glyphs() {
    let mut fonts = fonts();
    let span = TextSpan::text("plain ").with_children([
        TextSpan::text("marked ").styled(TextStyle::new().with_background_color(Color::GREEN)),
        TextSpan::text("still ").styled(
            TextStyle::new()
                .with_background_color(Color::GREEN)
                .with_color(Color::RED),
        ),
        TextSpan::text("other").styled(TextStyle::new().with_background_color(Color::BLUE)),
    ]);
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    let list = painted(&p, Offset::new(3.0, 4.0));
    let ops = list.ops();
    let first_glyphs = ops
        .iter()
        .position(|op| matches!(op, DrawOp::DrawGlyphRun { .. }))
        .expect("glyphs");
    let backgrounds: Vec<(Rect, Color)> = ops[..first_glyphs]
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, paint } => Some((*rect, paint.color)),
            _ => None,
        })
        .collect();
    // The two green spans touch, so they are merged into one rectangle.
    assert_eq!(backgrounds.len(), 2, "{backgrounds:?}");
    let line = p.line_metrics()[0];
    let (green, blue) = (backgrounds[0], backgrounds[1]);
    assert_eq!(green.1, Color::GREEN);
    assert_eq!(blue.1, Color::BLUE);
    assert!(close(green.0.top, line.top + 4.0, 1e-9));
    assert!(close(green.0.bottom, line.top + line.height + 4.0, 1e-9));
    assert!(close(green.0.right, blue.0.left, 1e-3));
    let marked = &p.glyph_runs()[1];
    assert!(close(green.0.left, marked.origin.dx + 3.0, 1e-3));
    assert!(close(blue.0.right, line_right(&p, 0) + 3.0, 1e-3));
    assert!(
        ops[first_glyphs..]
            .iter()
            .all(|op| !matches!(op, DrawOp::DrawRect { .. }))
    );
}
