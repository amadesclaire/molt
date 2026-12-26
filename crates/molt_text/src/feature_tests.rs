//! Style interpolation, struts, height behavior, inline placeholders, fade
//! overflow, shadows, font settings, fallback, selection geometry, read
//! only editing, paragraph moves, handles and gesture selection, against
//! the bundled fonts.

#![allow(clippy::unwrap_used, reason = "test helpers fail the test on a broken tree")]

use std::time::Duration;

use molt_core::{BoxConstraints, Color, Offset, Rect, Size};
use molt_paint::{BlendMode, Canvas, DisplayList, DrawOp, Gradient, Shader};
use molt_render::{RenderColoredBox, RenderConstrainedBox, RenderId, RenderTree};

use super::*;
use crate::paragraph::ContentChange;

/// Noto Sans at 10 px: ascent 10.69, descent 2.93.
const ASCENT_10: f64 = 10.69;
const DESCENT_10: f64 = 2.93;
const LINE_10: f64 = ASCENT_10 + DESCENT_10;
/// Noto Sans line height at the default 14 px.
const LINE_14: f64 = 19.068;

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog while the cat watches";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3
}

fn assert_close(actual: f64, expected: f64) {
    assert!(close(actual, expected), "{actual} != {expected}");
}

fn assert_rect(actual: Rect, expected: (f64, f64, f64, f64)) {
    let (l, t, r, b) = expected;
    assert!(
        close(actual.left, l) && close(actual.top, t) && close(actual.right, r) && close(actual.bottom, b),
        "{actual:?} != {expected:?}"
    );
}

fn ten() -> TextStyle {
    TextStyle::new().with_font_size(10.0)
}

fn laid_out(fonts: &mut FontCollection, span: &TextSpan, style: &ParagraphStyle, width: f64) -> Paragraph {
    let mut p = Paragraph::new(span, style, &TextStyle::new());
    p.layout(fonts, width);
    p
}

fn lines(p: &Paragraph) -> Vec<(f64, f64, f64)> {
    p.line_metrics()
        .iter()
        .map(|m| (m.top, m.height, m.baseline))
        .collect()
}

fn assert_lines(p: &Paragraph, expected: &[(f64, f64, f64)]) {
    let actual = lines(p);
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            close(a.0, e.0) && close(a.1, e.1) && close(a.2, e.2),
            "{actual:?} != {expected:?}"
        );
    }
}

fn painted(p: &Paragraph, offset: Offset) -> DisplayList {
    let mut canvas = Canvas::new();
    p.paint(&mut canvas, offset);
    canvas.finish()
}

fn tree() -> RenderTree {
    let mut t = RenderTree::new();
    t.insert_service(FontCollection::with_test_fonts());
    t
}

fn hebrew_fonts() -> FontCollection {
    let mut fonts = FontCollection::with_test_fonts();
    assert_eq!(
        fonts.register_font(test_fonts::HEBREW),
        vec![test_fonts::HEBREW_FAMILY.to_owned()]
    );
    fonts
}

// TextStyle::lerp.

fn lerp_a() -> TextStyle {
    TextStyle::new()
        .with_color(Color::RED)
        .with_font_size(10.0)
        .with_font_family("A")
        .with_font_weight(FontWeight::W100)
        .with_letter_spacing(1.0)
        .with_height(1.0)
        .with_decoration(TextDecoration::UNDERLINE)
        .with_shadows(vec![Shadow::new(Color::BLACK, Offset::ZERO, 0.0)])
        .with_font_variations(vec![FontVariation::weight(100.0)])
        .with_font_features(vec![FontFeature::tabular_figures()])
}

fn lerp_b() -> TextStyle {
    TextStyle::new()
        .with_color(Color::BLUE)
        .with_font_size(20.0)
        .with_font_family("B")
        .with_font_weight(FontWeight::W900)
        .with_height(2.0)
        .with_word_spacing(4.0)
        .with_shadows(vec![Shadow::new(Color::WHITE, Offset::new(4.0, 8.0), 2.0)])
        .with_font_variations(vec![FontVariation::weight(900.0)])
}

#[test]
#[allow(clippy::too_many_lines, reason = "one table of expectations")]
fn lerp_table_between_two_styles() {
    let (a, b) = (lerp_a(), lerp_b());
    // t, size, weight, height, red, blue, family, shadow offset, shadow
    // blur, shadow gray, wght.
    let table = [
        (
            0.0,
            10.0,
            FontWeight::W100,
            1.0,
            1.0,
            0.0,
            "A",
            0.0,
            0.0,
            0.0,
            100.0,
        ),
        (
            0.25,
            12.5,
            FontWeight::W300,
            1.25,
            0.75,
            0.25,
            "A",
            1.0,
            0.5,
            0.25,
            300.0,
        ),
        (
            0.5,
            15.0,
            FontWeight::W500,
            1.5,
            0.5,
            0.5,
            "B",
            2.0,
            1.0,
            0.5,
            500.0,
        ),
        (
            0.75,
            17.5,
            FontWeight::W700,
            1.75,
            0.25,
            0.75,
            "B",
            3.0,
            1.5,
            0.75,
            700.0,
        ),
        (
            1.0,
            20.0,
            FontWeight::W900,
            2.0,
            0.0,
            1.0,
            "B",
            4.0,
            2.0,
            1.0,
            900.0,
        ),
    ];
    for (t, size, weight, height, red, blue, family, sx, blur, gray, wght) in table {
        let s = TextStyle::lerp(Some(&a), Some(&b), t).unwrap();
        assert_close(s.font_size.unwrap(), size);
        assert_eq!(s.font_weight, Some(weight), "t = {t}");
        assert_close(s.height.unwrap(), height);
        // A side without a number takes the other's.
        assert_close(s.letter_spacing.unwrap(), 1.0);
        assert_close(s.word_spacing.unwrap(), 4.0);
        let color = s.color.unwrap();
        assert!(
            close(f64::from(color.r), red) && close(f64::from(color.b), blue),
            "{color:?}"
        );
        assert_eq!(s.font_family.as_deref(), Some(family));
        let before = t < 0.5;
        assert_eq!(
            s.decoration,
            if before {
                Some(TextDecoration::UNDERLINE)
            } else {
                None
            }
        );
        assert_eq!(
            s.font_features,
            if before {
                Some(vec![FontFeature::tabular_figures()])
            } else {
                None
            }
        );
        let shadow = s.shadows.as_deref().unwrap()[0];
        assert_close(shadow.offset.dx, sx);
        assert_close(shadow.offset.dy, 2.0 * sx);
        assert_close(shadow.blur_radius, blur);
        assert_close(f64::from(shadow.color.g), gray);
        let variation = s.font_variations.as_deref().unwrap()[0];
        assert_eq!(variation.axis, *b"wght");
        assert_close(variation.value, wght);
    }
}

#[test]
fn lerp_with_a_missing_side_fades_colors_and_switches_the_rest() {
    let b = lerp_b();
    assert_eq!(TextStyle::lerp(None, None, 0.5), None);
    for (t, alpha, weight) in [
        (0.0, 0.0, FontWeight::W400),
        (0.25, 0.25, FontWeight::W500),
        (0.5, 0.5, FontWeight::W700),
        (0.75, 0.75, FontWeight::W800),
        (1.0, 1.0, FontWeight::W900),
    ] {
        let s = TextStyle::lerp(None, Some(&b), t).unwrap();
        let color = s.color.unwrap();
        assert!(
            close(f64::from(color.a), alpha) && close(f64::from(color.b), 1.0),
            "{color:?}"
        );
        // A missing weight counts as normal (index 3 of 0..=8).
        assert_eq!(s.font_weight, Some(weight), "t = {t}");
        // Sizes are not interpolated with one side missing: they switch.
        assert_eq!(s.font_size, (t >= 0.5).then_some(20.0));
        assert_eq!(s.shadows.is_some(), t >= 0.5);
        // A missing variation list switches, as `lerpFontVariations` does.
        assert_eq!(
            s.font_variations,
            (t >= 0.5).then(|| vec![FontVariation::weight(900.0)])
        );
    }
    let a = lerp_a();
    let s = TextStyle::lerp(Some(&a), None, 0.25).unwrap();
    assert_close(f64::from(s.color.unwrap().a), 0.75);
    assert_eq!(s.font_size, Some(10.0));
    assert_eq!(s.font_weight, Some(FontWeight::W200));
    let s = TextStyle::lerp(Some(&a), None, 0.75).unwrap();
    assert_eq!(s.font_size, None);
    assert_eq!(s.font_family, None);
}

#[test]
fn lerp_switches_inherit_at_the_midpoint() {
    let a = TextStyle::new().with_inherit(false);
    let b = TextStyle::new();
    assert!(!TextStyle::lerp(Some(&a), Some(&b), 0.49).unwrap().inherit);
    assert!(TextStyle::lerp(Some(&a), Some(&b), 0.5).unwrap().inherit);
}

#[test]
fn font_variation_lists_lerp_axis_by_axis() {
    let a = [FontVariation::weight(100.0), FontVariation::width(50.0)];
    let b = [FontVariation::width(150.0), FontVariation::slant(-10.0)];
    let mid = FontVariation::lerp_list(Some(&a), Some(&b), 0.5).unwrap();
    // Shared axes interpolate; the rest switch at the midpoint, a's axes
    // listed first as in Flutter's `lerpFontVariations`.
    assert_eq!(
        mid,
        vec![FontVariation::width(100.0), FontVariation::slant(-10.0)]
    );
    let early = FontVariation::lerp_list(Some(&a), Some(&b), 0.25).unwrap();
    assert_eq!(
        early,
        vec![FontVariation::weight(100.0), FontVariation::width(75.0)]
    );
}

#[test]
fn shadow_lists_of_different_lengths_fade_the_extra_shadows() {
    let a = [Shadow::new(Color::BLACK, Offset::new(2.0, 2.0), 4.0)];
    let b = [
        Shadow::new(Color::BLACK, Offset::new(4.0, 4.0), 8.0),
        Shadow::new(Color::RED, Offset::new(1.0, 1.0), 2.0),
    ];
    let mid = Shadow::lerp_list(Some(&a), Some(&b), 0.5).unwrap();
    assert_eq!(mid.len(), 2);
    assert_eq!(mid[0], Shadow::new(Color::BLACK, Offset::new(3.0, 3.0), 6.0));
    // The extra shadow scales up from nothing, Flutter's `Shadow.scale`:
    // offset and blur, not the color.
    assert_eq!(mid[1].offset, Offset::new(0.5, 0.5));
    assert_close(mid[1].blur_radius, 1.0);
    assert_eq!(mid[1].color, Color::RED);
    assert_close(Shadow::new(Color::BLACK, Offset::ZERO, 10.0).blur_sigma(), 6.2735);
}

// TextStyle::apply, merge and inherit.

#[test]
fn apply_scales_and_shifts_set_fields_only() {
    let base = TextStyle::new()
        .with_font_size(10.0)
        .with_letter_spacing(1.0)
        .with_height(1.5)
        .with_font_weight(FontWeight::W400)
        .with_color(Color::RED);
    let changes = TextStyleApply {
        font_size_factor: 2.0,
        font_size_delta: 1.0,
        letter_spacing_factor: 3.0,
        letter_spacing_delta: -0.5,
        height_factor: 2.0,
        font_weight_delta: 2,
        word_spacing_delta: 7.0,
        color: Some(Color::BLUE),
        ..TextStyleApply::default()
    };
    let s = base.apply(&changes);
    assert_eq!(s.font_size, Some(21.0));
    assert_eq!(s.letter_spacing, Some(2.5));
    assert_eq!(s.height, Some(3.0));
    assert_eq!(s.font_weight, Some(FontWeight::W600));
    assert_eq!(s.color, Some(Color::BLUE));
    // Unset fields stay unset (Flutter asserts instead).
    assert_eq!(s.word_spacing, None);
    // Weight steps clamp to the standard range.
    let heavy = TextStyle::new()
        .with_font_weight(FontWeight::W800)
        .apply(&TextStyleApply {
            font_weight_delta: 5,
            ..TextStyleApply::default()
        });
    assert_eq!(heavy.font_weight, Some(FontWeight::W900));
    assert_eq!(base.apply(&TextStyleApply::default()), base);
}

#[test]
fn merging_a_style_that_does_not_inherit_replaces_it() {
    let parent = TextStyle::new().with_color(Color::RED).with_font_size(20.0);
    let own = TextStyle::new().with_inherit(false).with_font_size(12.0);
    assert_eq!(parent.merge(&own), own);
    let inheriting = TextStyle::new().with_font_size(12.0);
    let merged = parent.merge(&inheriting);
    assert_eq!(merged.color, Some(Color::RED));
    assert_eq!(merged.font_size, Some(12.0));
}

// StrutStyle.

fn strut_paragraph(fonts: &mut FontCollection, size: f64, strut: StrutStyle) -> Paragraph {
    let span = TextSpan::text("Hello\nworld").styled(TextStyle::new().with_font_size(size));
    laid_out(
        fonts,
        &span,
        &ParagraphStyle::new().with_strut_style(strut),
        f64::INFINITY,
    )
}

#[test]
fn strut_sets_a_minimum_line_height() {
    let mut fonts = FontCollection::with_test_fonts();
    // 20 px at height 1.5: 30 px lines for 10 px text, the extra space split
    // evenly above and below the strut's own 27.24 px.
    let p = strut_paragraph(
        &mut fonts,
        10.0,
        StrutStyle::new().with_font_size(20.0).with_height(1.5),
    );
    assert_lines(&p, &[(0.0, 30.0, 22.76), (30.0, 30.0, 52.76)]);
    assert_close(p.height(), 60.0);
    // Taller text still grows the line.
    let p = strut_paragraph(&mut fonts, 20.0, StrutStyle::new().with_font_size(10.0));
    assert_lines(&p, &[(0.0, 27.24, 21.38), (27.24, 27.24, 48.62)]);
}

#[test]
fn forced_strut_fixes_every_line_height() {
    let mut fonts = FontCollection::with_test_fonts();
    let strut = StrutStyle::new()
        .with_font_size(10.0)
        .with_force_strut_height(true);
    let p = strut_paragraph(&mut fonts, 20.0, strut);
    assert_lines(
        &p,
        &[(0.0, LINE_10, ASCENT_10), (LINE_10, LINE_10, LINE_10 + ASCENT_10)],
    );
}

#[test]
fn strut_leading_adds_half_above_and_half_below() {
    let mut fonts = FontCollection::with_test_fonts();
    let p = strut_paragraph(
        &mut fonts,
        10.0,
        StrutStyle::new().with_font_size(10.0).with_leading(0.5),
    );
    let line = LINE_10 + 5.0;
    assert_lines(
        &p,
        &[(0.0, line, ASCENT_10 + 2.5), (line, line, line + ASCENT_10 + 2.5)],
    );
}

// TextHeightBehavior.

#[test]
fn text_height_behavior_trims_the_first_ascent_and_last_descent() {
    let mut fonts = FontCollection::with_test_fonts();
    // Height 2.0 at 10 px: 20 px lines with (20 - 13.62) / 2 = 3.19 px of
    // leading above and below the glyphs.
    let half_leading = (20.0 - LINE_10) / 2.0;
    let cases = [
        (true, true, 40.0, ASCENT_10 + half_leading),
        (false, true, 40.0 - half_leading, ASCENT_10),
        (true, false, 40.0 - half_leading, ASCENT_10 + half_leading),
        (false, false, 40.0 - 2.0 * half_leading, ASCENT_10),
    ];
    for (first, last, height, baseline) in cases {
        let behavior = TextHeightBehavior {
            apply_height_to_first_ascent: first,
            apply_height_to_last_descent: last,
            ..TextHeightBehavior::default()
        };
        let span = TextSpan::text("Hello\nworld").styled(ten().with_height(2.0));
        let style = ParagraphStyle::new().with_text_height_behavior(behavior);
        let p = laid_out(&mut fonts, &span, &style, f64::INFINITY);
        assert_close(p.height(), height);
        assert_close(p.alphabetic_baseline(), baseline);
        let m = p.line_metrics();
        assert_close(m[1].top, m[0].height);
        assert_close(m[1].top + m[1].height, height);
        // Carets stay inside the trimmed paragraph.
        assert_rect(p.caret_rect(TextPosition::new(0)), (0.0, 0.0, 0.0, m[0].height));
        let end = p.caret_rect(TextPosition::new(11));
        assert!(close(end.top, m[1].top) && close(end.bottom, height), "{end:?}");
    }
}

// Placeholders.

fn placeholder_text() -> TextSpan {
    TextSpan::from_children(vec![
        TextSpan::text("aaaa bbbb "),
        TextSpan::placeholder(PlaceholderAlignment::Middle, None),
        TextSpan::text(" cccc dddd eeee "),
        TextSpan::placeholder(PlaceholderAlignment::Bottom, None),
        TextSpan::text(" ffff"),
    ])
    .styled(ten())
}

fn colored_box(t: &mut RenderTree, size: Size, color: Color) -> RenderId {
    let sized = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(size)));
    let colored = t.insert(RenderColoredBox::new(color));
    t.append_child(sized, colored).unwrap();
    sized
}

#[test]
fn inline_children_are_laid_out_and_placed_in_a_wrapped_paragraph() {
    let mut t = tree();
    let p = t.insert(RenderParagraph::new(ParagraphConfig::new(placeholder_text())));
    let a = colored_box(&mut t, Size::new(40.0, 20.0), Color::RED);
    let b = colored_box(&mut t, Size::new(30.0, 6.0), Color::BLUE);
    t.append_child(p, a).unwrap();
    t.append_child(p, b).unwrap();
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(100.0, 300.0)))
        .unwrap();
    // Line 0 holds "aaaa bbbb " and the 20 px tall middle aligned box, whose
    // center sits (ascent - descent) / 2 above the baseline: the baseline
    // is 20 / 2 + 3.88 = 13.88 down and the line 20 px tall. Line 1 is
    // "cccc dddd eeee ", line 2 the bottom aligned box and " ffff".
    let o = t.object::<RenderParagraph>(p).unwrap();
    assert_lines(
        o.paragraph(),
        &[
            (0.0, 20.0, 13.88),
            (20.0, LINE_10, 20.0 + ASCENT_10),
            (20.0 + LINE_10, LINE_10, 20.0 + LINE_10 + ASCENT_10),
        ],
    );
    assert_close(size.width, 100.0);
    assert_close(size.height, 20.0 + 2.0 * LINE_10);
    let boxes = o.paragraph().placeholder_boxes();
    assert_eq!(boxes.len(), 2);
    assert_rect(boxes[0].rect, (52.24, 0.0, 92.24, 20.0));
    let bottom = 20.0 + 2.0 * LINE_10;
    assert_rect(boxes[1].rect, (0.0, bottom - 6.0, 30.0, bottom));
    assert_eq!(boxes[0].direction, TextDirection::Ltr);
    assert_eq!(
        o.child_offsets(),
        &[
            Some(Offset::new(52.24, 0.0)).map(|_| boxes[0].rect.top_left()),
            Some(boxes[1].rect.top_left())
        ]
    );
    assert_eq!(t.offset(a), Some(boxes[0].rect.top_left()));
    assert_eq!(t.offset(b), Some(boxes[1].rect.top_left()));
    assert_eq!(t.size(a), Some(Size::new(40.0, 20.0)));
    // The children paint after the text, at their boxes.
    let list = t.paint(p).unwrap();
    let rects: Vec<Rect> = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(rects, vec![boxes[0].rect, boxes[1].rect]);
    // Hits land on the child under the point, then the paragraph.
    let hit = t.hit_test(p, Offset::new(60.0, 10.0));
    let path: Vec<RenderId> = hit.path().clone();
    assert!(
        path.contains(&a) && path.contains(&p) && !path.contains(&b),
        "{path:?}"
    );
}

#[test]
fn baseline_aligned_placeholder_uses_the_child_baseline() {
    let mut fonts = FontCollection::with_test_fonts();
    let span = TextSpan::from_children(vec![
        TextSpan::text("ab"),
        TextSpan::placeholder(PlaceholderAlignment::Baseline, None),
        TextSpan::text("cd"),
    ])
    .styled(ten());
    let mut p = Paragraph::new(&span, &ParagraphStyle::new(), &TextStyle::new());
    p.set_placeholder_dimensions(&[PlaceholderDimensions {
        size: Size::new(10.0, 30.0),
        baseline_offset: Some(24.0),
    }]);
    p.layout(&mut fonts, f64::INFINITY);
    // 24 px above the baseline, 6 px below it; the text's descent (2.93)
    // fits inside.
    assert_lines(&p, &[(0.0, 30.0, 24.0)]);
    let rect = p.placeholder_box(0).unwrap().rect;
    assert_close(rect.top, 0.0);
    assert_close(rect.height(), 30.0);
    assert_close(rect.width(), 10.0);
    assert_eq!(p.placeholder_count(), 1);
    // The object replacement character is the placeholder's text.
    assert_eq!(p.text(), "ab\u{FFFC}cd");
}

#[test]
fn placeholders_cut_by_max_lines_have_no_box() {
    let mut t = tree();
    let config = ParagraphConfig::new(placeholder_text()).with_max_lines(2);
    let p = t.insert(RenderParagraph::new(config));
    let a = colored_box(&mut t, Size::new(40.0, 20.0), Color::RED);
    let b = colored_box(&mut t, Size::new(30.0, 6.0), Color::BLUE);
    t.append_child(p, a).unwrap();
    t.append_child(p, b).unwrap();
    t.layout(p, BoxConstraints::loose(Size::new(100.0, 300.0)))
        .unwrap();
    let o = t.object::<RenderParagraph>(p).unwrap();
    assert_eq!(o.child_offsets().len(), 2);
    assert!(o.child_offsets()[0].is_some());
    assert_eq!(o.child_offsets()[1], None);
}

// Fade overflow.

fn ellipsis_width(direction: TextDirection) -> f64 {
    let mut fonts = FontCollection::with_test_fonts();
    let p = laid_out(
        &mut fonts,
        &TextSpan::text(ELLIPSIS),
        &ParagraphStyle::new().with_text_direction(direction),
        f64::INFINITY,
    );
    p.width()
}

fn fade(
    direction: TextDirection,
    soft_wrap: bool,
    max_lines: Option<usize>,
    size: Size,
) -> (Size, DisplayList, Gradient) {
    let mut t = tree();
    let mut config = ParagraphConfig::new(TextSpan::text(SENTENCE))
        .with_overflow(TextOverflow::Fade)
        .with_text_direction(direction)
        .with_soft_wrap(soft_wrap);
    if let Some(lines) = max_lines {
        config = config.with_max_lines(lines);
    }
    let p = t.insert(RenderParagraph::new(config));
    let laid = t.layout(p, BoxConstraints::loose(size)).unwrap();
    let gradient = t
        .object::<RenderParagraph>(p)
        .unwrap()
        .overflow_shader()
        .unwrap()
        .clone();
    (laid, t.paint(p).unwrap(), gradient)
}

/// Checks Flutter's fade structure: a layer the size of the box, the clip,
/// the text, then the gradient drawn over the box with `DstIn`.
fn assert_fade_structure(list: &DisplayList, size: Size, from: Offset, to: Offset) {
    let ops = list.ops();
    let bounds = Rect::from_ltwh(0.0, 0.0, size.width, size.height);
    assert!(
        matches!(ops[0], DrawOp::SaveLayer { bounds: Some(b), opacity, blend_mode: BlendMode::SrcOver } if b == bounds && opacity == 1.0),
        "{:?}",
        ops[0]
    );
    assert_eq!(ops[1], DrawOp::ClipRect(bounds));
    let end = ops.len() - 1;
    assert_eq!(ops[end], DrawOp::Restore);
    let DrawOp::DrawRect { rect, paint } = &ops[end - 1] else {
        panic!("{:?}", ops[end - 1]);
    };
    assert_eq!(*rect, bounds);
    assert_eq!(paint.blend_mode, BlendMode::DstIn);
    let Some(Shader::Gradient(Gradient::Linear {
        from: f,
        to: t,
        stops,
        ..
    })) = &paint.shader
    else {
        panic!("{:?}", paint.shader);
    };
    assert!(
        close(f.dx, from.dx) && close(f.dy, from.dy) && close(t.dx, to.dx) && close(t.dy, to.dy),
        "{f:?} {t:?}"
    );
    assert_eq!(stops.len(), 2);
    assert_eq!(stops[0].color, Color::WHITE);
    assert_eq!(stops[1].color, Color::WHITE.with_alpha(0.0));
    // The text is drawn between the clip and the gradient, inside the layer.
    assert!(
        ops[2..end - 1]
            .iter()
            .all(|op| matches!(op, DrawOp::DrawGlyphRun { .. } | DrawOp::Transform(_)))
    );
    assert!(
        ops[2..end - 1]
            .iter()
            .any(|op| matches!(op, DrawOp::DrawGlyphRun { .. }))
    );
}

#[test]
fn fade_overflow_ltr_fades_the_last_ellipsis_width() {
    let (size, list, _) = fade(TextDirection::Ltr, false, None, Size::new(120.0, 100.0));
    assert_close(size.width, 120.0);
    assert_close(size.height, LINE_14);
    let w = ellipsis_width(TextDirection::Ltr);
    assert_close(w, 11.074);
    assert_fade_structure(&list, size, Offset::new(120.0 - w, 0.0), Offset::new(120.0, 0.0));
}

#[test]
fn fade_overflow_rtl_fades_the_left_edge() {
    let (size, list, _) = fade(TextDirection::Rtl, false, None, Size::new(120.0, 100.0));
    let w = ellipsis_width(TextDirection::Rtl);
    assert_fade_structure(&list, size, Offset::new(w, 0.0), Offset::ZERO);
}

#[test]
fn fade_overflow_of_cut_lines_fades_half_a_line_at_the_bottom() {
    let (size, list, _) = fade(TextDirection::Ltr, true, Some(2), Size::new(120.0, 100.0));
    assert_close(size.height, 2.0 * LINE_14);
    assert_fade_structure(
        &list,
        size,
        Offset::new(0.0, size.height - LINE_14 / 2.0),
        Offset::new(0.0, size.height),
    );
}

#[test]
fn fade_shader_is_dropped_when_the_text_fits() {
    let mut t = tree();
    let config = ParagraphConfig::new(TextSpan::text("Short")).with_overflow(TextOverflow::Fade);
    let p = t.insert(RenderParagraph::new(config));
    t.layout(p, BoxConstraints::loose(Size::new(200.0, 100.0)))
        .unwrap();
    assert!(
        t.object::<RenderParagraph>(p)
            .unwrap()
            .overflow_shader()
            .is_none()
    );
    let list = t.paint(p).unwrap();
    assert!(!list.ops().iter().any(|op| matches!(op, DrawOp::SaveLayer { .. })));
}

// Shadows.

#[test]
fn shadows_draw_offset_copies_under_the_text() {
    let mut fonts = FontCollection::with_test_fonts();
    let shadows = vec![
        Shadow::new(Color::RED, Offset::new(2.0, 3.0), 0.0),
        Shadow::new(Color::BLUE, Offset::new(-1.0, 1.0), 4.0),
    ];
    let span = TextSpan::text("Hi").styled(ten().with_shadows(shadows));
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    let list = painted(&p, Offset::new(5.0, 7.0));
    let runs: Vec<(Offset, Color, Option<f64>)> = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawGlyphRun { origin, paint, .. } => Some((*origin, paint.color, paint.mask_blur_sigma)),
            _ => None,
        })
        .collect();
    let baseline = 7.0 + ASCENT_10;
    assert_eq!(runs.len(), 3);
    assert!(close(runs[0].0.dx, 7.0) && close(runs[0].0.dy, baseline + 3.0));
    assert_eq!((runs[0].1, runs[0].2), (Color::RED, None));
    assert!(close(runs[1].0.dx, 4.0) && close(runs[1].0.dy, baseline + 1.0));
    assert_eq!(runs[1].1, Color::BLUE);
    // Flutter's convertRadiusToSigma: 4 * 0.57735 + 0.5.
    assert_close(runs[1].2.unwrap(), 2.8094);
    assert!(close(runs[2].0.dx, 5.0) && close(runs[2].0.dy, baseline));
    assert_eq!((runs[2].1, runs[2].2), (Color::BLACK, None));
}

// Font features, variations and fallback.

#[test]
fn font_features_reach_the_shaper() {
    let mut fonts = FontCollection::with_test_fonts();
    let glyphs = |fonts: &mut FontCollection, style: TextStyle, text: &str| {
        let p = laid_out(
            fonts,
            &TextSpan::text(text).styled(style),
            &ParagraphStyle::new(),
            f64::INFINITY,
        );
        (
            p.glyph_runs()[0]
                .run
                .glyphs
                .iter()
                .map(|g| g.id)
                .collect::<Vec<_>>(),
            p.width(),
        )
    };
    // Noto Sans ligates "fi" and "ffi" by default.
    let (ligated, _) = glyphs(&mut fonts, ten(), "fi office");
    assert_eq!(ligated.len(), 6);
    let (plain, _) = glyphs(
        &mut fonts,
        ten().with_font_features(vec![FontFeature::no_ligatures()]),
        "fi office",
    );
    assert_eq!(plain.len(), 9);
    // Fractions shrink "1/2" into fraction glyphs.
    let (_, wide) = glyphs(&mut fonts, ten(), "x 1/2 0");
    let (frac, narrow) = glyphs(
        &mut fonts,
        ten().with_font_features(vec![FontFeature::new(*b"frac", 1)]),
        "x 1/2 0",
    );
    assert_close(wide, 31.37);
    assert!(narrow < wide - 5.0, "{narrow}");
    assert_ne!(frac[2], 20);
}

#[test]
fn font_variation_changes_relayout_the_text() {
    let mut fonts = FontCollection::with_test_fonts();
    let span = TextSpan::text("abc").styled(ten());
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    let varied = TextSpan::text("abc").styled(ten().with_font_variations(vec![FontVariation::weight(700.0)]));
    // The static Noto Sans has no axes, so nothing visible changes, but the
    // settings take part in layout.
    assert_eq!(
        p.content_change(&varied, &TextStyle::new(), 1.0),
        ContentChange::Layout
    );
    assert_eq!(
        p.content_change(&span, &TextStyle::new(), 1.0),
        ContentChange::None
    );
}

#[test]
fn fallback_families_shape_characters_the_main_family_lacks() {
    let ten_style = ten();
    let text = TextSpan::text("ab \u{05E9}\u{05DC}\u{05D5}\u{05DD}").styled(ten_style.clone());
    // Without a Hebrew font the Hebrew letters are .notdef.
    let mut latin = FontCollection::with_test_fonts();
    let p = laid_out(&mut latin, &text, &ParagraphStyle::new(), f64::INFINITY);
    assert!(p.glyph_runs()[1].run.glyphs.iter().all(|g| g.id == 0));
    let mut fonts = hebrew_fonts();
    fonts.set_fallback_families([test_fonts::HEBREW_FAMILY]);
    assert_eq!(fonts.fallback_families(), &[test_fonts::HEBREW_FAMILY.to_owned()]);
    let p = laid_out(&mut fonts, &text, &ParagraphStyle::new(), f64::INFINITY);
    let runs = p.glyph_runs();
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[0].run.glyphs.iter().map(|g| g.id).collect::<Vec<_>>(),
        vec![68, 69, 3]
    );
    assert_eq!(
        runs[1].run.glyphs.iter().map(|g| g.id).collect::<Vec<_>>(),
        vec![23, 124, 55, 96]
    );
    assert_ne!(runs[0].run.font.id(), runs[1].run.font.id());
    assert_close(runs[1].origin.dx, 14.36);
    // A style's own fallback list works the same way.
    let mut fonts = hebrew_fonts();
    let span = TextSpan::text("\u{05D0}a").styled(
        ten_style
            .with_font_family(test_fonts::HEBREW_FAMILY)
            .with_font_family_fallback([test_fonts::FAMILY]),
    );
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    assert!(
        p.glyph_runs()
            .iter()
            .all(|r| r.run.glyphs.iter().all(|g| g.id != 0))
    );
}

// Width basis and justification.

#[test]
fn longest_line_width_basis_shrinks_to_the_widest_line() {
    let mut fonts = FontCollection::with_test_fonts();
    let span = TextSpan::text("aa bb cc dd ee ff gg hh ii jj").styled(ten());
    let mut parent = Paragraph::new(&span, &ParagraphStyle::new(), &TextStyle::new());
    parent.layout_with_min_width(&mut fonts, 0.0, 60.0);
    assert_close(parent.width(), 60.0);
    let style = ParagraphStyle::new().with_text_width_basis(TextWidthBasis::LongestLine);
    let mut longest = Paragraph::new(&span, &style, &TextStyle::new());
    longest.layout_with_min_width(&mut fonts, 0.0, 60.0);
    assert_close(longest.width(), 58.38);
    assert_close(longest.width(), longest.longest_line());
    // The RenderParagraph takes the same width.
    let mut t = tree();
    let options = ParagraphLayoutOptions {
        text_width_basis: TextWidthBasis::LongestLine,
        ..ParagraphLayoutOptions::default()
    };
    let p = t.insert(RenderParagraph::new(ParagraphConfig::new(span)).with_layout_options(options));
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(60.0, 100.0)))
        .unwrap();
    assert_close(size.width, 58.38);
}

#[test]
fn justified_lines_report_their_full_width() {
    let mut fonts = FontCollection::with_test_fonts();
    let span = TextSpan::text("aa bb cc dd ee ff gg hh ii jj").styled(ten());
    let style = ParagraphStyle::new().with_text_align(TextAlign::Justify);
    let p = laid_out(&mut fonts, &span, &style, 60.0);
    let widths: Vec<f64> = p.line_metrics().iter().map(|m| m.width).collect();
    assert_eq!(widths.len(), 3);
    assert_close(widths[0], 60.0);
    assert_close(widths[1], 60.0);
    // The last line is not justified.
    assert_close(widths[2], 5.16);
    // The glyphs reach the right edge, the trailing space hanging past it.
    let first = &p.glyph_runs()[0];
    assert_close(f64::from(first.run.glyphs.last().unwrap().x), 60.0);
}

// Selection boxes.

#[test]
fn selected_line_breaks_and_empty_lines_get_boxes() {
    let mut fonts = FontCollection::with_test_fonts();
    let span = TextSpan::text("ab\n\ncd").styled(ten());
    let p = laid_out(&mut fonts, &span, &ParagraphStyle::new(), f64::INFINITY);
    // A newline box is a quarter of the ascent plus descent wide.
    let nl = LINE_10 * 0.25;
    let ab = 11.76;
    let boxes = p.text_boxes_for_range(0, 7);
    assert_eq!(boxes.len(), 3);
    assert_rect(boxes[0].rect, (0.0, 0.0, ab + nl, LINE_10));
    assert_rect(boxes[1].rect, (0.0, LINE_10, nl, 2.0 * LINE_10));
    assert_rect(boxes[2].rect, (0.0, 2.0 * LINE_10, 10.95, 3.0 * LINE_10));
    // Only the trailing newline.
    let boxes = p.text_boxes_for_range(2, 3);
    assert_rect(boxes[0].rect, (ab, 0.0, ab + nl, LINE_10));
    // Only the empty line.
    let boxes = p.text_boxes_for_range(3, 4);
    assert_rect(boxes[0].rect, (0.0, LINE_10, nl, 2.0 * LINE_10));
}

#[test]
fn empty_line_box_in_rtl_sits_at_the_right_edge() {
    let mut fonts = FontCollection::with_test_fonts();
    let span = TextSpan::text("ab\n\ncd").styled(ten());
    let style = ParagraphStyle::new().with_text_direction(TextDirection::Rtl);
    let p = laid_out(&mut fonts, &span, &style, 100.0);
    let boxes = p.text_boxes_for_range(3, 4);
    assert_eq!(boxes.len(), 1);
    assert_rect(
        boxes[0].rect,
        (100.0 - LINE_10 * 0.25, LINE_10, 100.0, 2.0 * LINE_10),
    );
    assert_eq!(boxes[0].direction, TextDirection::Rtl);
}

#[test]
fn ellipsized_line_boxes_and_carets_follow_the_glyphs() {
    let mut fonts = FontCollection::with_test_fonts();
    let style = ParagraphStyle::new()
        .with_text_align(TextAlign::Center)
        .with_max_lines(1)
        .with_ellipsis(ELLIPSIS);
    let span = TextSpan::text("Hello wonderful world of text").styled(ten());
    let p = laid_out(&mut fonts, &span, &style, 80.0);
    let first = &p.glyph_runs()[0];
    let left = first.origin.dx;
    assert_close(left, 2.89);
    // Before the fix, boxes and carets used the line's position before it
    // was realigned around the ellipsis, 0.425 px to the left.
    let boxes = p.text_boxes_for_range(0, 5);
    assert_close(boxes[0].rect.left, left);
    assert_close(p.caret_rect(TextPosition::new(0)).left, left);
    assert_eq!(p.position_for_offset(Offset::new(left + 0.1, 5.0)).offset, 0);
    // Text cut by the ellipsis has no box: the selection ends where the
    // ellipsis starts.
    let ellipsis = &p.glyph_runs()[1];
    let all = p.text_boxes_for_range(0, 29);
    assert_eq!(all.len(), 1);
    assert_close(all[0].rect.right, ellipsis.origin.dx);
}

// Read-only editing.

#[test]
fn read_only_editor_refuses_edits_but_selects_and_copies() {
    let mut e = TextEditor::new("Hello world");
    e.read_only = true;
    e.set_selection(TextSelection::new(0, 5));
    e.insert_text("X");
    e.delete_backward();
    e.delete_forward();
    e.delete_word_backward();
    e.paste("pasted");
    e.set_composing_text("compose", None);
    e.commit_text("commit");
    assert_eq!(e.cut(), None);
    assert_eq!(e.text(), "Hello world");
    assert_eq!(e.selection(), TextSelection::new(0, 5));
    assert_eq!(e.copy().as_deref(), Some("Hello"));
    e.select_all();
    assert_eq!(e.selection(), TextSelection::new(0, 11));
    // An input method's edit only moves the selection.
    let delta = TextEditingDelta::Insertion {
        old_text: "Hello world".into(),
        inserted: "!".into(),
        offset: 11,
        selection: TextSelection::collapsed(12),
        composing: None,
    };
    e.apply_delta(&delta);
    assert_eq!(e.text(), "Hello world");
    assert_eq!(e.selection(), TextSelection::collapsed(11));
    let mut new_value = TextEditingValue::new("changed");
    new_value.selection = TextSelection::new(1, 3);
    e.apply_formatted(new_value, &[]);
    assert_eq!(e.text(), "Hello world");
    assert_eq!(e.selection(), TextSelection::new(1, 3));
}

#[test]
fn read_only_editor_does_not_undo() {
    let mut e = TextEditor::new("");
    e.record_history(Duration::ZERO);
    e.insert_text("abc");
    e.record_history(Duration::from_secs(1));
    e.read_only = true;
    assert!(!e.undo(Duration::from_secs(2)));
    assert_eq!(e.text(), "abc");
    e.read_only = false;
    assert!(e.undo(Duration::from_secs(3)));
    assert_eq!(e.text(), "");
}

#[test]
fn read_only_config_needs_no_layout() {
    let config = EditableConfig::new("abc");
    let r = RenderEditable::new(config.clone());
    assert!(!r.is_read_only());
    let read_only = config.with_read_only(true);
    assert_eq!(r.compare(&read_only), RenderEditableChange::None);
    assert!(RenderEditable::new(read_only).is_read_only());
}

// Paragraph moves.

#[test]
fn paragraph_moves_go_to_hard_line_edges_then_on() {
    let text = "one\ntwo two\nthree";
    let mut e = TextEditor::new(text);
    e.set_selection(TextSelection::collapsed(6));
    e.move_to_paragraph_start(false);
    assert_eq!(e.selection(), TextSelection::collapsed(4));
    e.move_to_paragraph_start(false);
    assert_eq!(e.selection(), TextSelection::collapsed(0));
    e.move_to_paragraph_start(false);
    assert_eq!(e.selection(), TextSelection::collapsed(0));
    e.set_selection(TextSelection::collapsed(6));
    e.move_to_paragraph_end(false);
    assert_eq!(e.selection(), TextSelection::collapsed(11));
    e.move_to_paragraph_end(false);
    assert_eq!(e.selection(), TextSelection::collapsed(17));
    e.move_to_paragraph_end(false);
    assert_eq!(e.selection(), TextSelection::collapsed(17));
    // Extending keeps the base.
    e.set_selection(TextSelection::collapsed(6));
    e.move_to_paragraph_end(true);
    assert_eq!(e.selection(), TextSelection::new(6, 11));
    e.move_to_paragraph_start(true);
    assert_eq!(e.selection(), TextSelection::new(6, 4));
}

// Selection handles.

fn editable(t: &mut RenderTree, config: EditableConfig, width: f64) -> RenderId {
    let id = t.insert(RenderEditable::new(config));
    t.layout(id, BoxConstraints::loose(Size::new(width, 200.0)))
        .unwrap();
    id
}

fn width_of(fonts: &mut FontCollection, text: &str) -> f64 {
    laid_out(
        fonts,
        &TextSpan::text(text),
        &ParagraphStyle::new(),
        f64::INFINITY,
    )
    .width()
}

#[test]
fn selection_endpoints_sit_under_the_first_and_last_boxes() {
    let mut t = tree();
    let id = editable(&mut t, EditableConfig::new("Hello world"), 200.0);
    let r = t.object::<RenderEditable>(id).unwrap();
    let hello = width_of(&mut FontCollection::with_test_fonts(), "Hello");
    let points = r.endpoints_for_selection(TextSelection::new(0, 5));
    assert_eq!(points.len(), 2);
    assert!(
        close(points[0].point.dx, 0.0) && close(points[0].point.dy, LINE_14),
        "{points:?}"
    );
    assert!(
        close(points[1].point.dx, hello) && close(points[1].point.dy, LINE_14),
        "{points:?}"
    );
    assert_eq!(points[0].direction, Some(TextDirection::Ltr));
    // A caret: one point a preferred line height below the caret's top.
    let points = r.endpoints_for_selection(TextSelection::collapsed(5));
    assert_eq!(points.len(), 1);
    assert!(
        close(points[0].point.dx, hello) && close(points[0].point.dy, LINE_14),
        "{points:?}"
    );
    assert_eq!(points[0].direction, None);
    assert!(r.selection_endpoints().is_empty());
}

#[test]
fn selection_endpoints_across_lines() {
    let mut t = tree();
    let config = EditableConfig::new("The quick brown fox jumps").with_max_lines(None);
    let id = editable(&mut t, config, 80.0);
    let r = t.object::<RenderEditable>(id).unwrap();
    let mut fonts = FontCollection::with_test_fonts();
    let points = r.endpoints_for_selection(TextSelection::new(4, 15));
    // "quick" starts at the width of "The " on line 0; the selection ends
    // after "brown" on line 1.
    assert!(close(points[0].point.dx, width_of(&mut fonts, "The ")) && close(points[0].point.dy, LINE_14));
    assert!(
        close(points[1].point.dx, width_of(&mut fonts, "brown")) && close(points[1].point.dy, 2.0 * LINE_14)
    );
}

#[test]
fn rtl_selection_endpoints_use_the_box_directions() {
    let mut t = RenderTree::new();
    let mut fonts = hebrew_fonts();
    fonts.set_fallback_families([test_fonts::HEBREW_FAMILY]);
    t.insert_service(fonts);
    let text = "\u{05E9}\u{05DC}\u{05D5}\u{05DD} abc";
    let config = EditableConfig::new(text).with_text_direction(TextDirection::Rtl);
    let id = editable(&mut t, config, 200.0);
    let r = t.object::<RenderEditable>(id).unwrap();
    // The Hebrew word, at the right: its start is the box's right edge.
    let points = r.endpoints_for_selection(TextSelection::new(0, 8));
    let boxes = r.boxes_for_range(0..8);
    assert_eq!(boxes.len(), 1);
    assert_eq!(points[0].direction, Some(TextDirection::Rtl));
    assert_close(points[0].point.dx, boxes[0].rect.right);
    assert_close(points[1].point.dx, boxes[0].rect.left);
    // Across the direction change the boxes come in visual order, as
    // `getBoxesForSelection` returns them: "abc" on the left, then the
    // space and the Hebrew word. Flutter takes the start of the first box
    // and the end of the last, whatever their directions.
    let all = r.boxes_for_range(0..text.len());
    assert_eq!(
        all.iter().map(|b| b.direction).collect::<Vec<_>>(),
        vec![TextDirection::Ltr, TextDirection::Rtl]
    );
    let points = r.endpoints_for_selection(TextSelection::new(0, text.len()));
    assert_eq!(points[0].direction, Some(TextDirection::Ltr));
    assert_close(points[0].point.dx, all[0].rect.left);
    assert_eq!(points[1].direction, Some(TextDirection::Rtl));
    assert_close(points[1].point.dx, all[1].rect.left);
}

// Gesture selection.

fn x_at(p: &Paragraph, offset: usize) -> f64 {
    p.caret_rect(TextPosition::new(offset)).left
}

#[test]
fn gesture_helpers_on_the_editor() {
    let mut fonts = FontCollection::with_test_fonts();
    let p = laid_out(
        &mut fonts,
        &TextSpan::text("The quick brown fox"),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    let y = LINE_14 / 2.0;
    let mut e = TextEditor::new("The quick brown fox");
    // A tap and a drag.
    e.select_position_at(&p, Offset::new(x_at(&p, 4) + 1.0, y), None);
    assert_eq!(e.selection(), TextSelection::collapsed(4));
    e.select_position_at(
        &p,
        Offset::new(x_at(&p, 4) + 1.0, y),
        Some(Offset::new(x_at(&p, 15) - 1.0, y)),
    );
    assert_eq!((e.selection().base, e.selection().extent), (4, 15));
    // Word edges: the nearer edge of the word under the point.
    e.select_word_edge(&p, Offset::new(x_at(&p, 4) + 1.0, y));
    assert_eq!(e.selection().extent, 4);
    e.select_word_edge(&p, Offset::new(x_at(&p, 9) - 1.0, y));
    assert_eq!(e.selection().extent, 9);
    assert!(e.selection().is_collapsed());
    // Whole words from a long press or a drag after a double tap.
    let in_quick = Offset::new(x_at(&p, 6), y);
    let in_fox = Offset::new(x_at(&p, 17), y);
    e.select_words_in_range(&p, in_quick, None);
    assert_eq!(e.selection(), TextSelection::new(4, 9));
    e.select_words_in_range(&p, in_quick, Some(in_fox));
    assert_eq!(e.selection(), TextSelection::new(4, 19));
    e.select_words_in_range(&p, in_fox, Some(in_quick));
    assert_eq!(e.selection(), TextSelection::new(19, 4));
    // Past the end of the text: a caret at the end.
    e.select_words_in_range(&p, Offset::new(500.0, y), None);
    assert_eq!(e.selection().extent, 19);
    assert!(e.selection().is_collapsed());
}

#[test]
fn gesture_helpers_on_the_render_editable() {
    let mut t = tree();
    let id = editable(&mut t, EditableConfig::new("The quick brown fox"), 300.0);
    let r = t.object::<RenderEditable>(id).unwrap();
    let mut fonts = FontCollection::with_test_fonts();
    let p = laid_out(
        &mut fonts,
        &TextSpan::text("The quick brown fox"),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    let y = LINE_14 / 2.0;
    let in_quick = Offset::new(x_at(&p, 6), y);
    let in_fox = Offset::new(x_at(&p, 17), y);
    assert_eq!(
        r.select_words_in_range(in_quick, Some(in_fox)),
        TextSelection::new(4, 19)
    );
    assert_eq!(r.select_position_at(in_quick, None).extent, 6);
    assert_eq!(
        r.select_word_edge(Offset::new(x_at(&p, 4) + 1.0, y)),
        TextSelection::collapsed(4)
    );
    // Obscured text selects all of it.
    let mut t = tree();
    let config = EditableConfig::new("secret words").with_obscure_text(true);
    let id = editable(&mut t, config, 300.0);
    let r = t.object::<RenderEditable>(id).unwrap();
    assert_eq!(
        r.select_words_in_range(Offset::new(5.0, y), None),
        TextSelection::new(0, 12)
    );
}
