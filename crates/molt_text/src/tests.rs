use super::*;
use molt_core::Offset;

#[test]
fn explore() {
    let mut fonts = FontCollection::with_test_fonts();
    for t in ["", "   ", "Hello world", "a\n", "a\nb"] {
        let mut p = Paragraph::new(&TextSpan::text(t), &ParagraphStyle::new(), &TextStyle::new());
        p.layout(&mut fonts, f64::INFINITY);
        println!("{t:?}: w={} h={} lines={} base={} min={} max={} lm={:?}", p.width(), p.height(), p.line_count(), p.alphabetic_baseline(), p.min_intrinsic_width(), p.max_intrinsic_width(), p.line_metrics());
        println!("  runs={:?}", p.glyph_runs().iter().map(|r| (r.origin, r.advance, r.run.glyphs.len(), r.run.bounds)).collect::<Vec<_>>());
        println!("  pos left={:?} right={:?}", p.position_for_offset(Offset::new(-5.0, 5.0)), p.position_for_offset(Offset::new(500.0, 5.0)));
    }
    let mut p = Paragraph::new(&TextSpan::text("The quick brown fox jumps over the lazy dog"), &ParagraphStyle::new().with_max_lines(2), &TextStyle::new());
    p.layout(&mut fonts, 100.0);
    println!("{:?} exceed={}", p.line_metrics(), p.did_exceed_max_lines());
    println!("boxes {:?}", p.boxes_for_range(0, 30));
    println!("word {:?}", p.word_boundary(TextPosition::new(6)));
    println!("word {:?}", p.word_boundary(TextPosition::new(3)));
    let mut p = Paragraph::new(&TextSpan::text("x").styled(TextStyle::new().with_font_size(7.0)), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut fonts, 100.0);
    println!("small {:?}", p.line_metrics());
    let mut p = Paragraph::new(&TextSpan::text("A").with_children([TextSpan::text("x").styled(TextStyle::new().with_font_size(7.0))]), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut fonts, 100.0);
    println!("mixed {:?}", p.line_metrics());
}
