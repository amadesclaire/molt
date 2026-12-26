//! Golden images of `RenderParagraph` in real render trees: layout through
//! `RenderTree`, `RenderTree::paint`, `molt_vello::encode` and a GPU render.
//!
//! Goldens go under `tests/goldens/paragraph/` and, for `RenderEditable`,
//! `tests/goldens/editable/`. Run with `UPDATE_GOLDENS=1` to regenerate
//! them.

#![allow(clippy::unwrap_used, reason = "test helpers fail the test on a broken tree")]

use molt_core::{
    Affine, Axis, BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, MainAxisSize, Offset, Size,
    TextDirection,
};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_render::{
    FlexParentData, RenderColoredBox, RenderConstrainedBox, RenderFlex, RenderId, RenderPadding,
    RenderPositionedBox, RenderTree,
};
use molt_text::{
    EditableConfig, FontCollection, FontWeight, ParagraphConfig, PlaceholderAlignment, RenderEditable,
    RenderParagraph, Shadow, TextAlign, TextDecoration, TextDecorationStyle, TextEditor, TextOverflow,
    TextRange, TextSelection, TextSpan, TextStyle, test_fonts,
};
use vello::Scene;

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog, then naps in the warm afternoon sun.";

const PALE_YELLOW: Color = Color::from_rgba8(255, 246, 200, 255);
const PALE_BLUE: Color = Color::from_rgba8(220, 232, 255, 255);
const TEAL: Color = Color::from_rgba8(0, 128, 128, 255);
const ORANGE: Color = Color::from_rgba8(255, 140, 0, 255);
const HIGHLIGHT: Color = Color::from_rgba8(255, 235, 59, 255);
const MINT: Color = Color::from_rgba8(178, 235, 200, 255);

fn tree() -> RenderTree {
    let mut t = RenderTree::new();
    t.insert_service(FontCollection::with_test_fonts());
    t
}

/// Inserts `object` with `children` under it.
fn node(t: &mut RenderTree, object: impl molt_render::RenderObject, children: &[RenderId]) -> RenderId {
    let id = t.insert(object);
    for &child in children {
        t.append_child(id, child).unwrap();
    }
    id
}

fn paragraph(t: &mut RenderTree, config: ParagraphConfig) -> RenderId {
    t.insert(RenderParagraph::new(config))
}

fn sized(text: &str, size: f64) -> TextSpan {
    TextSpan::text(text).styled(TextStyle::new().with_font_size(size))
}

/// Lays `root` out within `width` x `height`, paints it and renders it on
/// white.
fn render(t: &mut RenderTree, root: RenderId, width: u32, height: u32) -> Vec<u8> {
    t.layout(
        root,
        BoxConstraints::loose(Size::new(f64::from(width), f64::from(height))),
    )
    .unwrap();
    let list = t.paint(root).unwrap();
    let mut scene = Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// Whether any pixel in rows `y0..y1` is darker than the light backgrounds.
fn has_dark_ink(rgba: &[u8], width: u32, y0: u32, y1: u32) -> bool {
    (y0..y1).any(|y| (0..width).any(|x| pixel(rgba, width, x, y).iter().all(|&v| v < 160)))
}

#[test]
fn padded_in_colored_box() {
    let mut t = tree();
    let p = paragraph(&mut t, ParagraphConfig::new(TextSpan::text(SENTENCE)));
    let pad = node(&mut t, RenderPadding::new(EdgeInsets::all(12.0)), &[p]);
    let root = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[pad]);
    let rgba = render(&mut t, root, 240, 110);
    assert_golden!("paragraph/padded_in_colored_box", rgba, 240, 110);
}

#[test]
fn centered_via_align() {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(sized("Centered\nin the box", 18.0)).with_text_align(TextAlign::Center),
    );
    let center = node(&mut t, RenderPositionedBox::center(), &[p]);
    let colored = node(&mut t, RenderColoredBox::new(PALE_BLUE), &[center]);
    let root = node(
        &mut t,
        RenderConstrainedBox::new(BoxConstraints::tight(Size::new(200.0, 100.0))),
        &[colored],
    );
    let rgba = render(&mut t, root, 200, 100);
    assert_golden!("paragraph/centered_via_align", rgba, 200, 100);
}

/// A 150 x 30 pale box at (10, 10) holding text that does not fit.
fn overflow_tree(overflow: TextOverflow) -> (RenderTree, RenderId, RenderId) {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text(
            "Overflowing text in a small fixed box, cut at its edge",
        ))
        .with_overflow(overflow),
    );
    let colored = node(&mut t, RenderColoredBox::new(PALE_BLUE), &[p]);
    let fixed = node(
        &mut t,
        RenderConstrainedBox::new(BoxConstraints::tight(Size::new(150.0, 30.0))),
        &[colored],
    );
    let root = node(&mut t, RenderPadding::new(EdgeInsets::all(10.0)), &[fixed]);
    (t, root, p)
}

#[test]
fn overflow_clip() {
    let (mut t, root, p) = overflow_tree(TextOverflow::Clip);
    let rgba = render(&mut t, root, 180, 90);
    assert!(t.object::<RenderParagraph>(p).unwrap().did_overflow_height());
    assert_golden!("paragraph/overflow_clip", rgba, 180, 90);
    // Clipped at the box's bottom edge, y = 40: no glyph ink below it.
    assert!(has_dark_ink(&rgba, 180, 10, 40));
    assert!(!has_dark_ink(&rgba, 180, 40, 90));
}

#[test]
fn overflow_ellipsis() {
    let (mut t, root, p) = overflow_tree(TextOverflow::Ellipsis);
    let rgba = render(&mut t, root, 180, 90);
    let object = t.object::<RenderParagraph>(p).unwrap();
    assert_eq!(object.paragraph().line_count(), 1);
    assert_eq!(object.paragraph().ellipsized_line(), Some(0));
    assert_golden!("paragraph/overflow_ellipsis", rgba, 180, 90);
    assert!(!has_dark_ink(&rgba, 180, 40, 90));
    // Nothing to the right of the box either.
    assert!((0..90).all(|y| (160..180).all(|x| pixel(&rgba, 180, x, y) == [255, 255, 255])));
}

#[test]
fn overflow_visible() {
    let (mut t, root, _) = overflow_tree(TextOverflow::Visible);
    let rgba = render(&mut t, root, 180, 90);
    assert_golden!("paragraph/overflow_visible", rgba, 180, 90);
    assert!(
        has_dark_ink(&rgba, 180, 40, 90),
        "the overflow shows below the box"
    );
}

#[test]
fn max_lines_two_with_ellipsis() {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text(SENTENCE))
            .with_max_lines(2)
            .with_overflow(TextOverflow::Ellipsis),
    );
    let pad = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[p]);
    let root = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[pad]);
    let rgba = render(&mut t, root, 180, 60);
    let paragraph = t.object::<RenderParagraph>(p).unwrap().paragraph();
    assert_eq!(paragraph.line_count(), 2);
    assert_eq!(paragraph.ellipsized_line(), Some(1));
    assert_golden!("paragraph/max_lines_two_with_ellipsis", rgba, 180, 60);
}

/// One line of 22 px text with `style` merged in, padded by 8.
fn decorated_line(text: &str, style: &TextStyle, width: u32, height: u32) -> Vec<u8> {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text(text).styled(TextStyle::new().with_font_size(22.0).merge(style))),
    );
    let root = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[p]);
    render(&mut t, root, width, height)
}

#[test]
fn underline_and_line_through() {
    let style = TextStyle::new()
        .with_decoration(TextDecoration::combine([
            TextDecoration::UNDERLINE,
            TextDecoration::LINE_THROUGH,
        ]))
        .with_decoration_color(Color::RED);
    let rgba = decorated_line("Struck and under", &style, 200, 46);
    assert_golden!("paragraph/underline_and_line_through", rgba, 200, 46);
}

#[test]
fn double_underline() {
    let style = TextStyle::new()
        .with_decoration(TextDecoration::UNDERLINE)
        .with_decoration_style(TextDecorationStyle::Double)
        .with_decoration_color(TEAL);
    let rgba = decorated_line("Double underline", &style, 200, 46);
    assert_golden!("paragraph/double_underline", rgba, 200, 46);
}

#[test]
fn decoration_styles() {
    let mut t = tree();
    let styles = [
        TextDecorationStyle::Solid,
        TextDecorationStyle::Double,
        TextDecorationStyle::Dotted,
        TextDecorationStyle::Dashed,
        TextDecorationStyle::Wavy,
    ];
    let mut lines = Vec::new();
    for style in styles {
        let text = format!("{style:?} line");
        let span = TextSpan::text(text).styled(
            TextStyle::new()
                .with_font_size(18.0)
                .with_decoration(TextDecoration::UNDERLINE)
                .with_decoration_style(style)
                .with_decoration_thickness(1.5)
                .with_decoration_color(Color::BLUE),
        );
        lines.push(paragraph(&mut t, ParagraphConfig::new(span)));
    }
    let mut column = RenderFlex::new(Axis::Vertical);
    column.cross_axis_alignment = CrossAxisAlignment::Start;
    column.main_axis_size = MainAxisSize::Min;
    column.spacing = 4.0;
    let column = node(&mut t, column, &lines);
    let root = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[column]);
    let rgba = render(&mut t, root, 160, 150);
    assert_golden!("paragraph/decoration_styles", rgba, 160, 150);
}

#[test]
fn background_color_spans() {
    let mut t = tree();
    let span = TextSpan::text("Plain, ")
        .with_children([
            TextSpan::text("highlighted").styled(TextStyle::new().with_background_color(HIGHLIGHT)),
            TextSpan::text(" and ").styled(
                TextStyle::new()
                    .with_background_color(HIGHLIGHT)
                    .with_color(Color::RED),
            ),
            TextSpan::text("mint across the line break").styled(TextStyle::new().with_background_color(MINT)),
            TextSpan::text(", then plain."),
        ])
        .styled(TextStyle::new().with_font_size(16.0));
    let p = paragraph(&mut t, ParagraphConfig::new(span));
    let root = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[p]);
    let rgba = render(&mut t, root, 200, 80);
    assert_golden!("paragraph/background_color_spans", rgba, 200, 80);
}

#[test]
fn column_of_three_sizes() {
    let mut t = tree();
    let a = paragraph(&mut t, ParagraphConfig::new(sized("Small 12 px text", 12.0)));
    let b = paragraph(
        &mut t,
        ParagraphConfig::new(
            TextSpan::text("Medium 18 px").styled(TextStyle::new().with_font_size(18.0).with_color(TEAL)),
        ),
    );
    let c = paragraph(
        &mut t,
        ParagraphConfig::new(
            TextSpan::text("Large 28").styled(
                TextStyle::new()
                    .with_font_size(28.0)
                    .with_font_weight(FontWeight::BOLD)
                    .with_color(ORANGE),
            ),
        ),
    );
    let mut column = RenderFlex::new(Axis::Vertical);
    column.cross_axis_alignment = CrossAxisAlignment::Start;
    column.main_axis_size = MainAxisSize::Min;
    let column = node(&mut t, column, &[a, b, c]);
    let pad = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[column]);
    let root = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[pad]);
    let rgba = render(&mut t, root, 180, 100);
    assert_golden!("paragraph/column_of_three_sizes", rgba, 180, 100);
}

#[test]
fn row_of_two() {
    let mut t = tree();
    let a = paragraph(&mut t, ParagraphConfig::new(sized("Left", 16.0)));
    let b = paragraph(
        &mut t,
        ParagraphConfig::new(
            TextSpan::text("Right side wraps onto lines")
                .styled(TextStyle::new().with_font_size(16.0).with_color(Color::BLUE)),
        ),
    );
    let a_box = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[a]);
    let b_box = node(&mut t, RenderColoredBox::new(PALE_BLUE), &[b]);
    // Flexible, so it gets the rest of the row and wraps in it.
    t.set_parent_data(b_box, FlexParentData::loose(1.0));
    let mut row = RenderFlex::new(Axis::Horizontal);
    row.cross_axis_alignment = CrossAxisAlignment::Start;
    row.spacing = 10.0;
    let row = node(&mut t, row, &[a_box, b_box]);
    let root = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[row]);
    let rgba = render(&mut t, root, 180, 80);
    assert_golden!("paragraph/row_of_two", rgba, 180, 80);
}

// RenderEditable.

const CARET_BLUE: Color = Color::from_rgba8(25, 90, 230, 255);
const SELECTION: Color = Color::from_rgba8(150, 200, 255, 255);

/// A `RenderEditable` showing `config` at 18 px with a visible blue caret
/// and `selection`, padded by 8 on a pale yellow box `width` x `height`.
/// `scroll` runs on the laid out object before painting.
fn editable_image(
    config: EditableConfig,
    selection: TextSelection,
    width: u32,
    height: u32,
    scroll: impl FnOnce(&RenderEditable) -> f64,
) -> Vec<u8> {
    editable_image_in(tree(), config, selection, width, height, scroll)
}

/// [`editable_image`] in the tree `t`, for other fonts.
fn editable_image_in(
    mut t: RenderTree,
    config: EditableConfig,
    selection: TextSelection,
    width: u32,
    height: u32,
    scroll: impl FnOnce(&RenderEditable) -> f64,
) -> Vec<u8> {
    let mut object = RenderEditable::new(config.with_style(TextStyle::new().with_font_size(18.0)));
    object.set_selection(Some(selection));
    object.set_show_cursor(true);
    object.set_cursor_color(CARET_BLUE);
    object.set_selection_color(SELECTION);
    let e = t.insert(object);
    let pad = node(&mut t, RenderPadding::new(EdgeInsets::all(8.0)), &[e]);
    let root = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[pad]);
    t.layout(
        root,
        BoxConstraints::tight(Size::new(f64::from(width), f64::from(height))),
    )
    .unwrap();
    let offset = scroll(t.object::<RenderEditable>(e).unwrap());
    RenderEditable::set_scroll_offset_in(&mut t, e, offset);
    let list = t.paint(root).unwrap();
    let mut scene = Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

#[test]
fn editable_caret_mid_text() {
    let rgba = editable_image(
        EditableConfig::new("Hello editable world"),
        TextSelection::collapsed(5),
        220,
        42,
        |_| 0.0,
    );
    assert_golden!("editable/caret_mid_text", rgba, 220, 42);
    // The caret column is blue.
    assert!((10..30).any(|y| (50..70).any(|x| {
        let [r, g, b] = pixel(&rgba, 220, x, y);
        b > 200 && r < 60 && g < 120
    })));
}

#[test]
fn editable_selection_across_two_lines() {
    let rgba = editable_image(
        EditableConfig::new("Select across the line break here").with_max_lines(None),
        TextSelection::new(7, 24),
        170,
        70,
        |_| 0.0,
    );
    assert_golden!("editable/selection_two_lines", rgba, 170, 70);
}

#[test]
fn editable_composing_underline() {
    let rgba = editable_image(
        EditableConfig::new("Typing compo").with_composing(Some(TextRange::new(7, 12))),
        TextSelection::collapsed(12),
        200,
        42,
        |_| 0.0,
    );
    assert_golden!("editable/composing_underline", rgba, 200, 42);
}

#[test]
fn editable_obscured_text() {
    let rgba = editable_image(
        EditableConfig::new("hunter2!").with_obscure_text(true),
        TextSelection::collapsed(8),
        200,
        42,
        |_| 0.0,
    );
    assert_golden!("editable/obscured_text", rgba, 200, 42);
}

#[test]
fn editable_single_line_scrolled() {
    let text = "The start scrolls out of view, the end shows";
    let rgba = editable_image(
        EditableConfig::new(text),
        TextSelection::collapsed(text.len()),
        180,
        42,
        RenderEditable::scroll_offset_to_reveal_caret,
    );
    assert_golden!("editable/single_line_scrolled", rgba, 180, 42);
    // Clipped to the editable: the 8 px padding on both sides stays clear.
    assert!((0..42).all(|y| (0..8).all(|x| pixel(&rgba, 180, x, y) == [255, 246, 200])));
    assert!((0..42).all(|y| (172..180).all(|x| pixel(&rgba, 180, x, y) == [255, 246, 200])));
}

#[test]
fn fade_overflow_ltr() {
    let mut t = tree();
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(sized("Fading out at the right edge of the box", 16.0))
            .with_soft_wrap(false)
            .with_overflow(TextOverflow::Fade),
    );
    let colored = node(&mut t, RenderColoredBox::new(PALE_BLUE), &[p]);
    let fixed = node(
        &mut t,
        RenderConstrainedBox::new(BoxConstraints::tight(Size::new(160.0, 30.0))),
        &[colored],
    );
    let root = node(&mut t, RenderPadding::new(EdgeInsets::all(10.0)), &[fixed]);
    let rgba = render(&mut t, root, 180, 50);
    let object = t.object::<RenderParagraph>(p).unwrap();
    assert!(object.did_overflow_width());
    assert!(object.overflow_shader().is_some());
    assert_golden!("paragraph/fade_overflow_ltr", rgba, 180, 50);
    // Black glyphs on the left; the glyph cut at the box's right edge
    // fades towards the background, which the layer leaves untouched.
    let darkest = |x0: u32, x1: u32| {
        (10..40)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .map(|(x, y)| *pixel(&rgba, 180, x, y).iter().min().unwrap())
            .min()
            .unwrap()
    };
    assert!(darkest(10, 60) < 30);
    assert!(darkest(166, 170) >= 150);
    assert!(darkest(169, 170) >= 200);
    assert_eq!(pixel(&rgba, 180, 169, 12), [220, 232, 255]);
}

#[test]
fn text_shadow() {
    let mut t = tree();
    let style = TextStyle::new()
        .with_font_size(32.0)
        .with_font_weight(FontWeight::BOLD)
        .with_color(TEAL)
        .with_shadows(vec![Shadow::new(ORANGE, Offset::new(3.0, 3.0), 0.0)]);
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text("Shadow").styled(style)),
    );
    let pad = node(&mut t, RenderPadding::new(EdgeInsets::all(10.0)), &[p]);
    let root = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[pad]);
    let rgba = render(&mut t, root, 150, 64);
    assert_golden!("paragraph/text_shadow", rgba, 150, 64);
    let count = |want: [u8; 3]| {
        (0..64)
            .flat_map(|y| (0..150).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(&rgba, 150, x, y) == want)
            .count()
    };
    // Both the orange copy and the teal text show.
    assert!(count([255, 140, 0]) > 50);
    assert!(count([0, 128, 128]) > 50);
}

#[test]
fn inline_placeholder() {
    let mut t = tree();
    let text = TextSpan::from_children(vec![
        TextSpan::text("Text with a "),
        TextSpan::placeholder(PlaceholderAlignment::Middle, None),
        TextSpan::text(" box inside it, then a "),
        TextSpan::placeholder(PlaceholderAlignment::Baseline, None),
        TextSpan::text(" box on the baseline."),
    ]);
    let p = paragraph(&mut t, ParagraphConfig::new(text));
    let mint = node(&mut t, RenderColoredBox::new(MINT), &[]);
    let a = node(
        &mut t,
        RenderConstrainedBox::new(BoxConstraints::tight(Size::new(36.0, 24.0))),
        &[mint],
    );
    let orange = node(&mut t, RenderColoredBox::new(ORANGE), &[]);
    let b = node(
        &mut t,
        RenderConstrainedBox::new(BoxConstraints::tight(Size::new(18.0, 12.0))),
        &[orange],
    );
    t.append_child(p, a).unwrap();
    t.append_child(p, b).unwrap();
    let pad = node(&mut t, RenderPadding::new(EdgeInsets::all(10.0)), &[p]);
    let root = node(&mut t, RenderColoredBox::new(PALE_YELLOW), &[pad]);
    let rgba = render(&mut t, root, 220, 90);
    let object = t.object::<RenderParagraph>(p).unwrap();
    let boxes = object.paragraph().placeholder_boxes();
    assert_eq!(boxes.len(), 2);
    assert_golden!("paragraph/inline_placeholder", rgba, 220, 90);
    // Each child is painted at its box (plus the padding).
    for (b, color) in boxes.iter().zip([[178, 235, 200], [255, 140, 0]]) {
        let center = b.rect.center();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small positive test coordinates"
        )]
        let (x, y) = ((center.dx + 10.0) as u32, (center.dy + 10.0) as u32);
        assert_eq!(pixel(&rgba, 220, x, y), color, "{b:?}");
    }
}

fn hebrew_tree() -> RenderTree {
    let mut fonts = FontCollection::with_test_fonts();
    fonts.register_font(test_fonts::HEBREW);
    fonts.set_fallback_families([test_fonts::HEBREW_FAMILY]);
    let mut t = RenderTree::new();
    t.insert_service(fonts);
    t
}

/// "Shalom" (four letters, two bytes each), a space and "abc".
const SHALOM_ABC: &str = "\u{05E9}\u{05DC}\u{05D5}\u{05DD} abc";

#[test]
fn editable_rtl_caret_movement() {
    // Lay the text out once to drive the editor's visual moves.
    let mut t = hebrew_tree();
    let config = EditableConfig::new(SHALOM_ABC).with_text_direction(TextDirection::Rtl);
    let e = t.insert(RenderEditable::new(
        config.clone().with_style(TextStyle::new().with_font_size(18.0)),
    ));
    t.layout(e, BoxConstraints::loose(Size::new(184.0, 26.0)))
        .unwrap();
    let layout = t.object::<RenderEditable>(e).unwrap();
    let mut editor = TextEditor::new(SHALOM_ABC);
    editor.set_selection(TextSelection::collapsed(0));
    // In right-to-left Hebrew, moving left goes forward through the text.
    editor.move_left(layout, false);
    assert_eq!(editor.selection().extent, 2);
    editor.move_left(layout, false);
    editor.move_left(layout, false);
    assert_eq!(editor.selection().extent, 6);
    editor.move_right(layout, false);
    editor.move_left(layout, false);
    assert_eq!(editor.selection().extent, 6);
    let rgba = editable_image_in(hebrew_tree(), config, editor.selection(), 200, 42, |_| 0.0);
    assert_golden!("editable/rtl_caret_movement", rgba, 200, 42);
}

#[test]
fn editable_mixed_direction_selection() {
    // "abc ", "shalom" (bytes 4..12), " def": the selection from "c" into
    // the first two Hebrew letters is two boxes, because those letters are
    // the right half of the Hebrew word.
    let text = "abc \u{05E9}\u{05DC}\u{05D5}\u{05DD} def";
    let mut t = hebrew_tree();
    let config = EditableConfig::new(text);
    let e = t.insert(RenderEditable::new(
        config.clone().with_style(TextStyle::new().with_font_size(18.0)),
    ));
    t.layout(e, BoxConstraints::loose(Size::new(184.0, 26.0)))
        .unwrap();
    let boxes = t.object::<RenderEditable>(e).unwrap().boxes_for_range(2..8);
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    assert_eq!(boxes[0].direction, TextDirection::Ltr);
    assert_eq!(boxes[1].direction, TextDirection::Rtl);
    assert!(boxes[1].rect.left > boxes[0].rect.right + 10.0, "{boxes:?}");
    let rgba = editable_image_in(hebrew_tree(), config, TextSelection::new(2, 8), 200, 42, |_| 0.0);
    assert_golden!("editable/mixed_direction_selection", rgba, 200, 42);
}

/// Google's `COLRv1` test font (Apache 2.0, see
/// `assets/fonts/LICENSE-color-fonts-Apache-2.0.txt`). Its `PaletteCircles`
/// glyph at U+F0E00 is a row of circles in the palette's colors.
static COLR_TEST_FONT: &[u8] = include_bytes!("../assets/fonts/test_glyphs-glyf_colr_1.ttf");

#[test]
fn color_glyphs_render_in_color() {
    let mut fonts = FontCollection::with_test_fonts();
    let families = fonts.register_font(COLR_TEST_FONT);
    assert_eq!(families.len(), 1, "{families:?}");
    let mut t = RenderTree::new();
    t.insert_service(fonts);
    let style = TextStyle::new()
        .with_font_size(64.0)
        .with_font_family(families[0].as_str())
        .with_color(Color::BLACK);
    let p = paragraph(
        &mut t,
        ParagraphConfig::new(TextSpan::text("\u{F0E00}").styled(style)),
    );
    let rgba = render(&mut t, p, 96, 96);
    // The glyph draws in its palette's colors, not the text color: count
    // clearly red, green and blue pixels.
    let count = |f: &dyn Fn([u8; 3]) -> bool| {
        (0..96)
            .flat_map(|y| (0..96).map(move |x| (x, y)))
            .filter(|&(x, y)| f(pixel(&rgba, 96, x, y)))
            .count()
    };
    let saturated = |c: [u8; 3]| {
        let (max, min) = (*c.iter().max().unwrap(), *c.iter().min().unwrap());
        max - min > 100
    };
    let colored = count(&saturated);
    let hues = [0, 1, 2]
        .iter()
        .filter(|&&channel| {
            count(&|c: [u8; 3]| {
                saturated(c) && c.iter().enumerate().all(|(i, &v)| i == channel || v < c[channel])
            }) > 20
        })
        .count();
    assert!(colored > 200, "{colored} colored pixels");
    assert!(hues >= 2, "{hues} dominant channels");
}
