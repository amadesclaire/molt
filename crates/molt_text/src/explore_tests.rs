use molt_core::{BoxConstraints, Color, Offset, Size};
use molt_paint::{Canvas, DrawOp};
use molt_render::RenderTree;
use super::*;

fn runs(p: &Paragraph) -> Vec<(usize, Vec<u32>, f64)> {
    p.glyph_runs().iter().map(|r| (r.run.glyphs.len(), r.run.glyphs.iter().map(|g| g.id).collect(), r.origin.dx)).collect()
}

#[test]
fn explore() {
    let mut fonts = FontCollection::with_test_fonts();
    let ten = TextStyle::new().with_font_size(10.0);
    let lay = |fonts: &mut FontCollection, span: TextSpan, ps: ParagraphStyle, w: f64| { let mut p = Paragraph::new(&span, &ps, &TextStyle::new()); p.layout(fonts, w); p };
    let p = lay(&mut fonts, TextSpan::text("fi office").styled(ten.clone()), ParagraphStyle::new(), f64::INFINITY);
    println!("liga on {:?} w={}", runs(&p), p.width());
    let p = lay(&mut fonts, TextSpan::text("fi office").styled(ten.clone().with_font_features(vec![FontFeature::no_ligatures()])), ParagraphStyle::new(), f64::INFINITY);
    println!("liga off {:?} w={}", runs(&p), p.width());
    let p = lay(&mut fonts, TextSpan::text("x 1/2 0").styled(ten.clone().with_font_features(vec![FontFeature::new(*b"frac", 1), FontFeature::new(*b"zero",1)])), ParagraphStyle::new(), f64::INFINITY);
    println!("frac {:?} w={}", runs(&p), p.width());
    let p = lay(&mut fonts, TextSpan::text("x 1/2 0").styled(ten.clone()), ParagraphStyle::new(), f64::INFINITY);
    println!("nofrac {:?} w={}", runs(&p), p.width());
    // newline boxes
    let p = lay(&mut fonts, TextSpan::text("ab\n\ncd").styled(ten.clone()), ParagraphStyle::new(), f64::INFINITY);
    println!("nl boxes 0..7 {:?}", p.text_boxes_for_range(0, 7));
    println!("nl boxes 3..4 {:?}", p.text_boxes_for_range(3, 4));
    println!("nl boxes 2..3 {:?}", p.text_boxes_for_range(2, 3));
    println!("lines {:?}", p.line_metrics().iter().map(|m| (m.top, m.height, m.width, m.left)).collect::<Vec<_>>());
    let p = lay(&mut fonts, TextSpan::text("ab\n\ncd").styled(ten.clone()), ParagraphStyle::new().with_text_direction(TextDirection::Rtl), 100.0);
    println!("rtl nl boxes 0..7 {:?}", p.text_boxes_for_range(0, 7));
    // ellipsis centered
    let ps = ParagraphStyle::new().with_text_align(TextAlign::Center).with_max_lines(1).with_ellipsis("\u{2026}");
    let p = lay(&mut fonts, TextSpan::text("Hello wonderful world of text").styled(ten.clone()), ps, 80.0);
    println!("ellipsis runs {:?}", p.glyph_runs().iter().map(|r| (r.origin, r.run.glyphs.len())).collect::<Vec<_>>());
    println!("ellipsis boxes 0..5 {:?} caret0 {:?} 0..29 {:?}", p.text_boxes_for_range(0, 5), p.caret_rect(TextPosition::new(0)), p.text_boxes_for_range(0, 29));
    // justify
    let ps = ParagraphStyle::new().with_text_align(TextAlign::Justify);
    let p = lay(&mut fonts, TextSpan::text("aa bb cc dd ee ff gg hh ii jj").styled(ten.clone()), ps, 60.0);
    println!("justify {:?}", p.line_metrics().iter().map(|m| (m.left, m.width, m.start_index, m.end_index)).collect::<Vec<_>>());
    // longest line
    let ps = ParagraphStyle::new().with_text_width_basis(TextWidthBasis::LongestLine);
    let mut p = Paragraph::new(&TextSpan::text("aa bb cc dd ee ff gg hh ii jj").styled(ten.clone()), &ps, &TextStyle::new());
    p.layout_with_min_width(&mut fonts, 0.0, 60.0);
    println!("longest width {} longest {}", p.width(), p.longest_line());
    let mut p = Paragraph::new(&TextSpan::text("aa bb cc dd ee ff gg hh ii jj").styled(ten.clone()), &ParagraphStyle::new(), &TextStyle::new());
    p.layout_with_min_width(&mut fonts, 0.0, 60.0);
    println!("parent width {} longest {}", p.width(), p.longest_line());
    // shadows
    let p = lay(&mut fonts, TextSpan::text("Hi").styled(ten.clone().with_shadows(vec![Shadow::new(Color::RED, Offset::new(2.0, 3.0), 0.0), Shadow::new(Color::BLUE, Offset::new(-1.0, 1.0), 4.0)])), ParagraphStyle::new(), f64::INFINITY);
    let mut c = Canvas::new(); p.paint(&mut c, Offset::new(5.0, 7.0)); let l = c.finish();
    for op in l.ops() { if let DrawOp::DrawGlyphRun { origin, paint, .. } = op { println!("glyph {origin:?} {:?} {:?}", paint.color, paint.mask_blur_sigma); } }
    // hebrew
    let mut f2 = FontCollection::with_test_fonts();
    println!("heb families {:?}", f2.register_font(test_fonts::HEBREW));
    let p = lay(&mut f2, TextSpan::text("ab שלום").styled(ten.clone()), ParagraphStyle::new(), f64::INFINITY);
    println!("heb runs {:?} fonts {:?}", runs(&p), p.glyph_runs().iter().map(|r| r.run.font.id()).collect::<Vec<_>>());
    let p = lay(&mut fonts, TextSpan::text("ab שלום").styled(ten.clone()), ParagraphStyle::new(), f64::INFINITY);
    println!("noheb runs {:?}", runs(&p));
    let _ = (BoxConstraints::tight(Size::ZERO), RenderTree::new());
}
