//! [`RenderParagraph`] in a real [`RenderTree`], with the bundled fonts.

#![allow(clippy::unwrap_used, reason = "test helpers fail the test on a broken tree")]

use molt_core::{Axis, BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, Offset, Size};
use molt_paint::{DisplayList, DrawOp};
use molt_render::{RenderFlex, RenderId, RenderPadding, RenderTree, TextBaseline};

use super::*;

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog while the cat watches";

fn tree() -> RenderTree {
    let mut t = RenderTree::new();
    t.insert_service(FontCollection::with_test_fonts());
    t
}

fn paragraph(t: &mut RenderTree, config: ParagraphConfig) -> RenderId {
    t.insert(RenderParagraph::new(config))
}

fn text(t: &mut RenderTree, s: &str) -> RenderId {
    paragraph(t, ParagraphConfig::new(TextSpan::text(s)))
}

fn object(t: &RenderTree, id: RenderId) -> &RenderParagraph {
    t.object::<RenderParagraph>(id).unwrap()
}

/// A standalone paragraph for `s`, laid out at `width`.
fn reference(s: &str, width: f64) -> Paragraph {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(&TextSpan::text(s), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut fonts, width);
    p
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

fn has_clip(list: &DisplayList) -> bool {
    list.ops().iter().any(|op| matches!(op, DrawOp::ClipRect(_)))
}

fn glyph_colors(list: &DisplayList) -> Vec<Color> {
    list.ops()
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawGlyphRun { paint, .. } => Some(paint.color),
            _ => None,
        })
        .collect()
}

// Sizing.

#[test]
fn narrow_text_takes_its_own_width_under_loose_constraints() {
    let mut t = tree();
    let p = text(&mut t, "Short");
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(300.0, 300.0)))
        .unwrap();
    let r = reference("Short", f64::INFINITY);
    assert!(close(size.width, r.max_intrinsic_width()), "{size:?}");
    assert!(size.width < 100.0);
    assert!(close(size.height, r.height()));
    let o = object(&t, p);
    assert!(!o.has_visual_overflow());
    assert!(!o.missing_fonts());
    assert!(!has_clip(&t.paint(p).unwrap()));
}

#[test]
fn wide_text_wraps_at_the_max_width() {
    let mut t = tree();
    let p = text(&mut t, SENTENCE);
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(120.0, 1000.0)))
        .unwrap();
    let r = reference(SENTENCE, 120.0);
    assert_eq!(size, Size::new(120.0, r.height()));
    assert_eq!(object(&t, p).paragraph().line_count(), r.line_count());
    assert!(r.line_count() > 2);
}

#[test]
fn tight_constraints_win() {
    let mut t = tree();
    let p = text(&mut t, "Hello");
    let size = t
        .layout(p, BoxConstraints::tight(Size::new(200.0, 50.0)))
        .unwrap();
    assert_eq!(size, Size::new(200.0, 50.0));
    assert_eq!(object(&t, p).paragraph().width(), 200.0);
    assert!(!object(&t, p).has_visual_overflow());

    // Too short a box overflows in height and clips.
    t.layout(p, BoxConstraints::tight(Size::new(200.0, 5.0))).unwrap();
    assert!(object(&t, p).did_overflow_height());
    assert!(!object(&t, p).did_overflow_width());
    assert!(has_clip(&t.paint(p).unwrap()));
}

#[test]
fn unbounded_constraints_are_one_line() {
    let mut t = tree();
    let p = text(&mut t, SENTENCE);
    let size = t.layout(p, BoxConstraints::UNBOUNDED).unwrap();
    let r = reference(SENTENCE, f64::INFINITY);
    assert_eq!(object(&t, p).paragraph().line_count(), 1);
    assert!(close(size.width, r.max_intrinsic_width()));
    assert!(close(size.height, r.height()));
}

#[test]
fn min_width_is_respected() {
    let mut t = tree();
    let p = text(&mut t, "Short");
    let size = t
        .layout(p, BoxConstraints::new(150.0, 300.0, 0.0, f64::INFINITY))
        .unwrap();
    assert_eq!(size.width, 150.0);
    assert_eq!(object(&t, p).paragraph().width(), 150.0);
}

#[test]
fn no_soft_wrap_stays_on_one_line_and_clips() {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text(SENTENCE)).with_soft_wrap(false),
    );
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(120.0, 300.0)))
        .unwrap();
    let o = object(&t, p);
    assert_eq!(o.paragraph().line_count(), 1);
    assert_eq!(size.width, 120.0);
    assert!(o.did_overflow_width());
    assert!(!o.did_overflow_height());
    let list = t.paint(p).unwrap();
    assert!(has_clip(&list));
    assert!(list.ops().iter().any(|op| matches!(
        op,
        DrawOp::ClipRect(rect) if *rect == molt_core::Rect::from_ltwh(0.0, 0.0, 120.0, size.height)
    )));
}

#[test]
fn ellipsis_without_soft_wrap_cuts_at_the_box_width() {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text(SENTENCE))
            .with_soft_wrap(false)
            .with_overflow(TextOverflow::Ellipsis),
    );
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(120.0, 300.0)))
        .unwrap();
    let o = object(&t, p);
    assert_eq!(o.paragraph().line_count(), 1);
    assert_eq!(o.paragraph().ellipsized_line(), Some(0));
    assert!(size.width <= 120.0);
    assert!(!o.did_overflow_width());
    assert!(o.did_overflow_height(), "cut off by the single line");
    let right = o
        .paragraph()
        .glyph_runs()
        .iter()
        .map(|r| r.origin.dx + r.advance)
        .fold(0.0, f64::max);
    assert!(right <= size.width + 1e-3);
}

#[test]
fn max_lines_overflows_in_height() {
    let mut t = tree();
    let config = ParagraphConfig::new(TextSpan::text(SENTENCE)).with_max_lines(2);
    let p = paragraph(&mut t, config.clone());
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(120.0, 1000.0)))
        .unwrap();
    let o = object(&t, p);
    assert_eq!(o.paragraph().line_count(), 2);
    assert!(close(size.height, o.paragraph().height()));
    assert!(o.did_overflow_height());
    assert!(has_clip(&t.paint(p).unwrap()));

    // Visible overflow does not clip, and switching to it only repaints.
    let change = RenderParagraph::update_in(&mut t, p, config.with_overflow(TextOverflow::Visible));
    assert_eq!(change, Some(RenderParagraphChange::Paint));
    assert!(!t.needs_layout(p));
    assert!(!has_clip(&t.paint(p).unwrap()));
}

#[test]
fn text_scale_factor_scales_the_box() {
    let mut t = tree();
    let one = text(&mut t, "Scale");
    let two = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text("Scale")).with_text_scale_factor(2.0),
    );
    let a = t.layout(one, BoxConstraints::UNBOUNDED).unwrap();
    let b = t.layout(two, BoxConstraints::UNBOUNDED).unwrap();
    assert!((b.width - 2.0 * a.width).abs() < 0.05, "{a:?} {b:?}");
    assert!((b.height - 2.0 * a.height).abs() < 0.05);
}

// Intrinsics, dry layout and baselines.

#[test]
fn intrinsics_match_the_paragraph() {
    let mut t = tree();
    let p = text(&mut t, SENTENCE);
    let unbounded = reference(SENTENCE, f64::INFINITY);
    // Asked before any layout, then after.
    assert!(close(
        t.min_intrinsic_width(p, f64::INFINITY),
        unbounded.min_intrinsic_width()
    ));
    t.layout(p, BoxConstraints::loose(Size::new(300.0, 300.0)))
        .unwrap();
    let lines_before = object(&t, p).paragraph().line_count();
    assert!(close(
        t.min_intrinsic_width(p, 10.0),
        unbounded.min_intrinsic_width()
    ));
    assert!(close(
        t.max_intrinsic_width(p, 10.0),
        unbounded.max_intrinsic_width()
    ));
    for width in [120.0, 200.0, f64::INFINITY] {
        let r = reference(SENTENCE, width);
        assert!(close(t.min_intrinsic_height(p, width), r.height()), "{width}");
        assert!(close(t.max_intrinsic_height(p, width), r.height()), "{width}");
    }
    // The real layout is untouched.
    assert_eq!(object(&t, p).paragraph().line_count(), lines_before);
    assert!(!t.needs_layout(p));
}

#[test]
fn intrinsic_height_without_soft_wrap_ignores_the_width() {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text(SENTENCE)).with_soft_wrap(false),
    );
    let one_line = reference(SENTENCE, f64::INFINITY).height();
    assert!(close(t.min_intrinsic_height(p, 50.0), one_line));
}

#[test]
fn dry_layout_matches_layout() {
    let constraints = [
        BoxConstraints::loose(Size::new(300.0, 300.0)),
        BoxConstraints::loose(Size::new(120.0, 300.0)),
        BoxConstraints::tight(Size::new(90.0, 40.0)),
        BoxConstraints::new(150.0, 300.0, 0.0, f64::INFINITY),
        BoxConstraints::UNBOUNDED,
        BoxConstraints::loose(Size::new(10.0, 10.0)),
    ];
    let configs = [
        ParagraphConfig::new(TextSpan::text(SENTENCE)),
        ParagraphConfig::new(TextSpan::text("Short")),
        ParagraphConfig::new(TextSpan::text(SENTENCE)).with_soft_wrap(false),
        ParagraphConfig::new(TextSpan::text(SENTENCE))
            .with_max_lines(2)
            .with_overflow(TextOverflow::Ellipsis),
    ];
    for config in configs {
        let mut t = tree();
        let p = paragraph(&mut t, config.clone());
        for c in constraints {
            let dry = t.dry_layout(p, c);
            let real = t.layout(p, c).unwrap();
            assert_eq!(dry, real, "{c:?} {config:?}");
        }
    }
}

#[test]
fn baseline_through_padding() {
    let mut t = tree();
    let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(3.0, 7.0, 0.0, 0.0)));
    let p = text(&mut t, "Baseline");
    t.append_child(pad, p).unwrap();
    assert_eq!(t.distance_to_baseline(pad, TextBaseline::Alphabetic), None);
    t.layout(pad, BoxConstraints::loose(Size::new(300.0, 300.0)))
        .unwrap();
    let r = reference("Baseline", f64::INFINITY);
    let alphabetic = t.distance_to_baseline(pad, TextBaseline::Alphabetic).unwrap();
    assert!(close(alphabetic, 7.0 + r.alphabetic_baseline()));
    let ideographic = t.distance_to_baseline(pad, TextBaseline::Ideographic).unwrap();
    assert!(close(ideographic, 7.0 + r.ideographic_baseline()));
    assert!(ideographic > alphabetic);
}

// Updates.

#[test]
fn only_layout_changes_relayout() {
    let mut t = tree();
    let base = ParagraphConfig::new(TextSpan::text("Hello ").with_children([TextSpan::text("world")]));
    let p = paragraph(&mut t, base.clone());
    t.layout(p, BoxConstraints::loose(Size::new(300.0, 300.0)))
        .unwrap();
    t.flush_paint(p).unwrap();
    assert!(!t.needs_layout(p) && !t.needs_paint(p));

    // Same content: nothing.
    assert_eq!(
        RenderParagraph::update_in(&mut t, p, base.clone()),
        Some(RenderParagraphChange::None)
    );
    assert!(!t.needs_layout(p) && !t.needs_paint(p));

    // Color only: repaint with the new color, no layout.
    let red = ParagraphConfig {
        text: TextSpan::text("Hello ")
            .with_children([TextSpan::text("world").styled(TextStyle::new().with_color(Color::RED))]),
        ..base.clone()
    };
    assert_eq!(object(&t, p).compare(&red), RenderParagraphChange::Paint);
    assert_eq!(
        RenderParagraph::update_in(&mut t, p, red.clone()),
        Some(RenderParagraphChange::Paint)
    );
    assert!(!t.needs_layout(p));
    assert!(t.needs_paint(p));
    assert_eq!(glyph_colors(&t.paint(p).unwrap()), [Color::BLACK, Color::RED]);

    // Decorations, backgrounds and the base color only repaint too.
    let decorated = red.clone().with_base_style(
        TextStyle::new()
            .with_color(Color::BLUE)
            .with_decoration(TextDecoration::UNDERLINE)
            .with_background_color(Color::GREEN),
    );
    assert_eq!(
        RenderParagraph::update_in(&mut t, p, decorated.clone()),
        Some(RenderParagraphChange::Paint)
    );
    assert!(!t.needs_layout(p));
    assert_eq!(glyph_colors(&t.paint(p).unwrap()), [Color::BLUE, Color::RED]);

    // Restructured spans with the same result: nothing.
    let mut flat = decorated.clone();
    flat.text = TextSpan::from_children([
        TextSpan::text("Hello "),
        TextSpan::text("world").styled(TextStyle::new().with_color(Color::RED)),
    ]);
    assert_eq!(object(&t, p).compare(&flat), RenderParagraphChange::None);

    // Layout changes.
    let cases = [
        ParagraphConfig {
            text: TextSpan::text("Hello there"),
            ..decorated.clone()
        },
        decorated
            .clone()
            .with_base_style(TextStyle::new().with_font_size(20.0)),
        decorated
            .clone()
            .with_base_style(TextStyle::new().with_font_weight(FontWeight::BOLD)),
        decorated
            .clone()
            .with_base_style(TextStyle::new().with_letter_spacing(1.0)),
        decorated.clone().with_text_align(TextAlign::Center),
        decorated.clone().with_max_lines(1),
        decorated.clone().with_soft_wrap(false),
        decorated.clone().with_text_scale_factor(1.5),
        decorated.clone().with_overflow(TextOverflow::Ellipsis),
    ];
    for case in cases {
        assert_eq!(
            object(&t, p).compare(&case),
            RenderParagraphChange::Layout,
            "{case:?}"
        );
    }
    let bigger = decorated.with_base_style(TextStyle::new().with_font_size(28.0));
    let before = t.size(p).unwrap();
    assert_eq!(
        RenderParagraph::update_in(&mut t, p, bigger),
        Some(RenderParagraphChange::Layout)
    );
    assert!(t.needs_layout(p));
    t.flush_layout().unwrap();
    assert!(t.size(p).unwrap().height > before.height);
}

#[test]
fn update_from_keeps_the_config() {
    let mut r = RenderParagraph::new(ParagraphConfig::new(TextSpan::text("a")));
    let next = ParagraphConfig::new(TextSpan::text("b")).with_max_lines(3);
    assert_eq!(r.update_from(next.clone()), RenderParagraphChange::Layout);
    assert_eq!(r.config(), &next);
    assert_eq!(r.paragraph().text(), "b");
    assert_eq!(r.paragraph().paragraph_style().max_lines, Some(3));
    assert_eq!(r.update_from(next.clone()), RenderParagraphChange::None);
    let mut t = RenderTree::new();
    let other = t.insert(RenderPadding::new(EdgeInsets::all(1.0)));
    assert_eq!(RenderParagraph::update_in(&mut t, other, next), None);
}

// Fonts.

#[test]
fn missing_font_service_lays_out_empty() {
    let mut t = RenderTree::new();
    let p = text(&mut t, "No fonts");
    assert_eq!(
        t.layout(p, BoxConstraints::loose(Size::new(100.0, 100.0))),
        Ok(Size::ZERO)
    );
    assert_eq!(
        t.layout(p, BoxConstraints::tight(Size::new(30.0, 20.0))),
        Ok(Size::new(30.0, 20.0))
    );
    let o = object(&t, p);
    assert!(o.missing_fonts());
    assert!(!o.has_visual_overflow());
    assert!(t.paint(p).unwrap().is_empty());
    assert_eq!(t.distance_to_baseline(p, TextBaseline::Alphabetic), None);
    assert_eq!(t.min_intrinsic_width(p, 10.0), 0.0);
    assert_eq!(t.max_intrinsic_height(p, 10.0), 0.0);
    let c = BoxConstraints::loose(Size::new(50.0, 50.0));
    assert_eq!(t.dry_layout(p, c), Size::ZERO);

    // Once the shell inserts the service, a relayout shows the text.
    t.insert_service(FontCollection::with_test_fonts());
    t.mark_needs_layout(p);
    let size = t
        .layout(p, BoxConstraints::loose(Size::new(100.0, 100.0)))
        .unwrap();
    assert!(size.width > 0.0 && size.height > 0.0);
    assert!(!object(&t, p).missing_fonts());
    assert!(!t.paint(p).unwrap().is_empty());
}

// In other render objects.

#[test]
fn natural_width_in_a_start_aligned_row() {
    let mut t = tree();
    let mut row = RenderFlex::new(Axis::Horizontal);
    row.cross_axis_alignment = CrossAxisAlignment::Start;
    let row = t.insert(row);
    let a = text(&mut t, "Short");
    let b = text(&mut t, "Longer text here");
    t.append_child(row, a).unwrap();
    t.append_child(row, b).unwrap();
    t.layout(row, BoxConstraints::loose(Size::new(400.0, 100.0)))
        .unwrap();
    let wa = reference("Short", f64::INFINITY).max_intrinsic_width();
    let wb = reference("Longer text here", f64::INFINITY).max_intrinsic_width();
    assert!(close(t.size(a).unwrap().width, wa));
    assert!(close(t.size(b).unwrap().width, wb));
    assert!(close(t.offset(b).unwrap().dx, wa));
    assert_eq!(t.offset(a).unwrap().dy, 0.0);
    assert_eq!(t.offset(b).unwrap().dy, 0.0);
}

// Hit testing and queries.

#[test]
fn hit_test_covers_the_box() {
    let mut t = tree();
    let pad = t.insert(RenderPadding::new(EdgeInsets::all(10.0)));
    let p = text(&mut t, "Tap me");
    t.append_child(pad, p).unwrap();
    let size = t
        .layout(pad, BoxConstraints::loose(Size::new(300.0, 300.0)))
        .unwrap();
    let hit = t.hit_test(pad, Offset::new(12.0, 12.0));
    assert_eq!(hit.path(), [p, pad]);
    assert_eq!(hit.target(), Some(p));
    // Inside the padding but outside the text box.
    assert_eq!(
        t.hit_test(pad, Offset::new(5.0, 5.0)).path(),
        Vec::<RenderId>::new()
    );
    assert!(t.hit_test(pad, Offset::new(size.width - 11.0, 12.0)).contains(p));
}

#[test]
fn queries_pass_through_to_the_paragraph() {
    let mut t = tree();
    let p = text(&mut t, SENTENCE);
    t.layout(p, BoxConstraints::loose(Size::new(120.0, 300.0)))
        .unwrap();
    let o = object(&t, p);
    let r = reference(SENTENCE, 120.0);
    for point in [
        Offset::new(5.0, 5.0),
        Offset::new(60.0, 30.0),
        Offset::new(500.0, 500.0),
    ] {
        assert_eq!(o.position_for_offset(point), r.position_for_offset(point));
    }
    let position = TextPosition::new(10);
    assert_eq!(o.caret_rect(position), r.caret_rect(position));
    assert_eq!(o.boxes_for_range(4, 30), r.boxes_for_range(4, 30));
    assert_eq!(o.word_boundary(position), 10..15);
    assert_eq!(o.word_boundary(position), r.word_boundary(position));
}
