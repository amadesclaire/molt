//! Text rendered end to end: `molt_text` layout, `molt_paint` recording,
//! `molt_vello` encoding and a real GPU render.
//!
//! Golden images go under `tests/goldens/text/`. Run with `UPDATE_GOLDENS=1`
//! to regenerate them. The tests after the goldens check pixels directly.

use std::f64::consts::PI;

use molt_core::{Affine, Color, Offset, Rect};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_paint::{BlendMode, Canvas, ColorStop, DisplayList, Gradient, Paint, TileMode};
use molt_text::{
    FontCollection, FontStyle, FontWeight, Paragraph, ParagraphStyle, TextAlign, TextDecoration, TextSpan,
    TextStyle,
};
use vello::Scene;

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog, then naps in the warm afternoon sun.";

/// Color of the outline drawn around a paragraph's reported box.
const BOX: Color = Color::from_rgba8(120, 170, 255, 255);
/// Color of the line drawn at a paragraph's reported baseline.
const BASELINE: Color = Color::from_rgba8(255, 60, 60, 255);
const TEAL: Color = Color::from_rgba8(0, 128, 128, 255);
const ORANGE: Color = Color::from_rgba8(255, 140, 0, 255);

/// Renders `list` on white at `width` x `height`.
fn render(list: &DisplayList, width: u32, height: u32) -> Vec<u8> {
    let mut scene = Scene::new();
    molt_vello::encode(list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

/// Records with `draw` and renders the result.
fn render_with(width: u32, height: u32, draw: impl FnOnce(&mut Canvas)) -> Vec<u8> {
    let mut canvas = Canvas::new();
    draw(&mut canvas);
    render(&canvas.finish(), width, height)
}

/// A paragraph of `span` laid out at `width` with the bundled fonts.
fn paragraph(span: &TextSpan, style: &ParagraphStyle, width: f64) -> Paragraph {
    let mut fonts = FontCollection::with_test_fonts();
    let mut p = Paragraph::new(span, style, &TextStyle::new());
    p.layout(&mut fonts, width);
    p
}

/// `text` at `size` px, unwrapped.
fn line(text: &str, size: f64) -> Paragraph {
    let span = TextSpan::text(text).styled(TextStyle::new().with_font_size(size));
    paragraph(&span, &ParagraphStyle::new(), f64::INFINITY)
}

/// A hairline outline of the box `p` reports when painted at `offset`.
fn outline(c: &mut Canvas, p: &Paragraph, offset: Offset) {
    c.draw_rect(
        Rect::from_ltwh(offset.dx, offset.dy, p.width(), p.height()),
        &Paint::stroke(BOX, 0.0),
    );
}

/// A one pixel tall line whose top edge is the reported first baseline of
/// `p` painted at `offset`, so glyph bottoms should sit on its top edge.
fn baseline(c: &mut Canvas, p: &Paragraph, offset: Offset) {
    let y = offset.dy + p.alphabetic_baseline();
    c.draw_rect(
        Rect::from_ltrb(offset.dx, y, offset.dx + p.width(), y + 1.0),
        &Paint::fill(BASELINE),
    );
}

// Goldens.

#[test]
fn single_line_14px() {
    let p = line("Hamburgefonstiv 0123 Typography!", 14.0);
    let at = Offset::new(8.0, 8.0);
    let rgba = render_with(250, 36, |c| {
        outline(c, &p, at);
        p.paint(c, at);
    });
    assert_golden!("text/single_line_14px", rgba, 250, 36);
}

#[test]
fn single_line_32px() {
    let p = line("Hxgjpq Ego!", 32.0);
    let at = Offset::new(10.0, 10.0);
    let rgba = render_with(220, 64, |c| {
        outline(c, &p, at);
        baseline(c, &p, at);
        p.paint(c, at);
    });
    assert_golden!("text/single_line_32px", rgba, 220, 64);
}

#[test]
fn wrapped_in_box() {
    let p = paragraph(&TextSpan::text(SENTENCE), &ParagraphStyle::new(), 200.0);
    assert!(
        p.line_count() >= 3,
        "expected wrapping, got {} lines",
        p.line_count()
    );
    let at = Offset::new(10.0, 10.0);
    let rgba = render_with(220, 76, |c| {
        outline(c, &p, at);
        for m in p.line_metrics() {
            let y = at.dy + m.baseline;
            c.draw_rect(
                Rect::from_ltrb(at.dx, y, at.dx + p.width(), y + 1.0),
                &Paint::fill(BASELINE.with_alpha(0.5)),
            );
        }
        p.paint(c, at);
    });
    assert_golden!("text/wrapped_in_box", rgba, 220, 76);
}

#[test]
fn alignment() {
    let text = "Align me in a narrow box, please";
    let aligns = [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ];
    let rgba = render_with(200, 220, |c| {
        let mut y = 6.0;
        for align in aligns {
            let p = paragraph(
                &TextSpan::text(text),
                &ParagraphStyle::new().with_text_align(align),
                150.0,
            );
            let at = Offset::new(25.0, y);
            outline(c, &p, at);
            p.paint(c, at);
            y += p.height() + 14.0;
        }
    });
    assert_golden!("text/alignment", rgba, 200, 220);
}

#[test]
fn span_tree_shares_baseline() {
    let span = TextSpan::text("Plain ").with_children([
        TextSpan::text("Bold ").styled(TextStyle::new().with_font_weight(FontWeight::BOLD)),
        TextSpan::text("Teal ").styled(TextStyle::new().with_color(TEAL)),
        TextSpan::text("Big").styled(TextStyle::new().with_font_size(30.0).with_color(ORANGE)),
        TextSpan::text(" end"),
    ]);
    let p = paragraph(
        &span.styled(TextStyle::new().with_font_size(16.0)),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    let at = Offset::new(8.0, 8.0);
    let rgba = render_with(220, 60, |c| {
        outline(c, &p, at);
        baseline(c, &p, at);
        p.paint(c, at);
    });
    assert_golden!("text/span_tree_shares_baseline", rgba, 220, 60);
}

#[test]
fn decorations() {
    let decorations = [
        TextDecoration::Underline,
        TextDecoration::Overline,
        TextDecoration::LineThrough,
    ];
    let rgba = render_with(200, 110, |c| {
        let mut y = 6.0;
        for decoration in decorations {
            let style = TextStyle::new()
                .with_font_size(20.0)
                .with_decoration(decoration)
                .with_decoration_color(Color::RED);
            let p = paragraph(
                &TextSpan::text("Decorated gyp").styled(style),
                &ParagraphStyle::new(),
                f64::INFINITY,
            );
            let at = Offset::new(10.0, y);
            outline(c, &p, at);
            p.paint(c, at);
            y += p.height() + 6.0;
        }
    });
    assert_golden!("text/decorations", rgba, 200, 110);
}

#[test]
fn letter_spacing() {
    let rgba = render_with(220, 92, |c| {
        let mut y = 6.0;
        for spacing in [0.0, 2.0, 6.0] {
            let style = TextStyle::new().with_font_size(16.0).with_letter_spacing(spacing);
            let p = paragraph(
                &TextSpan::text("Spacing").styled(style),
                &ParagraphStyle::new(),
                f64::INFINITY,
            );
            let at = Offset::new(10.0, y);
            outline(c, &p, at);
            p.paint(c, at);
            y += p.height() + 4.0;
        }
    });
    assert_golden!("text/letter_spacing", rgba, 220, 92);
}

#[test]
fn italic_is_skewed_forward() {
    let upright = line("Lean HIll", 28.0);
    let span = TextSpan::text("Lean HIll").styled(
        TextStyle::new()
            .with_font_size(28.0)
            .with_font_style(FontStyle::Italic),
    );
    let italic = paragraph(&span, &ParagraphStyle::new(), f64::INFINITY);
    assert!(
        italic.glyph_runs().iter().all(|r| r.run.synthetic_skew.is_some()),
        "no italic face is bundled, so italic must be synthesized"
    );
    let rgba = render_with(160, 96, |c| {
        let a = Offset::new(10.0, 6.0);
        let b = Offset::new(10.0, 50.0);
        outline(c, &upright, a);
        upright.paint(c, a);
        outline(c, &italic, b);
        italic.paint(c, b);
    });
    assert_golden!("text/italic_is_skewed_forward", rgba, 160, 96);
}

#[test]
fn transformed() {
    let p = line("Scaled", 14.0);
    let r = line("Rotated text", 14.0);
    let rgba = render_with(200, 200, |c| {
        // Reference at 1x, then the same paragraph at 3x.
        p.paint(c, Offset::new(10.0, 6.0));
        c.save();
        c.translate(10.0, 30.0);
        c.scale(3.0, 3.0);
        outline(c, &p, Offset::ZERO);
        p.paint(c, Offset::ZERO);
        c.restore();
        // Rotated 30 degrees clockwise about its top left.
        c.save();
        c.translate(40.0, 110.0);
        c.rotate(PI / 6.0);
        outline(c, &r, Offset::ZERO);
        r.paint(c, Offset::ZERO);
        c.restore();
    });
    assert_golden!("text/transformed", rgba, 200, 200);
}

#[test]
fn clipped() {
    let p = line("Clipped", 40.0);
    let at = Offset::new(10.0, 4.0);
    let clip = Rect::from_ltrb(30.0, 14.0, 120.0, 46.0);
    let rgba = render_with(180, 64, |c| {
        c.draw_rect(clip, &Paint::stroke(BOX, 0.0));
        c.save();
        c.clip_rect(clip);
        p.paint(c, at);
        c.restore();
    });
    assert_golden!("text/clipped", rgba, 180, 64);
}

#[test]
fn translucent_color() {
    let style = TextStyle::new()
        .with_font_size(36.0)
        .with_font_weight(FontWeight::BOLD)
        .with_color(Color::BLUE.with_alpha(0.5));
    let p = paragraph(
        &TextSpan::text("Glass").styled(style),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    let rgba = render_with(140, 64, |c| {
        c.draw_rect(Rect::from_ltwh(0.0, 30.0, 140.0, 34.0), &Paint::fill(Color::RED));
        p.paint(c, Offset::new(10.0, 4.0));
    });
    assert_golden!("text/translucent_color", rgba, 140, 64);

    // Where the glyphs fully cover a pixel, half blue over white is
    // (128, 128, 255) and half blue over red is (128, 0, 128).
    let px = |x: u32, y: u32| {
        let i = ((y * 140 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let over_white = (0..140)
        .flat_map(|x| (0..28).map(move |y| (x, y)))
        .map(|(x, y)| px(x, y));
    let darkest_on_white = over_white.min_by_key(|p| p[0]).expect("pixels");
    assert!(
        darkest_on_white
            .iter()
            .zip([128, 128, 255])
            .all(|(&v, e)| v.abs_diff(e) <= 2),
        "{darkest_on_white:?}"
    );
    let over_red = (0..140)
        .flat_map(|x| (32..64).map(move |y| (x, y)))
        .map(|(x, y)| px(x, y));
    let bluest_on_red = over_red.max_by_key(|p| p[2]).expect("pixels");
    assert!(
        bluest_on_red
            .iter()
            .zip([128, 0, 128])
            .all(|(&v, e)| v.abs_diff(e) <= 2),
        "{bluest_on_red:?}"
    );
}

#[test]
fn explicit_newline() {
    let p = paragraph(
        &TextSpan::text("First line\nSecond, longer line"),
        &ParagraphStyle::new(),
        f64::INFINITY,
    );
    assert_eq!(p.line_count(), 2);
    let at = Offset::new(10.0, 6.0);
    let rgba = render_with(180, 56, |c| {
        outline(c, &p, at);
        p.paint(c, at);
    });
    assert_golden!("text/explicit_newline", rgba, 180, 56);
}

#[test]
fn max_lines_truncates() {
    let p = paragraph(
        &TextSpan::text(SENTENCE),
        &ParagraphStyle::new().with_max_lines(2),
        150.0,
    );
    assert_eq!(p.line_count(), 2);
    assert!(p.did_exceed_max_lines());
    let at = Offset::new(10.0, 6.0);
    let rgba = render_with(170, 56, |c| {
        outline(c, &p, at);
        p.paint(c, at);
    });
    assert_golden!("text/max_lines_truncates", rgba, 170, 56);
}

// Paint on glyph runs: shaders, strokes, blend modes.

/// Draws every glyph run of `p` at `at` with `paint` in place of the
/// paragraph's own colors.
fn paint_runs(c: &mut Canvas, p: &Paragraph, at: Offset, paint: &Paint) {
    for r in p.glyph_runs() {
        c.draw_glyph_run(&r.run, at + r.origin, paint);
    }
}

/// A bold line of `text` at `size` px.
fn bold_line(text: &str, size: f64) -> Paragraph {
    let style = TextStyle::new()
        .with_font_size(size)
        .with_font_weight(FontWeight::BOLD);
    paragraph(
        &TextSpan::text(text).styled(style),
        &ParagraphStyle::new(),
        f64::INFINITY,
    )
}

/// Red to blue across `left..right`, in canvas coordinates.
fn red_to_blue(left: f64, right: f64) -> Gradient {
    Gradient::linear(
        Offset::new(left, 0.0),
        Offset::new(right, 0.0),
        ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]),
        TileMode::Clamp,
    )
}

/// Backdrop and source colors for the blend checks, as in the effects
/// tests.
const BACK_A: Color = Color::from_rgba8(200, 100, 50, 255);
const BACK_B: Color = Color::from_rgba8(40, 160, 220, 255);
const SOURCE: Color = Color::from_rgba8(100, 200, 150, 255);

#[test]
fn gradient_text() {
    let p = bold_line("Gradient", 40.0);
    let at = Offset::new(10.0, 8.0);
    let (w, h) = (200, 64);
    let paint = Paint::fill(Color::BLACK).with_shader(red_to_blue(at.dx, at.dx + p.width()));
    let rgba = render_with(w, h, |c| paint_runs(c, &p, at, &paint));
    assert_golden!("text/gradient_text", rgba, w, h);

    // The gradient runs in canvas coordinates across the whole line, not
    // per glyph or from each run's origin: the leftmost ink is red, the
    // rightmost blue.
    let (x0, _, x1, _) = ink_bounds(&rgba, w, h).expect("text left ink");
    let column_ink = |x: u32| {
        (0..h)
            .map(|y| px(&rgba, w, x, y))
            .min_by_key(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
            .expect("pixels")
    };
    let left = column_ink(x0 + 2);
    let right = column_ink(x1 - 3);
    assert!(left[0] > 150 && left[2] < 100, "left ink {left:?}");
    assert!(right[2] > 150 && right[0] < 100, "right ink {right:?}");
}

#[test]
fn gradient_text_follows_the_canvas_not_the_run() {
    // The same text drawn at two places under one gradient fixed in the
    // canvas: the copy on the left is redder than the copy on the right.
    let p = bold_line("II", 40.0);
    let (w, h) = (200, 60);
    let paint = Paint::fill(Color::BLACK).with_shader(red_to_blue(0.0, 200.0));
    let rgba = render_with(w, h, |c| {
        paint_runs(c, &p, Offset::new(10.0, 5.0), &paint);
        paint_runs(c, &p, Offset::new(150.0, 5.0), &paint);
    });
    // The darkest pixel of each copy is fully covered by a glyph.
    let darkest = |xs: std::ops::Range<u32>| {
        xs.flat_map(|x| (0..h).map(move |y| (x, y)))
            .map(|(x, y)| px(&rgba, w, x, y))
            .min_by_key(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
            .expect("pixels")
    };
    let left = darkest(0..100);
    let right = darkest(100..200);
    assert!(left[0] > 150 && left[2] < 100, "left copy {left:?} should be red");
    assert!(
        right[2] > 150 && right[0] < 100,
        "right copy {right:?} should be blue"
    );
}

#[test]
fn stroked_text() {
    let p = bold_line("Outline", 48.0);
    let at = Offset::new(8.0, 4.0);
    let (w, h) = (200, 64);
    let rgba = render_with(w, h, |c| {
        paint_runs(c, &p, at, &Paint::stroke(TEAL, 1.5));
    });
    assert_golden!("text/stroked_text", rgba, w, h);
}

#[test]
fn stroked_text_is_hollow() {
    // A bold "l" at 80 px has a stem about ten pixels wide. Filled, the
    // middle of the stem is solid; stroked one pixel wide it is white.
    let p = bold_line("l", 80.0);
    let at = Offset::new(10.0, 0.0);
    let (w, h) = (60, 100);
    let filled = render_with(w, h, |c| paint_runs(c, &p, at, &Paint::fill(Color::BLACK)));
    let (x0, y0, x1, y1) = ink_bounds(&filled, w, h).expect("text left ink");
    assert!(x1 - x0 >= 6, "stem only {} px wide", x1 - x0);
    let (cx, cy) = (u32::midpoint(x0, x1), u32::midpoint(y0, y1));
    assert_eq!(px(&filled, w, cx, cy), [0, 0, 0]);
    let stroked = render_with(w, h, |c| paint_runs(c, &p, at, &Paint::stroke(Color::BLACK, 1.0)));
    assert_eq!(px(&stroked, w, cx, cy), [255, 255, 255]);
    // The outline still reaches the edges of the stem.
    assert_eq!(
        ink_bounds(&stroked, w, h).map(|b| b.0.abs_diff(x0) <= 1),
        Some(true)
    );
    // A hairline stroke (width zero) is one device pixel wide and hollow
    // too.
    let hairline = render_with(w, h, |c| paint_runs(c, &p, at, &Paint::stroke(Color::BLACK, 0.0)));
    assert_eq!(px(&hairline, w, cx, cy), [255, 255, 255]);
    assert!(ink_bounds(&hairline, w, h).is_some());
}

#[test]
fn blend_mode_text() {
    let p = bold_line("Multiply", 40.0);
    let at = Offset::new(8.0, 8.0);
    let (w, h) = (200, 64);
    let rgba = render_with(w, h, |c| {
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 100.0, 64.0), &Paint::fill(BACK_A));
        c.draw_rect(Rect::from_ltwh(100.0, 0.0, 100.0, 64.0), &Paint::fill(BACK_B));
        paint_runs(
            c,
            &p,
            at,
            &Paint::fill(SOURCE).with_blend_mode(BlendMode::Multiply),
        );
    });
    assert_golden!("text/blend_mode_text", rgba, w, h);

    // Where the glyphs cover a pixel fully (the plain source-over render
    // is exactly the source color there), multiply gives back * source.
    let plain = render_with(w, h, |c| paint_runs(c, &p, at, &Paint::fill(SOURCE)));
    let source = SOURCE.to_rgba8();
    let multiply = |back: [u8; 4]| {
        [0, 1, 2].map(|k| {
            let v = u32::from(back[k]) * u32::from(source[k]);
            u8::try_from((v + 127) / 255).unwrap_or(255)
        })
    };
    let mut checked = [0, 0];
    for y in 0..h {
        for x in 0..w {
            if px(&plain, w, x, y) != [source[0], source[1], source[2]] {
                continue;
            }
            let (side, back) = if x < 100 { (0, BACK_A) } else { (1, BACK_B) };
            let expected = multiply(back.to_rgba8());
            let got = px(&rgba, w, x, y);
            assert!(
                got.iter().zip(expected).all(|(&g, e)| g.abs_diff(e) <= 2),
                "at ({x}, {y}): {got:?}, expected {expected:?}"
            );
            checked[side] += 1;
        }
    }
    assert!(
        checked[0] > 20 && checked[1] > 20,
        "too few covered pixels: {checked:?}"
    );
    // Away from the glyphs the backdrop is untouched, even inside the
    // layer the blend uses.
    assert_eq!(px(&rgba, w, 2, 60), [200, 100, 50]);
    assert_eq!(px(&rgba, w, 197, 60), [40, 160, 220]);
}

#[test]
fn clear_blend_text_cuts_out_glyphs_only() {
    // Clear is rewritten for single draws: only the glyphs are cut out of
    // the backdrop, leaving them transparent.
    let p = bold_line("Cut", 40.0);
    let at = Offset::new(8.0, 8.0);
    let (w, h) = (120, 64);
    let plain = render_with(w, h, |c| paint_runs(c, &p, at, &Paint::fill(Color::BLACK)));
    let rgba = render_with(w, h, |c| {
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 120.0, 64.0), &Paint::fill(BACK_A));
        paint_runs(
            c,
            &p,
            at,
            &Paint::fill(Color::BLACK).with_blend_mode(BlendMode::Clear),
        );
    });
    let mut cut = 0;
    for y in 0..h {
        for x in 0..w {
            match px(&plain, w, x, y) {
                [0, 0, 0] => {
                    let alpha = rgba[((y * w + x) * 4 + 3) as usize];
                    assert_eq!(alpha, 0, "at ({x}, {y})");
                    cut += 1;
                }
                [255, 255, 255] => {
                    let i = ((y * w + x) * 4) as usize;
                    assert_eq!(&rgba[i..i + 4], &[200, 100, 50, 255], "at ({x}, {y})");
                }
                _ => {}
            }
        }
    }
    assert!(cut > 50, "only {cut} pixels cut");
}

#[test]
fn text_color_alpha_scales_a_gradient() {
    // The paint color's alpha scales the shader, as for shapes: a flat
    // red "gradient" at alpha one half over white is (255, 128, 128).
    let p = bold_line("I", 60.0);
    let flat = Gradient::linear(
        Offset::ZERO,
        Offset::new(100.0, 0.0),
        ColorStop::evenly_spaced(&[Color::RED, Color::RED]),
        TileMode::Clamp,
    );
    let (w, h) = (60, 80);
    let rgba = render_with(w, h, |c| {
        paint_runs(
            c,
            &p,
            Offset::new(10.0, 0.0),
            &Paint::fill(Color::BLACK.with_alpha(0.5)).with_shader(flat),
        );
    });
    let (x0, y0, x1, y1) = ink_bounds(&rgba, w, h).expect("text left ink");
    let center = px(&rgba, w, u32::midpoint(x0, x1), u32::midpoint(y0, y1));
    assert!(
        center
            .iter()
            .zip([255, 128, 128])
            .all(|(&v, e)| v.abs_diff(e) <= 1),
        "{center:?}"
    );
}

#[test]
fn mask_blur_on_text_is_ignored() {
    // vello cannot blur glyphs, so a blurred paint draws sharp text.
    let p = bold_line("Sharp", 30.0);
    let at = Offset::new(6.0, 6.0);
    let (w, h) = (120, 48);
    let sharp = render_with(w, h, |c| paint_runs(c, &p, at, &Paint::fill(TEAL)));
    let blurred = render_with(w, h, |c| {
        paint_runs(c, &p, at, &Paint::fill(TEAL).with_mask_blur(4.0));
    });
    let (worst, _) = shifted_difference(&sharp, &blurred, w, h, 0, 0);
    assert!(worst <= 1, "blurred text differs from sharp text by {worst}");
}

/// The RGB value of the pixel at `(x, y)` of an image `width` wide.
fn px(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

// Pixel checks.

/// Whether the pixel at index `i` (in pixels) is not pure white.
fn inked(rgba: &[u8], i: usize) -> bool {
    rgba[i * 4..i * 4 + 3].iter().any(|&v| v < 250)
}

/// The smallest pixel box `[x0, x1) x [y0, y1)` holding every non-white
/// pixel, or `None` for a blank image.
fn ink_bounds(rgba: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for y in 0..height {
        for x in 0..width {
            if inked(rgba, (y * width + x) as usize) {
                let b = bounds.get_or_insert((x, y, x + 1, y + 1));
                b.0 = b.0.min(x);
                b.1 = b.1.min(y);
                b.2 = b.2.max(x + 1);
                b.3 = b.3.max(y + 1);
            }
        }
    }
    bounds
}

/// The union of the glyph runs' reported bounds, in paragraph coordinates,
/// or `None` without runs.
fn run_bounds(p: &Paragraph) -> Option<Rect> {
    let mut runs = p.glyph_runs().iter().map(|r| r.run.bounds.shift(r.origin));
    let first = runs.next()?;
    Some(runs.fold(first, |a, b| {
        Rect::from_ltrb(
            a.left.min(b.left),
            a.top.min(b.top),
            a.right.max(b.right),
            a.bottom.max(b.bottom),
        )
    }))
}

#[test]
fn ink_lies_inside_the_paragraph_box() {
    let p = line("Hxgjpq", 20.0);
    let at = Offset::new(12.0, 9.0);
    let (w, h) = (120, 48);
    let rgba = render_with(w, h, |c| p.paint(c, at));
    let (x0, y0, x1, y1) = ink_bounds(&rgba, w, h).expect("text left ink");
    let (x0, y0, x1, y1) = (f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1));

    // Inside the box the paragraph reports.
    assert!(
        x0 >= at.dx && x1 <= at.dx + p.width(),
        "ink x {x0}..{x1}, box width {}",
        p.width()
    );
    assert!(
        y0 >= at.dy && y1 <= at.dy + p.height(),
        "ink y {y0}..{y1}, box height {}",
        p.height()
    );

    // Horizontally, within two pixels of the runs' bounds, which go from the
    // pen start to the advance.
    let runs = run_bounds(&p).expect("the paragraph has glyph runs").shift(at);
    assert!(
        (x0 - runs.left).abs() <= 2.0,
        "ink left {x0}, runs left {}",
        runs.left
    );
    assert!(
        (x1 - runs.right).abs() <= 2.0,
        "ink right {x1}, runs right {}",
        runs.right
    );
    // Vertically the runs' bounds are the font's ascent and descent, which
    // leave room for accents above capitals, so ink only has to lie inside
    // them, and the descenders of g, j, p, q must reach within two pixels of
    // the descent.
    assert!(
        y0 >= runs.top && y1 <= runs.bottom + 1.0,
        "ink y {y0}..{y1}, runs {runs:?}"
    );
    assert!(
        runs.bottom - y1 <= 2.0,
        "ink bottom {y1}, runs bottom {}",
        runs.bottom
    );
}

#[test]
fn flat_glyph_bottoms_sit_on_the_reported_baseline() {
    // H, x and z have flat bottoms on the baseline.
    let p = line("HxzH", 24.0);
    let at = Offset::new(6.0, 5.0);
    let (w, h) = (100, 48);
    let rgba = render_with(w, h, |c| p.paint(c, at));
    let (_, _, _, y1) = ink_bounds(&rgba, w, h).expect("text left ink");
    let baseline = at.dy + p.alphabetic_baseline();
    assert!(
        (f64::from(y1) - baseline).abs() <= 1.0,
        "ink ends at row {y1}, baseline at {baseline}"
    );
    // The flat bottoms of H fill a row fully just above the baseline.
    let row = (0..h).rev().find(|&y| f64::from(y) <= baseline - 1.0).unwrap();
    let dark = (0..w)
        .filter(|&x| rgba[((row * w + x) * 4) as usize] < 64)
        .count();
    assert!(
        dark >= 8,
        "only {dark} dark pixels on row {row}, just above baseline {baseline}"
    );
}

#[test]
fn italic_ink_lies_inside_the_skewed_run_bounds() {
    let span = TextSpan::text("Hill fly").styled(
        TextStyle::new()
            .with_font_size(32.0)
            .with_font_style(FontStyle::Italic),
    );
    let p = paragraph(&span, &ParagraphStyle::new(), f64::INFINITY);
    let at = Offset::new(20.0, 6.0);
    let (w, h) = (200, 60);
    let rgba = render_with(w, h, |c| p.paint(c, at));
    let (x0, y0, x1, y1) = ink_bounds(&rgba, w, h).expect("text left ink");
    let runs = run_bounds(&p).expect("the paragraph has glyph runs").shift(at);
    // Allow one pixel for anti-aliasing at the edges.
    assert!(
        f64::from(x0) >= runs.left - 1.0
            && f64::from(x1) <= runs.right + 1.0
            && f64::from(y0) >= runs.top - 1.0
            && f64::from(y1) <= runs.bottom + 1.0,
        "ink {x0}..{x1} x {y0}..{y1} outside run bounds {runs:?}"
    );
    // The slant really leans forward: the top of the final l is right of
    // the upright advance, which an upright run would not reach.
    assert!(
        f64::from(x1) > at.dx + p.longest_line(),
        "ink right {x1}, advance {}",
        p.longest_line()
    );
}

/// Compares `b` against `a` moved by `(dx, dy)` pixels. Returns the largest
/// channel difference and how many pixels differ by more than one.
fn shifted_difference(a: &[u8], b: &[u8], width: u32, height: u32, dx: u32, dy: u32) -> (u8, usize) {
    let mut worst = 0_u8;
    let mut over_one = 0;
    for y in 0..height - dy {
        for x in 0..width - dx {
            let i = ((y * width + x) * 4) as usize;
            let j = (((y + dy) * width + x + dx) * 4) as usize;
            let d = (0..4).map(|k| a[i + k].abs_diff(b[j + k])).max().unwrap_or(0);
            worst = worst.max(d);
            if d > 1 {
                over_one += 1;
            }
        }
    }
    (worst, over_one)
}

#[test]
fn integer_offset_shifts_the_image() {
    let p = paragraph(&TextSpan::text("Shift me, gently"), &ParagraphStyle::new(), 120.0);
    let (w, h) = (160, 80);
    let base = Offset::new(4.0, 3.0);
    let a = render_with(w, h, |c| p.paint(c, base));
    let inked_pixels = (0..(w * h) as usize).filter(|&i| inked(&a, i)).count();
    for (dx, dy) in [
        (1_u32, 0_u32),
        (0, 1),
        (7, 5),
        (16, 16),
        (23, 11),
        (31, 1),
        (32, 48),
    ] {
        let b = render_with(w, h, |c| {
            p.paint(c, base + Offset::new(f64::from(dx), f64::from(dy)));
        });
        let (worst, over_one) = shifted_difference(&a, &b, w, h, dx, dy);
        // Most shifts are exact. vello flattens glyph curves in device
        // space, so once an edge crosses a power-of-two x coordinate a few
        // of its pixels can change by a few percent of coverage. A misplaced
        // run or glyph (a wrong origin, a fractional offset) would change
        // hundreds of pixels by far more.
        assert!(
            worst <= 24 && over_one * 100 <= inked_pixels,
            "shift by ({dx}, {dy}): worst channel difference {worst}, {over_one} pixels over 1 \
             of {inked_pixels} inked"
        );
    }
}

#[test]
fn shifts_of_a_single_glyph_are_exact() {
    // One glyph at a whole-pixel x stays the same image wherever it goes.
    let p = line("m", 14.0);
    let (w, h) = (120, 30);
    let a = render_with(w, h, |c| p.paint(c, Offset::new(4.0, 3.0)));
    for dx in [1_u32, 5, 16, 33, 70] {
        let b = render_with(w, h, |c| p.paint(c, Offset::new(4.0 + f64::from(dx), 3.0)));
        assert_eq!(shifted_difference(&a, &b, w, h, dx, 0), (0, 0), "shift by {dx}");
    }
}

#[test]
fn renders_are_nearly_identical() {
    // Not byte-identical: vello on lavapipe sometimes rounds a handful of
    // glyph edge pixels one step differently between renders of the very
    // same scene, even with a fresh GPU context. Shapes do not do this.
    let p = paragraph(&TextSpan::text(SENTENCE), &ParagraphStyle::new(), 180.0);
    let draw = |c: &mut Canvas| p.paint(c, Offset::new(5.0, 5.0));
    let a = render_with(200, 90, draw);
    assert!(ink_bounds(&a, 200, 90).is_some(), "text left no ink");
    for _ in 0..3 {
        let b = render_with(200, 90, draw);
        let (worst, _) = shifted_difference(&a, &b, 200, 90, 0, 0);
        assert!(worst <= 1, "two renders of the same text differ by {worst}");
    }
}
