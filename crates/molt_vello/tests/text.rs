//! Text rendered end to end: `molt_text` layout, `molt_paint` recording,
//! `molt_vello` encoding and a real GPU render.
//!
//! Golden images go under `tests/goldens/text/`. Run with `UPDATE_GOLDENS=1`
//! to regenerate them. The tests after the goldens check pixels directly.

use std::f64::consts::PI;

use molt_core::{Affine, Color, Offset, Rect};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_paint::{Canvas, DisplayList, Paint};
use molt_text::{
    FontCollection, FontStyle, FontWeight, Paragraph, ParagraphStyle, TextAlign, TextDecoration, TextSpan,
    TextStyle,
};
use vello::Scene;

const SENTENCE: &str = "The quick brown fox jumps over the lazy dog, then naps.";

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
    let rgba = render_with(240, 36, |c| {
        outline(c, &p, at);
        p.paint(c, at);
    });
    assert_golden!("text/single_line_14px", rgba, 240, 36);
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
    assert!(p.line_count() >= 3, "expected wrapping, got {} lines", p.line_count());
    let at = Offset::new(10.0, 10.0);
    let rgba = render_with(220, 96, |c| {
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
    assert_golden!("text/wrapped_in_box", rgba, 220, 96);
}

#[test]
fn alignment() {
    let text = "Align me in a narrow box, please";
    let aligns = [TextAlign::Left, TextAlign::Center, TextAlign::Right, TextAlign::Justify];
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
    let rgba = render_with(220, 84, |c| {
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
    assert_golden!("text/letter_spacing", rgba, 220, 84);
}

#[test]
fn italic_is_skewed_forward() {
    let upright = line("Lean HIll", 28.0);
    let span = TextSpan::text("Lean HIll").styled(TextStyle::new().with_font_size(28.0).with_font_style(FontStyle::Italic));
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
    let p = paragraph(&TextSpan::text("Glass").styled(style), &ParagraphStyle::new(), f64::INFINITY);
    let rgba = render_with(140, 64, |c| {
        c.draw_rect(Rect::from_ltwh(0.0, 30.0, 140.0, 34.0), &Paint::fill(Color::RED));
        p.paint(c, Offset::new(10.0, 4.0));
    });
    assert_golden!("text/translucent_color", rgba, 140, 64);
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

/// The union of the glyph runs' reported bounds, in paragraph coordinates.
fn run_bounds(p: &Paragraph) -> Rect {
    let mut runs = p.glyph_runs().iter().map(|r| r.run.bounds.shift(r.origin));
    let first = runs.next().expect("the paragraph has glyph runs");
    runs.fold(first, |a, b| {
        Rect::from_ltrb(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
    })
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
    assert!(x0 >= at.dx && x1 <= at.dx + p.width(), "ink x {x0}..{x1}, box width {}", p.width());
    assert!(y0 >= at.dy && y1 <= at.dy + p.height(), "ink y {y0}..{y1}, box height {}", p.height());

    // Horizontally, within two pixels of the runs' bounds, which go from the
    // pen start to the advance.
    let runs = run_bounds(&p).shift(at);
    assert!((x0 - runs.left).abs() <= 2.0, "ink left {x0}, runs left {}", runs.left);
    assert!((x1 - runs.right).abs() <= 2.0, "ink right {x1}, runs right {}", runs.right);
    // Vertically the runs' bounds are the font's ascent and descent, which
    // leave room for accents above capitals, so ink only has to lie inside
    // them, and the descenders of g, j, p, q must reach within two pixels of
    // the descent.
    assert!(y0 >= runs.top && y1 <= runs.bottom + 1.0, "ink y {y0}..{y1}, runs {runs:?}");
    assert!(runs.bottom - y1 <= 2.0, "ink bottom {y1}, runs bottom {}", runs.bottom);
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
    let row = (baseline.floor() as u32) - 1;
    let dark = (0..w).filter(|&x| rgba[((row * w + x) * 4) as usize] < 64).count();
    assert!(dark >= 8, "only {dark} dark pixels on row {row}, just above baseline {baseline}");
}

#[test]
fn integer_offset_shifts_the_image() {
    let p = paragraph(&TextSpan::text("Shift me, gently"), &ParagraphStyle::new(), 120.0);
    let (w, h) = (160, 80);
    let base = Offset::new(4.0, 3.0);
    let a = render_with(w, h, |c| p.paint(c, base));
    for (dx, dy) in [(1_u32, 0_u32), (0, 1), (7, 5), (23, 11)] {
        let b = render_with(w, h, |c| p.paint(c, base + Offset::new(f64::from(dx), f64::from(dy))));
        let mut worst = 0_u8;
        for y in 0..h - dy {
            for x in 0..w - dx {
                let i = ((y * w + x) * 4) as usize;
                let j = (((y + dy) * w + x + dx) * 4) as usize;
                for k in 0..4 {
                    worst = worst.max(a[i + k].abs_diff(b[j + k]));
                }
            }
        }
        assert!(worst <= 1, "shift by ({dx}, {dy}) changed a channel by {worst}");
    }
}

#[test]
fn renders_are_byte_identical() {
    let p = paragraph(&TextSpan::text(SENTENCE), &ParagraphStyle::new(), 180.0);
    let draw = |c: &mut Canvas| p.paint(c, Offset::new(5.0, 5.0));
    let a = render_with(200, 90, draw);
    let b = render_with(200, 90, draw);
    assert!(a == b, "two renders of the same text differ");
    assert!(ink_bounds(&a, 200, 90).is_some(), "text left no ink");
}

#[test]
fn zz_diag() {
    let p = paragraph(&TextSpan::text(SENTENCE), &ParagraphStyle::new(), 180.0);
    let draw = |c: &mut Canvas| p.paint(c, Offset::new(5.0, 5.0));
    let imgs: Vec<_> = (0..4).map(|_| render_with(200, 90, draw)).collect();
    let mut canvas = Canvas::new();
    draw(&mut canvas);
    let list = canvas.finish();
    let mut scene = Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    let s1 = render_scene_to_rgba(&scene, 200, 90);
    let s2 = render_scene_to_rgba(&scene, 200, 90);
    for (n, img) in imgs.iter().chain([&s1, &s2]).enumerate() {
        let diffs: Vec<_> = img.iter().zip(&imgs[0]).enumerate().filter(|(_, (a, b))| a != b).map(|(i, (a, b))| (i / 4 % 200, i / 800, *a, *b)).collect();
        eprintln!("img {n}: {} diffs, first {:?}", diffs.len(), &diffs[..diffs.len().min(6)]);
    }
}

#[test]
fn zz_diag2() {
    let draw = |c: &mut Canvas| {
        let mut path = molt_paint::Path::new();
        for i in 0..40 {
            let f = f64::from(i);
            path.move_to(Offset::new(5.0 + f * 4.3, 10.0)).quad_to(Offset::new(30.0 + f * 3.1, 80.0), Offset::new(f * 4.7, 85.0)).cubic_to(Offset::new(10.0, 3.0 + f), Offset::new(150.0, 40.0), Offset::new(5.0 + f * 4.3, 10.0)).close();
        }
        c.draw_path(&path, &Paint::fill(Color::BLACK));
    };
    let imgs: Vec<_> = (0..6).map(|_| render_with(200, 90, draw)).collect();
    for (n, img) in imgs.iter().enumerate() {
        let diffs = img.iter().zip(&imgs[0]).filter(|(a, b)| a != b).count();
        eprintln!("path img {n}: {diffs} diffs");
    }
}

#[test]
fn zz_diag3() {
    let p = paragraph(&TextSpan::text(SENTENCE), &ParagraphStyle::new(), 180.0);
    let mut canvas = Canvas::new();
    p.paint(&mut canvas, Offset::new(5.0, 5.0));
    let list = canvas.finish();
    let mut scene = Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    let mut fresh = Vec::new();
    for _ in 0..4 {
        let mut ctx = molt_harness::GpuContext::new().unwrap();
        fresh.push(ctx.render_scene_to_rgba(&scene, 200, 90, vello::peniko::Color::WHITE).unwrap());
    }
    let mut ctx = molt_harness::GpuContext::new().unwrap();
    let mut same = Vec::new();
    for _ in 0..6 {
        same.push(ctx.render_scene_to_rgba(&scene, 200, 90, vello::peniko::Color::WHITE).unwrap());
    }
    for (n, img) in fresh.iter().enumerate() {
        eprintln!("fresh {n}: {}", img.iter().zip(&fresh[0]).filter(|(a, b)| a != b).count());
    }
    for (n, img) in same.iter().enumerate() {
        eprintln!("same ctx {n}: {}", img.iter().zip(&fresh[0]).filter(|(a, b)| a != b).count());
    }
}
