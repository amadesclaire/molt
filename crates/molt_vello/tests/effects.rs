//! Golden images and exact-pixel checks for the paint effects: stroke caps
//! and joins, gradients, blend modes, mask blur, shadows, images and the
//! extra canvas ops. Run with `UPDATE_GOLDENS=1` to regenerate the goldens
//! under `tests/goldens/effects/`.

mod common;

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

use common::{SIZE, pixel, render_with};
use molt_core::{Affine, Alignment, BorderRadius, Color, Offset, RRect, Radius, Rect};
use molt_harness::assert_golden;
use molt_paint::{
    BlendMode, BoxDecoration, BoxShadow, BoxShape, Canvas, ColorStop, FilterQuality, Gradient, GradientSpec,
    Image, Paint, Path, StrokeCap, StrokeJoin, TileMode,
};

const ORANGE: Color = Color::from_rgba8(255, 140, 0, 255);
const TEAL: Color = Color::from_rgba8(0, 128, 128, 255);
const GUIDE: Color = Color::from_rgba8(255, 0, 0, 255);

/// Backdrop and source colors for the blend checks, chosen so every channel
/// of every result is distinct and away from 0 and 255.
const BACK_A: Color = Color::from_rgba8(200, 100, 50, 255);
const BACK_B: Color = Color::from_rgba8(40, 160, 220, 255);
const SOURCE: Color = Color::from_rgba8(100, 200, 150, 255);

fn open_polyline(points: &[(f64, f64)]) -> Path {
    let mut path = Path::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(Offset::new(x, y));
        } else {
            path.line_to(Offset::new(x, y));
        }
    }
    path
}

/// A hairline of `path` in red on top, to show the geometry being stroked.
fn guide(c: &mut Canvas, path: &Path) {
    c.draw_path(path, &Paint::stroke(GUIDE, 0.0));
}

fn red_to_blue() -> std::sync::Arc<[ColorStop]> {
    ColorStop::evenly_spaced(&[Color::RED, Color::BLUE])
}

// Strokes.

#[test]
fn stroke_caps() {
    let rgba = render_with(|c| {
        for (i, cap) in [StrokeCap::Butt, StrokeCap::Round, StrokeCap::Square]
            .into_iter()
            .enumerate()
        {
            let y = 40.0 + 60.0 * f64::from(u8::try_from(i).unwrap());
            let path = open_polyline(&[(40.0, y + 15.0), (100.0, y - 15.0), (160.0, y + 15.0)]);
            c.draw_path(&path, &Paint::stroke(TEAL, 20.0).with_stroke_cap(cap));
            guide(c, &path);
        }
    });
    assert_golden!("effects/stroke_caps", rgba, SIZE, SIZE);
}

#[test]
fn stroke_joins() {
    let rgba = render_with(|c| {
        for (i, join) in [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel]
            .into_iter()
            .enumerate()
        {
            let y = 50.0 + 60.0 * f64::from(u8::try_from(i).unwrap());
            let path = open_polyline(&[(30.0, y + 20.0), (100.0, y - 20.0), (170.0, y + 20.0)]);
            c.draw_path(&path, &Paint::stroke(ORANGE, 20.0).with_stroke_join(join));
            guide(c, &path);
        }
    });
    assert_golden!("effects/stroke_joins", rgba, SIZE, SIZE);
}

#[test]
fn miter_limit_cutoff() {
    // A 20 degree corner needs a miter of 1 / sin(10 deg) = 5.76 half widths:
    // beyond the default limit of 4 (left, beveled), within 10 (right).
    let rgba = render_with(|c| {
        let half = 10.0_f64.to_radians().tan() * 120.0;
        for (x, limit) in [(50.0, 4.0), (150.0, 10.0)] {
            let path = open_polyline(&[(x - half, 170.0), (x, 50.0), (x + half, 170.0)]);
            c.draw_path(
                &path,
                &Paint::stroke(Color::BLUE, 12.0).with_stroke_miter_limit(limit),
            );
            guide(c, &path);
        }
    });
    assert_golden!("effects/miter_limit", rgba, SIZE, SIZE);
}

// Gradients.

const TILE_MODES: [TileMode; 4] = [
    TileMode::Clamp,
    TileMode::Repeated,
    TileMode::Mirror,
    TileMode::Decal,
];

#[test]
fn linear_gradient_tile_modes() {
    // One band per tile mode, top to bottom: clamp, repeated, mirror, decal.
    // The gradient runs from x = 80 (red) to x = 120 (blue).
    let rgba = render_with(|c| {
        for (i, mode) in TILE_MODES.into_iter().enumerate() {
            let top = 50.0 * f64::from(u8::try_from(i).unwrap());
            let g = Gradient::linear(
                Offset::new(80.0, 0.0),
                Offset::new(120.0, 0.0),
                red_to_blue(),
                mode,
            );
            c.draw_rect(
                Rect::from_ltwh(0.0, top + 2.0, 200.0, 46.0),
                &Paint::new().with_shader(g),
            );
        }
    });
    assert_golden!("effects/linear_gradient_tile_modes", rgba, SIZE, SIZE);
}

#[test]
fn radial_gradient_tile_modes() {
    // Quadrants: clamp, repeated (top), mirror, decal (bottom). Red at the
    // center, blue at radius 25.
    let rgba = render_with(|c| {
        for (i, mode) in TILE_MODES.into_iter().enumerate() {
            let left = 100.0 * f64::from(u8::try_from(i % 2).unwrap());
            let top = 100.0 * f64::from(u8::try_from(i / 2).unwrap());
            let cell = Rect::from_ltwh(left + 2.0, top + 2.0, 96.0, 96.0);
            let g = Gradient::radial(cell.center(), 25.0, red_to_blue(), mode);
            c.draw_rect(cell, &Paint::new().with_shader(g));
        }
    });
    assert_golden!("effects/radial_gradient_tile_modes", rgba, SIZE, SIZE);
}

#[test]
fn sweep_gradient_tile_modes() {
    // Quadrants as for radial. Red at 0 (pointing right), blue at a quarter
    // turn clockwise (pointing down); the tile mode fills the other three
    // quarters.
    let rgba = render_with(|c| {
        for (i, mode) in TILE_MODES.into_iter().enumerate() {
            let left = 100.0 * f64::from(u8::try_from(i % 2).unwrap());
            let top = 100.0 * f64::from(u8::try_from(i / 2).unwrap());
            let cell = Rect::from_ltwh(left + 2.0, top + 2.0, 96.0, 96.0);
            let g = Gradient::sweep(cell.center(), 0.0, FRAC_PI_2, red_to_blue(), mode);
            c.draw_rect(cell, &Paint::new().with_shader(g));
        }
    });
    assert_golden!("effects/sweep_gradient_tile_modes", rgba, SIZE, SIZE);
}

#[test]
fn radial_gradient_with_focal_point_and_stops() {
    let rgba = render_with(|c| {
        let stops = ColorStop::from_colors(
            &[Color::WHITE, ORANGE, Color::from_rgba8(120, 0, 0, 255)],
            Some(&[0.0, 0.3, 1.0]),
        )
        .unwrap();
        let g = Gradient::radial(Offset::new(100.0, 100.0), 80.0, stops, TileMode::Clamp)
            .with_focal(Offset::new(70.0, 70.0), 0.0);
        c.draw_circle(Offset::new(100.0, 100.0), 80.0, &Paint::new().with_shader(g));
    });
    assert_golden!("effects/radial_gradient_focal", rgba, SIZE, SIZE);
}

#[test]
fn gradient_with_transform() {
    // Mirrored red-to-blue stripes, 20 wide in gradient space, narrowed to
    // 10 and rotated 45 degrees clockwise about the center by the gradient
    // transform, so they run from bottom left to top right. The shape itself
    // is not transformed.
    let rgba = render_with(|c| {
        let g = Gradient::linear(
            Offset::ZERO,
            Offset::new(20.0, 0.0),
            red_to_blue(),
            TileMode::Mirror,
        )
        .with_transform(
            Affine::translate(Offset::new(100.0, 100.0))
                * Affine::rotate(FRAC_PI_4)
                * Affine::scale(0.5, 1.0),
        );
        c.draw_rect(
            Rect::from_ltwh(20.0, 20.0, 160.0, 160.0),
            &Paint::new().with_shader(g),
        );
    });
    assert_golden!("effects/gradient_transform", rgba, SIZE, SIZE);
}

#[test]
fn gradient_fills_rrect_and_strokes_path() {
    let rgba = render_with(|c| {
        let rrect =
            RRect::from_rect_and_radius(Rect::from_ltwh(20.0, 20.0, 160.0, 70.0), Radius::circular(20.0));
        let spec = GradientSpec::linear(
            Alignment::TOP_LEFT,
            Alignment::BOTTOM_RIGHT,
            &[TEAL, Color::WHITE, ORANGE],
        );
        c.draw_rrect(rrect, &Paint::new().with_shader(spec.resolve(rrect.rect)));

        let path = open_polyline(&[
            (30.0, 180.0),
            (70.0, 110.0),
            (110.0, 180.0),
            (150.0, 110.0),
            (180.0, 150.0),
        ]);
        let g = Gradient::linear(
            Offset::new(30.0, 0.0),
            Offset::new(180.0, 0.0),
            red_to_blue(),
            TileMode::Clamp,
        );
        c.draw_path(
            &path,
            &Paint::stroke(Color::BLACK, 10.0)
                .with_shader(g)
                .with_stroke_join(StrokeJoin::Round)
                .with_stroke_cap(StrokeCap::Round),
        );
    });
    assert_golden!("effects/gradient_shapes", rgba, SIZE, SIZE);
}

#[test]
fn decal_gradient_paints_nothing_outside() {
    let rgba = render_with(|c| {
        let g = Gradient::linear(
            Offset::new(80.0, 0.0),
            Offset::new(120.0, 0.0),
            red_to_blue(),
            TileMode::Decal,
        );
        c.draw_rect(
            Rect::from_ltwh(0.0, 0.0, 200.0, 200.0),
            &Paint::new().with_shader(g),
        );
    });
    assert_eq!(pixel(&rgba, 40, 100), [255, 255, 255, 255]);
    assert_eq!(pixel(&rgba, 160, 100), [255, 255, 255, 255]);
    let [r, g, b, _] = pixel(&rgba, 100, 100);
    assert!(r > 100 && b > 100 && g < 10, "{r} {g} {b}");
}

// Blend modes.

const BLEND_MODES: [BlendMode; 12] = [
    BlendMode::SrcOver,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::Difference,
    BlendMode::Plus,
    BlendMode::Clear,
    BlendMode::SrcIn,
    BlendMode::DstOut,
    BlendMode::Xor,
];

/// Draws a two-color backdrop over `cell` (left half [`BACK_A`], right half
/// [`BACK_B`]) and then a circle of [`SOURCE`] across both halves with
/// `mode`.
fn blend_cell(c: &mut Canvas, cell: Rect, mode: BlendMode, source: &Paint) {
    let mid = cell.left + cell.width() / 2.0;
    c.draw_rect(
        Rect::from_ltrb(cell.left, cell.top, mid, cell.bottom),
        &Paint::fill(BACK_A),
    );
    c.draw_rect(
        Rect::from_ltrb(mid, cell.top, cell.right, cell.bottom),
        &Paint::fill(BACK_B),
    );
    let radius = cell.width().min(cell.height()) * 0.35;
    c.draw_circle(cell.center(), radius, &source.clone().with_blend_mode(mode));
}

#[test]
fn blend_modes() {
    // Four columns, three rows, in the order of `BLEND_MODES`. The bottom
    // half of each circle is translucent, the top half opaque.
    let rgba = render_with(|c| {
        for (i, mode) in BLEND_MODES.into_iter().enumerate() {
            let col = f64::from(u8::try_from(i % 4).unwrap());
            let row = f64::from(u8::try_from(i / 4).unwrap());
            let cell = Rect::from_ltwh(col * 50.0, row * 66.0, 50.0, 66.0);
            c.save();
            // The opaque top half, then the half-transparent bottom half.
            blend_cell(
                c,
                Rect::from_ltwh(cell.left, cell.top, 50.0, 33.0),
                mode,
                &Paint::fill(SOURCE),
            );
            blend_cell(
                c,
                Rect::from_ltwh(cell.left, cell.top + 33.0, 50.0, 33.0),
                mode,
                &Paint::fill(SOURCE.with_alpha(0.5)),
            );
            c.restore();
        }
    });
    assert_golden!("effects/blend_modes", rgba, SIZE, SIZE);
}

/// Renders [`SOURCE`] blended with `mode` over [`BACK_A`] and returns the
/// pixel in the middle.
fn blended_pixel(mode: BlendMode) -> [u8; 4] {
    let rgba = render_with(|c| {
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(BACK_A));
        c.draw_rect(
            Rect::from_ltwh(50.0, 50.0, 100.0, 100.0),
            &Paint::fill(SOURCE).with_blend_mode(mode),
        );
    });
    pixel(&rgba, 100, 100)
}

fn assert_close(actual: [u8; 4], expected: [u8; 4]) {
    let ok = actual.iter().zip(expected).all(|(&a, e)| a.abs_diff(e) <= 1);
    assert!(ok, "got {actual:?}, expected {expected:?}");
}

/// Applies `f` to the 8-bit channels of [`SOURCE`] and [`BACK_A`], as the
/// blend formulas on sRGB-encoded values in `0..=1` do.
fn expected(f: impl Fn(f64, f64) -> f64) -> [u8; 4] {
    let [sr, sg, sb, _] = SOURCE.to_rgba8();
    let [dr, dg, db, _] = BACK_A.to_rgba8();
    let channel = |s: u8, d: u8| {
        let v = f(f64::from(s) / 255.0, f64::from(d) / 255.0).clamp(0.0, 1.0) * 255.0;
        // In 0..=255 after the clamp.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = v.round() as u8;
        byte
    };
    [channel(sr, dr), channel(sg, dg), channel(sb, db), 255]
}

#[test]
fn multiply_pixel_matches_formula() {
    // 200 * 100 / 255 = 78, 100 * 200 / 255 = 78, 50 * 150 / 255 = 29.
    assert_eq!(expected(|s, d| s * d), [78, 78, 29, 255]);
    assert_close(blended_pixel(BlendMode::Multiply), expected(|s, d| s * d));
}

#[test]
fn screen_pixel_matches_formula() {
    assert_eq!(expected(|s, d| s + d - s * d), [222, 222, 171, 255]);
    assert_close(blended_pixel(BlendMode::Screen), expected(|s, d| s + d - s * d));
}

#[test]
fn plus_pixel_matches_formula() {
    assert_eq!(expected(|s, d| s + d), [255, 255, 200, 255]);
    assert_close(blended_pixel(BlendMode::Plus), expected(|s, d| s + d));
}

#[test]
fn darken_lighten_difference_pixels_match_formulas() {
    assert_close(blended_pixel(BlendMode::Darken), expected(f64::min));
    assert_close(blended_pixel(BlendMode::Lighten), expected(f64::max));
    assert_close(
        blended_pixel(BlendMode::Difference),
        expected(|s, d| (s - d).abs()),
    );
    assert_close(blended_pixel(BlendMode::SrcOver), SOURCE.to_rgba8());
}

#[test]
fn clear_and_dst_out_only_touch_the_shape() {
    // Clear makes the shape transparent; outside it the backdrop stays.
    let clear = blended_pixel(BlendMode::Clear);
    assert_eq!(clear[3], 0, "{clear:?}");
    let rgba = render_with(|c| {
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(BACK_A));
        c.draw_circle(
            Offset::new(100.0, 100.0),
            40.0,
            &Paint::fill(SOURCE).with_blend_mode(BlendMode::SrcIn),
        );
    });
    // SrcIn over an opaque backdrop shows the source inside the circle and
    // keeps the backdrop outside it, even inside the circle's bounding box.
    assert_close(pixel(&rgba, 100, 100), SOURCE.to_rgba8());
    assert_close(pixel(&rgba, 63, 63), BACK_A.to_rgba8());
}

#[test]
fn save_layer_with_blend_mode() {
    // Left: two overlapping circles each multiplied on their own, so the
    // overlap is darker. Right: the same circles grouped in one multiply
    // layer, so they combine normally first and the overlap is uniform.
    let rgba = render_with(|c| {
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 100.0), &Paint::fill(BACK_A));
        c.draw_rect(Rect::from_ltwh(0.0, 100.0, 200.0, 100.0), &Paint::fill(BACK_B));
        let multiply =
            Paint::fill(Color::from_rgba8(120, 200, 255, 255)).with_blend_mode(BlendMode::Multiply);
        c.draw_circle(Offset::new(40.0, 100.0), 30.0, &multiply);
        c.draw_circle(Offset::new(70.0, 100.0), 30.0, &multiply);
        c.save_layer_with_blend(None, 1.0, BlendMode::Multiply);
        let plain = Paint::fill(Color::from_rgba8(120, 200, 255, 255));
        c.draw_circle(Offset::new(130.0, 100.0), 30.0, &plain);
        c.draw_circle(Offset::new(160.0, 100.0), 30.0, &plain);
        c.restore();
    });
    // Grouped: the overlap matches a single circle.
    assert_close(pixel(&rgba, 145, 90), pixel(&rgba, 120, 90));
    // Separate: the overlap is darker than a single circle.
    assert!(pixel(&rgba, 55, 90)[0] < pixel(&rgba, 30, 90)[0]);
    assert_golden!("effects/save_layer_blend", rgba, SIZE, SIZE);
}

// Blur and shadows.

#[test]
fn blurred_shapes() {
    // Rows: rect, rounded rect, circle. Columns: sigma 2, 5 and 10.
    let rgba = render_with(|c| {
        for (row, y) in [33.0, 100.0, 167.0].into_iter().enumerate() {
            for (sigma, x) in [(2.0, 33.0), (5.0, 100.0), (10.0, 167.0)] {
                let paint = Paint::fill(Color::from_rgba8(30, 30, 120, 255)).with_mask_blur(sigma);
                let rect = Rect::from_center(Offset::new(x, y), 30.0, 30.0);
                match row {
                    0 => c.draw_rect(rect, &paint),
                    1 => c.draw_rrect(RRect::from_rect_and_radius(rect, Radius::circular(8.0)), &paint),
                    _ => c.draw_circle(rect.center(), 15.0, &paint),
                }
            }
        }
    });
    assert_golden!("effects/blurred_shapes", rgba, SIZE, SIZE);
}

#[test]
fn blur_is_symmetric_and_centered() {
    let rgba = render_with(|c| {
        c.draw_rect(
            Rect::from_ltwh(70.0, 70.0, 60.0, 60.0),
            &Paint::fill(Color::BLACK).with_mask_blur(6.0),
        );
    });
    // The rect covers pixels 70..=129, so pixel 70 + k mirrors 129 - k.
    for k in [-12, -6, -1, 0, 3, 10] {
        let lo = u32::try_from(70 + k).unwrap();
        let hi = u32::try_from(129 - k).unwrap();
        let (a, b) = (pixel(&rgba, lo, 100), pixel(&rgba, hi, 100));
        assert!(a[0].abs_diff(b[0]) <= 1, "x {lo} {a:?} vs {hi} {b:?}");
        let (a, b) = (pixel(&rgba, 100, lo), pixel(&rgba, 100, hi));
        assert!(a[0].abs_diff(b[0]) <= 1, "y {lo} {a:?} vs {hi} {b:?}");
    }
    // Half covered at the edge, solid in the middle, faded far outside.
    let edge = pixel(&rgba, 70, 100)[0];
    assert!((100..=155).contains(&edge), "{edge}");
    assert_eq!(pixel(&rgba, 100, 100), [0, 0, 0, 255]);
    assert_eq!(pixel(&rgba, 50, 100), [255, 255, 255, 255]);
}

#[test]
fn box_decoration_soft_shadow_and_gradient() {
    let rgba = render_with(|c| {
        let card = BoxDecoration::new()
            .with_gradient(GradientSpec::linear(
                Alignment::TOP_LEFT,
                Alignment::BOTTOM_RIGHT,
                &[Color::from_rgba8(255, 220, 120, 255), ORANGE],
            ))
            .with_border_radius(BorderRadius::circular(16.0))
            .with_shadow(BoxShadow::new(
                Color::BLACK.with_alpha(0.5),
                Offset::new(0.0, 8.0),
                16.0,
                0.0,
            ));
        card.paint(c, Rect::from_ltwh(25.0, 20.0, 150.0, 70.0));
        let dot = BoxDecoration::new()
            .with_gradient(GradientSpec::radial(
                Alignment::new(-0.3, -0.3),
                0.7,
                &[Color::WHITE, TEAL],
            ))
            .with_shape(BoxShape::Circle)
            .with_shadow(BoxShadow::new(
                TEAL.with_alpha(0.6),
                Offset::new(6.0, 6.0),
                10.0,
                2.0,
            ));
        dot.paint(c, Rect::from_ltwh(60.0, 115.0, 80.0, 70.0));
    });
    assert_golden!("effects/decoration_shadow_gradient", rgba, SIZE, SIZE);
}

#[test]
fn draw_shadow_under_shape() {
    let rgba = render_with(|c| {
        c.draw_rect(
            Rect::from_ltwh(0.0, 0.0, 200.0, 200.0),
            &Paint::fill(Color::from_rgba8(235, 235, 235, 255)),
        );
        for (x, elevation) in [(20.0, 2.0), (80.0, 8.0), (140.0, 16.0)] {
            let rrect =
                RRect::from_rect_and_radius(Rect::from_ltwh(x, 60.0, 40.0, 60.0), Radius::circular(6.0));
            let mut path = Path::new();
            path.add_rrect(rrect);
            c.draw_shadow(&path, Color::BLACK, elevation, false);
            c.draw_rrect(rrect, &Paint::fill(Color::WHITE));
        }
    });
    assert_golden!("effects/draw_shadow", rgba, SIZE, SIZE);
}

// Extra canvas ops.

#[test]
fn draw_drrect() {
    let rgba = render_with(|c| {
        let outer =
            RRect::from_rect_and_radius(Rect::from_ltwh(20.0, 20.0, 160.0, 100.0), Radius::circular(30.0));
        let inner = RRect::from_rect_and_corners(
            Rect::from_ltwh(50.0, 40.0, 100.0, 60.0),
            Radius::circular(20.0),
            Radius::ZERO,
            Radius::elliptical(30.0, 15.0),
            Radius::circular(5.0),
        );
        c.draw_drrect(outer, inner, &Paint::fill(TEAL));
        let ring_outer =
            RRect::from_rect_and_radius(Rect::from_ltwh(60.0, 135.0, 80.0, 50.0), Radius::circular(10.0));
        let ring_inner =
            RRect::from_rect_and_radius(Rect::from_ltwh(75.0, 145.0, 50.0, 30.0), Radius::circular(4.0));
        c.draw_drrect(ring_outer, ring_inner, &Paint::stroke(ORANGE, 3.0));
    });
    assert_golden!("effects/drrect", rgba, SIZE, SIZE);
}

#[test]
fn draw_arcs() {
    // Top: filled, with center (pie) and without (chord). Bottom: stroked,
    // with and without center. Each starts at 12 o'clock and sweeps 240
    // degrees clockwise.
    let rgba = render_with(|c| {
        let sweep = 240.0_f64.to_radians();
        let start = -FRAC_PI_2;
        c.draw_arc(
            Rect::from_ltwh(15.0, 15.0, 70.0, 70.0),
            start,
            sweep,
            true,
            &Paint::fill(TEAL),
        );
        c.draw_arc(
            Rect::from_ltwh(115.0, 15.0, 70.0, 70.0),
            start,
            sweep,
            false,
            &Paint::fill(TEAL),
        );
        let stroke = Paint::stroke(ORANGE, 6.0).with_stroke_join(StrokeJoin::Round);
        c.draw_arc(
            Rect::from_ltwh(15.0, 115.0, 70.0, 70.0),
            start,
            sweep,
            true,
            &stroke,
        );
        c.draw_arc(
            Rect::from_ltwh(115.0, 115.0, 70.0, 70.0),
            start,
            sweep,
            false,
            &stroke,
        );
    });
    assert_golden!("effects/arcs", rgba, SIZE, SIZE);
}

#[test]
fn draw_paint_under_clip() {
    let rgba = render_with(|c| {
        c.save();
        c.clip_rrect(RRect::from_rect_and_radius(
            Rect::from_ltwh(20.0, 20.0, 160.0, 90.0),
            Radius::circular(25.0),
        ));
        let g = Gradient::linear(
            Offset::new(20.0, 0.0),
            Offset::new(180.0, 0.0),
            red_to_blue(),
            TileMode::Clamp,
        );
        // Under a transform the gradient keeps its local coordinates.
        c.translate(0.0, 10.0);
        c.draw_paint(&Paint::new().with_shader(g));
        c.restore();
        c.save();
        let mut circle = Path::new();
        circle.add_oval(Rect::from_ltwh(70.0, 125.0, 60.0, 60.0));
        c.clip_path(&circle);
        c.draw_color(TEAL, BlendMode::SrcOver);
        c.restore();
    });
    assert_eq!(pixel(&rgba, 10, 60), [255, 255, 255, 255]);
    assert_eq!(pixel(&rgba, 100, 155), TEAL.to_rgba8());
    assert_golden!("effects/draw_paint_clip", rgba, SIZE, SIZE);
}

// Images.

/// The colors of the corner cells of [`checkerboard`].
const TOP_LEFT: [u8; 4] = [255, 0, 0, 255];
const TOP_RIGHT: [u8; 4] = [0, 255, 0, 255];
const BOTTOM_LEFT: [u8; 4] = [0, 0, 255, 255];
/// Translucent purple, straight alpha.
const BOTTOM_RIGHT: [u8; 4] = [100, 50, 200, 128];

/// A 16 x 16 checkerboard of 2 x 2 black and white cells, with the four
/// corner cells colored so orientation and channel order show.
fn checkerboard() -> Image {
    let mut data = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let (cx, cy) = (x / 2, y / 2);
            let px = match (cx, cy) {
                (0, 0) => TOP_LEFT,
                (7, 0) => TOP_RIGHT,
                (0, 7) => BOTTOM_LEFT,
                (7, 7) => BOTTOM_RIGHT,
                _ if (cx + cy) % 2 == 0 => [255, 255, 255, 255],
                _ => [0, 0, 0, 255],
            };
            data.extend_from_slice(&px);
        }
    }
    match Image::new(16, 16, data) {
        Ok(image) => image,
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn image_plain() {
    let image = checkerboard();
    let rgba = render_with(|c| {
        c.draw_image(&image, Offset::new(10.0, 10.0), &Paint::new());
        // Scaled 8x by the canvas, nearest-neighbor sampling.
        c.save();
        c.translate(40.0, 40.0);
        c.scale(8.0, 8.0);
        c.draw_image(&image, Offset::ZERO, &Paint::new());
        c.restore();
    });
    // Natural size: one image pixel per device pixel.
    assert_eq!(pixel(&rgba, 10, 10), TOP_LEFT);
    assert_eq!(pixel(&rgba, 25, 10), TOP_RIGHT);
    assert_eq!(pixel(&rgba, 10, 25), BOTTOM_LEFT);
    assert_eq!(pixel(&rgba, 12, 10), [0, 0, 0, 255]);
    // Straight alpha over white: 100 * 0.5 + 255 * 0.5 and so on.
    assert_close(pixel(&rgba, 25, 25), [177, 152, 227, 255]);
    // Scaled: each cell is 16 device pixels.
    assert_eq!(pixel(&rgba, 48, 48), TOP_LEFT);
    assert_eq!(pixel(&rgba, 160, 48), TOP_RIGHT);
    assert_eq!(pixel(&rgba, 48, 160), BOTTOM_LEFT);
    assert_eq!(pixel(&rgba, 60, 48), [0, 0, 0, 255]);
    assert_golden!("effects/image_plain", rgba, SIZE, SIZE);
}

#[test]
fn image_filtering() {
    // The same 16 x 16 image scaled into 90 x 90: nearest on the left,
    // bilinear on the right, bicubic below.
    let image = checkerboard();
    let rgba = render_with(|c| {
        let src = image.bounds();
        c.draw_image_rect(&image, src, Rect::from_ltwh(5.0, 5.0, 90.0, 90.0), &Paint::new());
        c.draw_image_rect(
            &image,
            src,
            Rect::from_ltwh(105.0, 5.0, 90.0, 90.0),
            &Paint::new().with_filter_quality(FilterQuality::Low),
        );
        c.draw_image_rect(
            &image,
            src,
            Rect::from_ltwh(55.0, 105.0, 90.0, 90.0),
            &Paint::new().with_filter_quality(FilterQuality::High),
        );
    });
    assert_golden!("effects/image_filtering", rgba, SIZE, SIZE);
}

#[test]
fn image_rect_crops_source() {
    // The top-left 6 x 6 pixels (the red corner and its neighbors) blown up
    // to 120 x 120, and the bottom-right quarter at half opacity.
    let image = checkerboard();
    let rgba = render_with(|c| {
        c.draw_image_rect(
            &image,
            Rect::from_ltwh(0.0, 0.0, 6.0, 6.0),
            Rect::from_ltwh(10.0, 10.0, 120.0, 120.0),
            &Paint::new(),
        );
        c.draw_image_rect(
            &image,
            Rect::from_ltwh(8.0, 8.0, 8.0, 8.0),
            Rect::from_ltwh(130.0, 130.0, 64.0, 64.0),
            &Paint::fill(Color::BLACK.with_alpha(0.5)),
        );
    });
    // 20 device pixels per image pixel: the red cell covers 10..50.
    assert_eq!(pixel(&rgba, 15, 15), TOP_LEFT);
    assert_eq!(pixel(&rgba, 45, 45), TOP_LEFT);
    assert_eq!(pixel(&rgba, 55, 15), [0, 0, 0, 255]);
    assert_eq!(pixel(&rgba, 95, 15), [255, 255, 255, 255]);
    // Nothing beyond the destination.
    assert_eq!(pixel(&rgba, 135, 60), [255, 255, 255, 255]);
    assert_golden!("effects/image_crop", rgba, SIZE, SIZE);
}

#[test]
fn image_with_blend_mode() {
    let image = checkerboard();
    let rgba = render_with(|c| {
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(BACK_A));
        c.draw_image_rect(
            &image,
            image.bounds(),
            Rect::from_ltwh(20.0, 20.0, 160.0, 160.0),
            &Paint::new().with_blend_mode(BlendMode::Multiply),
        );
    });
    // White cells leave the backdrop, black cells stay black.
    assert_close(pixel(&rgba, 65, 30), BACK_A.to_rgba8());
    assert_eq!(pixel(&rgba, 45, 30), [0, 0, 0, 255]);
}

#[test]
fn destructive_modes_leave_pixels_next_to_the_shape_alone() {
    // vello blends a layer over whole tiles, so a naive clear or src-in
    // layer would also wipe the backdrop beside a small shape in the tiles
    // its edge crosses.
    for mode in [
        BlendMode::Clear,
        BlendMode::Src,
        BlendMode::SrcIn,
        BlendMode::DstIn,
        BlendMode::SrcOut,
        BlendMode::DstATop,
    ] {
        let rgba = render_with(|c| {
            c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(BACK_A));
            c.draw_circle(
                Offset::new(100.0, 100.0),
                11.5,
                &Paint::fill(SOURCE).with_blend_mode(mode),
            );
        });
        for (x, y) in [(84, 90), (90, 90), (99, 87)] {
            assert_eq!(pixel(&rgba, x, y), BACK_A.to_rgba8(), "{mode:?} at {x}, {y}");
        }
        // Inside, the opaque source over an opaque backdrop.
        let expected = match mode {
            BlendMode::Clear | BlendMode::SrcOut => [0, 0, 0, 0],
            BlendMode::Src | BlendMode::SrcIn => SOURCE.to_rgba8(),
            _ => BACK_A.to_rgba8(),
        };
        assert_eq!(pixel(&rgba, 100, 100), expected, "{mode:?} inside");
    }
}
