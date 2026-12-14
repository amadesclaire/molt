use molt_core::{BoxConstraints, Color, Offset, Size};
use molt_render::{RenderColoredBox, RenderConstrainedBox, RenderTree};
use super::*;

#[test]
fn explore() {
    let mut fonts = FontCollection::with_test_fonts();
    let ten = TextStyle::new().with_font_size(10.0);
    // strut
    for (name, strut) in [
        ("h1.5@20", StrutStyle::new().with_font_size(20.0).with_height(1.5)),
        ("size10", StrutStyle::new().with_font_size(10.0)),
        ("size10force", StrutStyle::new().with_font_size(10.0).with_force_strut_height(true)),
        ("lead0.5", StrutStyle::new().with_font_size(10.0).with_leading(0.5)),
    ] {
        let size = if name.starts_with("size10") { 20.0 } else { 10.0 };
        let span = TextSpan::text("Hello\nworld").styled(TextStyle::new().with_font_size(size));
        let mut p = Paragraph::new(&span, &ParagraphStyle::new().with_strut_style(strut), &TextStyle::new());
        p.layout(&mut fonts, f64::INFINITY);
        println!("{name}: h={} lines={:?}", p.height(), p.line_metrics().iter().map(|m| (m.top, m.height, m.baseline, m.ascent, m.descent)).collect::<Vec<_>>());
    }
    for (f, l) in [(true, true), (false, true), (true, false), (false, false)] {
        let span = TextSpan::text("Hello\nworld").styled(ten.clone().with_height(2.0));
        let b = TextHeightBehavior { apply_height_to_first_ascent: f, apply_height_to_last_descent: l, ..TextHeightBehavior::default() };
        let mut p = Paragraph::new(&span, &ParagraphStyle::new().with_text_height_behavior(b), &TextStyle::new());
        p.layout(&mut fonts, f64::INFINITY);
        println!("thb {f} {l}: h={} base={} lines={:?} caret0={:?} caretEnd={:?}", p.height(), p.alphabetic_baseline(), p.line_metrics().iter().map(|m| (m.top, m.height, m.baseline)).collect::<Vec<_>>(), p.caret_rect(TextPosition::new(0)), p.caret_rect(TextPosition::new(11)));
    }
    // placeholders in RenderParagraph
    let mut t = RenderTree::new();
    t.insert_service(FontCollection::with_test_fonts());
    let span = TextSpan::from_children(vec![
        TextSpan::text("aaaa bbbb "),
        TextSpan::placeholder(PlaceholderAlignment::Middle, None),
        TextSpan::text(" cccc dddd eeee "),
        TextSpan::placeholder(PlaceholderAlignment::Bottom, None),
        TextSpan::text(" ffff"),
    ]).styled(ten.clone());
    let p = t.insert(RenderParagraph::new(ParagraphConfig::new(span)));
    let mut kids = vec![];
    for (w, h, c) in [(40.0, 20.0, Color::RED), (30.0, 6.0, Color::BLUE)] {
        let cb = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(w, h))));
        let col = t.insert(RenderColoredBox::new(c));
        t.append_child(cb, col).unwrap();
        t.append_child(p, cb).unwrap();
        kids.push(cb);
    }
    let size = t.layout(p, BoxConstraints::loose(Size::new(100.0, 300.0))).unwrap();
    let o = t.object::<RenderParagraph>(p).unwrap();
    println!("size {size:?} offsets {:?} boxes {:?} lines {:?}", o.child_offsets(), o.paragraph().placeholder_boxes(), o.paragraph().line_metrics().iter().map(|m| (m.top, m.height, m.baseline, m.start_index, m.end_index)).collect::<Vec<_>>());
    for k in kids { println!("kid offset {:?}", t.offset(k)); }
    let _ = Offset::ZERO;
}
