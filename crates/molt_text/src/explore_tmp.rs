use super::*;
use molt_core::Offset;
fn p(text: &str, width: f64) -> Paragraph {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(&TextSpan::text(text), &ParagraphStyle::new(), &TextStyle::new());
    p.layout(&mut fonts, width);
    p
}
#[test]
fn explore() {
    for (t, w) in [("Hello world", f64::INFINITY), ("", f64::INFINITY), ("ab\n", f64::INFINITY), ("one\ntwo", f64::INFINITY), ("first long line\nab\nthird long line", f64::INFINITY)] {
        let q = p(t, w);
        println!("== {t:?} h={} lines={}", q.height(), q.line_count());
        for l in q.line_metrics() { println!("  line {:?}", l); }
        let mut o = 0;
        loop {
            println!("  {o} down {:?} up {:?} lb {:?}", q.caret_rect(TextPosition::new(o)), q.caret_rect(TextPosition::upstream(o)), q.line_boundary(TextPosition::new(o)));
            if o >= t.len() { break; }
            o = q.next_grapheme_boundary(o);
        }
        println!("  pos(0,100) {:?}", q.position_for_offset(Offset::new(0.0, 100.0)));
    }
    let q = p("The quick brown fox jumps", 80.0);
    for l in q.line_metrics() { println!("  line {:?}", l); }
    println!("{:?}", q.text_boxes_for_range(4, 20));
    println!("{:?}", q.boxes_for_range(4, 20));
    for o in [9usize, 10, 15, 16] { println!("{o} {:?} {:?} {:?}", q.caret_rect(TextPosition::new(o)), q.caret_rect(TextPosition::upstream(o)), q.line_boundary(TextPosition::upstream(o))); }
    let e = p("a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b e\u{301}\u{302}x", f64::INFINITY);
    let mut o = 0; loop { println!("emoji {o} {:?} nv {:?}", e.caret_rect(TextPosition::new(o)), e.next_visual_position(TextPosition::new(o))); if o >= e.text().len() {break;} o = e.next_grapheme_boundary(o); }
    let w = p("Hello, world! It's 3.14 o'clock", f64::INFINITY);
    for o in [0usize, 3, 5, 6, 7, 12, 14, 16, 19, 21, 24] { println!("wb {o} {:?} seg {:?}", w.word_boundary(TextPosition::new(o)), word_segment_at(w.text(), o)); }
    let r = { let mut fonts = FontCollection::with_test_fonts(); let mut p = Paragraph::new(&TextSpan::text("abc \u{05D0}\u{05D1}\u{05D2} def"), &ParagraphStyle::new(), &TextStyle::new()); p.layout(&mut fonts, f64::INFINITY); p };
    let mut pos = TextPosition::new(0); for _ in 0..14 { println!("rtl {:?} x={}", pos, r.caret_rect(pos).left); pos = r.next_visual_position(pos); }
    println!("{:?}", r.text_boxes_for_range(0, r.text().len()));
}
