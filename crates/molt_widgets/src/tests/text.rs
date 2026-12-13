//! Text widgets: sizes with the bundled test font, `DefaultTextStyle`
//! inheritance, line limits, and `Directionality`.

use molt_core::{AlignmentDirectional, Color, EdgeInsetsDirectional, Size, TextDirection};
use molt_render::{RenderPadding, RenderPositionedBox, StackParentData};
use molt_text::{
    FontCollection, Paragraph, ParagraphStyle, RenderParagraph, TextAlign, TextOverflow, TextSpan, TextStyle,
};

use super::{assert_consistent, find_one};
use crate::testing::WidgetTester;
use crate::{
    AlignDirectional, Center, DefaultTextStyle, Directionality, IntoWidget, PaddingDirectional,
    PositionedDirectional, RichText, SizedBox, Stack, Text,
};

/// Width and height of `text` laid out on one line with the test fonts.
fn reference(text: &str, style: &TextStyle) -> (f64, f64) {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(&TextSpan::text(text), &ParagraphStyle::new(), style);
    p.layout(&mut fonts, f64::INFINITY);
    (p.width(), p.height())
}

fn close(a: f64, b: f64) -> bool {
    // The font metrics are f32 values, so literals match to about 1e-5.
    (a - b).abs() < 1e-4
}

/// The render paragraph of the only `RichText`.
fn paragraph(t: &WidgetTester) -> &RenderParagraph {
    let id = t.render_id(find_one::<RichText>(t)).unwrap();
    t.owner().render_tree().object::<RenderParagraph>(id).unwrap()
}

#[test]
fn text_takes_the_size_of_its_string_in_the_test_font() {
    let mut t = WidgetTester::new();
    t.pump_widget(Center::new().child(Text::new("Hello"))).unwrap();
    let size = t.size(find_one::<Text>(&t)).unwrap();
    // Noto Sans Regular at the default 14 px.
    assert!(close(size.width, 33.964), "{size:?}");
    assert!(close(size.height, 19.068), "{size:?}");
    let (w, h) = reference("Hello", &TextStyle::new());
    assert_eq!(size, Size::new(w, h));
    assert!(!paragraph(&t).missing_fonts());

    t.pump_widget(Center::new().child(Text::new("Hello").style(TextStyle::new().with_font_size(20.0))))
        .unwrap();
    let size = t.size(find_one::<Text>(&t)).unwrap();
    assert!(close(size.width, 48.52), "{size:?}");
    assert!(close(size.height, 27.24), "{size:?}");
    assert_consistent(&t);
}

#[test]
fn text_inherits_and_rebuilds_with_default_text_style() {
    let mut t = WidgetTester::new();
    let app = |size: f64| {
        DefaultTextStyle::new(
            TextStyle::new().with_font_size(size),
            Center::new().child(Text::new("Hello").style(TextStyle::new().with_color(Color::WHITE))),
        )
    };
    t.pump_widget(app(20.0)).unwrap();
    let text = find_one::<Text>(&t);
    let size = t.size(text).unwrap();
    assert!(close(size.width, 48.52), "{size:?}");
    let base = &paragraph(&t).config().base_style;
    assert_eq!(base.font_size, Some(20.0));
    assert_eq!(
        base.color,
        Some(Color::WHITE),
        "the text's own style is merged on top"
    );

    let id = t.render_id(text).unwrap();
    t.pump_widget(app(14.0)).unwrap();
    assert_eq!(t.render_id(text), Some(id), "updated in place");
    let size = t.size(text).unwrap();
    assert!(close(size.width, 33.964), "{size:?}");
    assert_eq!(paragraph(&t).config().base_style.font_size, Some(14.0));
}

#[test]
fn default_text_style_merge_extends_the_enclosing_default() {
    let mut t = WidgetTester::new();
    t.pump_widget(
        DefaultTextStyle::new(
            TextStyle::new().with_font_size(20.0),
            DefaultTextStyle::merge(Center::new().child(Text::new("Hello")))
                .style(TextStyle::new().with_color(Color::WHITE))
                .max_lines(1)
                .text_align(TextAlign::Center),
        )
        .soft_wrap(false),
    )
    .unwrap();
    let config = paragraph(&t).config();
    assert_eq!(config.base_style.font_size, Some(20.0));
    assert_eq!(config.base_style.color, Some(Color::WHITE));
    assert_eq!(config.max_lines, Some(1));
    assert_eq!(config.text_align, TextAlign::Center);
    assert!(!config.soft_wrap, "inherited from the outer default");
}

#[test]
fn max_lines_and_ellipsis_pass_through() {
    let mut t = WidgetTester::new();
    let long = "Hello world Hello world Hello world";
    t.pump_widget(
        Center::new().child(
            SizedBox::from_options(Some(60.0), None)
                .child(Text::new(long).max_lines(1).overflow(TextOverflow::Ellipsis)),
        ),
    )
    .unwrap();
    let p = paragraph(&t);
    assert_eq!(p.config().max_lines, Some(1));
    assert_eq!(p.config().overflow, TextOverflow::Ellipsis);
    assert_eq!(p.paragraph().line_count(), 1);
    assert_eq!(p.paragraph().ellipsized_line(), Some(0));
    let (_, one_line) = reference("Hello", &TextStyle::new());
    let size = t.size(find_one::<Text>(&t)).unwrap();
    assert_eq!(size.width, 60.0);
    assert!(close(size.height, one_line), "{size:?}");

    // The same limit coming from the default text style.
    t.pump_widget(
        DefaultTextStyle::new(
            TextStyle::new(),
            Center::new().child(SizedBox::from_options(Some(60.0), None).child(Text::new(long))),
        )
        .max_lines(2)
        .overflow(TextOverflow::Ellipsis),
    )
    .unwrap();
    let p = paragraph(&t);
    assert_eq!(p.config().max_lines, Some(2));
    assert_eq!(p.paragraph().line_count(), 2);
    assert_eq!(p.paragraph().ellipsized_line(), Some(1));
}

#[test]
fn text_rich_and_scale() {
    let mut t = WidgetTester::new();
    let span = TextSpan::from_children([
        TextSpan::text("Hel"),
        TextSpan::text("lo").styled(TextStyle::new().with_color(Color::WHITE)),
    ]);
    t.pump_widget(Center::new().child(Text::rich(span).text_scale(2.0)))
        .unwrap();
    assert_eq!(paragraph(&t).config().text_scale_factor, 2.0);
    let size = t.size(find_one::<Text>(&t)).unwrap();
    let (w, _) = reference("Hello", &TextStyle::new().with_font_size(28.0));
    assert!(close(size.width, w), "{size:?} vs {w}");
}

#[test]
fn color_change_repaints_without_layout() {
    let mut t = WidgetTester::new();
    let app =
        |color: Color| Center::new().child(Text::new("Hello").style(TextStyle::new().with_color(color)));
    t.pump_widget(app(Color::BLACK)).unwrap();
    let id = t.render_id(find_one::<RichText>(&t)).unwrap();
    t.owner_mut().set_root(app(Color::WHITE)).unwrap();
    let tree = t.owner().render_tree();
    assert!(!tree.needs_layout(id), "a color change only repaints");
    assert!(tree.needs_paint(id));
    t.pump().unwrap();
    assert_eq!(paragraph(&t).config().base_style.color, Some(Color::WHITE));

    t.owner_mut()
        .set_root(Center::new().child(Text::new("Hello!").style(TextStyle::new().with_color(Color::WHITE))))
        .unwrap();
    assert!(
        t.owner().render_tree().needs_layout(id),
        "new text lays out again"
    );
}

#[test]
fn directionality_reaches_text_and_defaults_to_ltr() {
    let mut t = WidgetTester::new();
    t.pump_widget(Center::new().child(Text::new("Hello"))).unwrap();
    assert_eq!(paragraph(&t).config().text_direction, TextDirection::Ltr);

    let app = |d: TextDirection| Directionality::new(d, Center::new().child(Text::new("Hello")));
    t.pump_widget(app(TextDirection::Rtl)).unwrap();
    assert_eq!(paragraph(&t).config().text_direction, TextDirection::Rtl);
    let id = t.render_id(find_one::<RichText>(&t)).unwrap();
    t.pump_widget(app(TextDirection::Ltr)).unwrap();
    assert_eq!(t.render_id(find_one::<RichText>(&t)), Some(id));
    assert_eq!(paragraph(&t).config().text_direction, TextDirection::Ltr);

    // An explicit direction wins.
    t.pump_widget(Directionality::new(
        TextDirection::Rtl,
        Center::new().child(Text::new("Hello").direction(TextDirection::Ltr)),
    ))
    .unwrap();
    assert_eq!(paragraph(&t).config().text_direction, TextDirection::Ltr);
}

#[test]
fn directional_widgets_resolve_start_and_end() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let app = |d: TextDirection| {
        Directionality::new(
            d,
            AlignDirectional::new(AlignmentDirectional::CENTER_START).child(
                PaddingDirectional::new(EdgeInsetsDirectional::from_steb(10.0, 0.0, 0.0, 0.0))
                    .child(SizedBox::new(20.0, 20.0)),
            ),
        )
    };
    t.pump_widget(app(TextDirection::Ltr)).unwrap();
    let sized = find_one::<SizedBox>(&t);
    assert_eq!(t.rect(sized).map(|r| (r.left, r.top)), Some((10.0, 40.0)));

    t.pump_widget(app(TextDirection::Rtl)).unwrap();
    // Aligned to the right, padded on the right.
    assert_eq!(t.rect(sized).map(|r| (r.left, r.top)), Some((170.0, 40.0)));
    let tree = t.owner().render_tree();
    let padding = t.render_id(find_one::<PaddingDirectional>(&t)).unwrap();
    assert_eq!(
        tree.object::<RenderPadding>(padding).map(|p| p.padding.right),
        Some(10.0)
    );
    let align = t.render_id(find_one::<AlignDirectional>(&t)).unwrap();
    assert_eq!(
        tree.object::<RenderPositionedBox>(align).map(|a| a.alignment.x),
        Some(1.0)
    );

    t.pump_widget(Directionality::new(
        TextDirection::Rtl,
        Stack::new([PositionedDirectional::new(SizedBox::new(20.0, 20.0))
            .start(5.0)
            .top(7.0)
            .into_widget()]),
    ))
    .unwrap();
    let sized = find_one::<SizedBox>(&t);
    let id = t.render_id(sized).unwrap();
    assert_eq!(
        t.owner()
            .render_tree()
            .parent_data::<StackParentData>(id)
            .map(|d| (d.left, d.right)),
        Some((None, Some(5.0)))
    );
    assert_eq!(t.rect(sized).map(|r| (r.left, r.top)), Some((175.0, 7.0)));
    assert_consistent(&t);
}
