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
