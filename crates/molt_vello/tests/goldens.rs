//! Golden images for display list playback. Run with `UPDATE_GOLDENS=1` to
//! regenerate them.

mod common;

use std::f64::consts::FRAC_PI_4;
use std::sync::Arc;

use common::{SIZE, render_with};
use molt_core::{Color, Offset, RRect, Radius, Rect};
use molt_harness::assert_golden;
use molt_paint::{Canvas, Paint, Path};

const ORANGE: Color = Color::from_rgba8(255, 140, 0, 255);
const TEAL: Color = Color::from_rgba8(0, 128, 128, 255);

/// A wavy closed shape with quadratic and cubic segments.
fn curvy_path() -> Path {
    let mut p = Path::new();
    p.move_to(Offset::new(30.0, 150.0))
        .quad_to(Offset::new(60.0, 20.0), Offset::new(100.0, 100.0))
        .cubic_to(
            Offset::new(130.0, 160.0),
            Offset::new(170.0, 20.0),
            Offset::new(175.0, 120.0),
        )
        .line_to(Offset::new(170.0, 175.0))
        .close();
    p
}

/// Fills the image with pale blue, so layer transparency is easy to see.
fn pale_background(c: &mut Canvas) {
    c.draw_rect(
        Rect::from_ltwh(0.0, 0.0, 200.0, 200.0),
        &Paint::fill(Color::from_rgba8(220, 220, 255, 255)),
    );
}

#[test]
fn fill_rect() {
    let rgba = render_with(|c| {
        c.draw_rect(Rect::from_ltwh(40.0, 60.0, 120.0, 80.0), &Paint::fill(Color::RED));
    });
    assert_golden!("shapes/fill_rect", rgba, SIZE, SIZE);
}

#[test]
fn stroke_rect_thick() {
    let rgba = render_with(|c| {
        c.draw_rect(
            Rect::from_ltwh(50.0, 50.0, 100.0, 100.0),
            &Paint::stroke(Color::BLUE, 16.0),
        );
    });
    assert_golden!("shapes/stroke_rect_thick", rgba, SIZE, SIZE);
}

#[test]
fn hairline() {
    let rgba = render_with(|c| {
        let hair = Paint::stroke(Color::BLACK, 0.0);
        c.draw_rect(Rect::from_ltwh(20.5, 20.5, 60.0, 60.0), &hair);
        // Under a 4x scale the hairline stays one device pixel wide.
        c.save();
        c.translate(100.0, 100.0);
        c.scale(4.0, 4.0);
        c.draw_rect(Rect::from_ltwh(0.125, 0.125, 20.0, 20.0), &hair);
        c.restore();
        c.draw_line(Offset::new(20.0, 150.0), Offset::new(90.0, 190.0), &hair);
    });
    assert_golden!("shapes/hairline", rgba, SIZE, SIZE);
}

#[test]
fn rrect_uniform() {
    let rgba = render_with(|c| {
        c.draw_rrect(
            RRect::from_rect_and_radius(Rect::from_ltwh(30.0, 50.0, 140.0, 100.0), Radius::circular(24.0)),
            &Paint::fill(TEAL),
        );
    });
    assert_golden!("shapes/rrect_uniform", rgba, SIZE, SIZE);
}

#[test]
fn rrect_elliptical_corners() {
    let rgba = render_with(|c| {
        let rrect = RRect::from_rect_and_corners(
            Rect::from_ltwh(20.0, 30.0, 160.0, 140.0),
            Radius::elliptical(60.0, 20.0),
            Radius::circular(10.0),
            Radius::elliptical(20.0, 70.0),
            Radius::ZERO,
        );
        c.draw_rrect(rrect, &Paint::fill(ORANGE));
        c.draw_rrect(rrect, &Paint::stroke(Color::BLACK, 3.0));
    });
    assert_golden!("shapes/rrect_elliptical_corners", rgba, SIZE, SIZE);
}

#[test]
fn oval() {
    let rgba = render_with(|c| {
        c.draw_oval(
            Rect::from_ltwh(20.0, 60.0, 160.0, 80.0),
            &Paint::fill(Color::GREEN),
        );
        c.draw_circle(Offset::new(100.0, 100.0), 30.0, &Paint::stroke(Color::BLACK, 4.0));
    });
    assert_golden!("shapes/oval", rgba, SIZE, SIZE);
}

#[test]
fn line() {
    let rgba = render_with(|c| {
        // A fill paint still strokes: lines are always stroked.
        c.draw_line(
            Offset::new(20.0, 30.0),
            Offset::new(180.0, 170.0),
            &Paint::fill(Color::RED).with_stroke_width(8.0),
        );
        c.draw_line(
            Offset::new(20.0, 170.0),
            Offset::new(180.0, 170.0),
            &Paint::stroke(Color::BLUE, 3.0),
        );
    });
    assert_golden!("shapes/line", rgba, SIZE, SIZE);
}

#[test]
fn path_fill_and_stroke() {
    let rgba = render_with(|c| {
        let path = curvy_path();
        c.draw_path(&path, &Paint::fill(Color::from_rgba8(150, 60, 200, 255)));
        c.draw_path(&path, &Paint::stroke(Color::BLACK, 4.0));
    });
    assert_golden!("shapes/path_fill_and_stroke", rgba, SIZE, SIZE);
}

#[test]
fn semi_transparent_colors() {
    let rgba = render_with(|c| {
        c.draw_rect(
            Rect::from_ltwh(20.0, 20.0, 110.0, 110.0),
            &Paint::fill(Color::RED.with_alpha(0.5)),
        );
        c.draw_rect(
            Rect::from_ltwh(70.0, 70.0, 110.0, 110.0),
            &Paint::fill(Color::BLUE.with_alpha(0.5)),
        );
    });
    assert_golden!("shapes/semi_transparent", rgba, SIZE, SIZE);
}

#[test]
fn translate() {
    let rgba = render_with(|c| {
        c.translate(100.0, 20.0);
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 60.0, 60.0), &Paint::fill(Color::RED));
    });
    assert_golden!("transform/translate", rgba, SIZE, SIZE);
}

#[test]
fn scale() {
    let rgba = render_with(|c| {
        c.scale(3.0, 1.5);
        c.draw_rect(Rect::from_ltwh(10.0, 20.0, 40.0, 40.0), &Paint::fill(Color::BLUE));
        c.draw_rect(
            Rect::from_ltwh(10.0, 80.0, 40.0, 20.0),
            &Paint::stroke(Color::BLACK, 2.0),
        );
    });
    assert_golden!("transform/scale", rgba, SIZE, SIZE);
}

#[test]
fn rotate() {
    let rgba = render_with(|c| {
        c.translate(100.0, 100.0);
        c.rotate(FRAC_PI_4);
        c.draw_rect(
            Rect::from_ltwh(-50.0, -20.0, 100.0, 40.0),
            &Paint::fill(Color::GREEN),
        );
        // Marks the local +x end, which should point down-right.
        c.draw_circle(Offset::new(50.0, 0.0), 8.0, &Paint::fill(Color::RED));
    });
    assert_golden!("transform/rotate", rgba, SIZE, SIZE);
}

#[test]
fn save_restore_scoping() {
    let rgba = render_with(|c| {
        c.save();
        c.translate(100.0, 100.0);
        c.scale(2.0, 2.0);
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 40.0, 40.0), &Paint::fill(Color::BLUE));
        c.restore();
        // Not transformed: sits at the top left.
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 40.0, 40.0), &Paint::fill(Color::RED));
    });
    assert_golden!("transform/save_restore_scoping", rgba, SIZE, SIZE);
}

#[test]
fn clip_rect() {
    let rgba = render_with(|c| {
        // The circle pokes out of the clip on every side but is narrower
        // than its diagonal, so straight clipped edges and round corners show.
        c.clip_rect(Rect::from_ltwh(50.0, 50.0, 100.0, 100.0));
        c.draw_circle(Offset::new(100.0, 100.0), 65.0, &Paint::fill(Color::RED));
    });
    assert_golden!("clip/clip_rect", rgba, SIZE, SIZE);
}

#[test]
fn clip_rrect() {
    let rgba = render_with(|c| {
        c.clip_rrect(RRect::from_rect_and_radius(
            Rect::from_ltwh(30.0, 30.0, 140.0, 140.0),
            Radius::elliptical(50.0, 25.0),
        ));
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(TEAL));
    });
    assert_golden!("clip/clip_rrect", rgba, SIZE, SIZE);
}

#[test]
fn clip_path() {
    let rgba = render_with(|c| {
        c.clip_path(&curvy_path());
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 100.0), &Paint::fill(Color::RED));
        c.draw_rect(
            Rect::from_ltwh(0.0, 100.0, 200.0, 100.0),
            &Paint::fill(Color::BLUE),
        );
    });
    assert_golden!("clip/clip_path", rgba, SIZE, SIZE);
}

#[test]
fn nested_clips() {
    let rgba = render_with(|c| {
        c.save();
        c.clip_rect(Rect::from_ltwh(20.0, 20.0, 120.0, 120.0));
        c.save();
        c.translate(100.0, 100.0);
        // Under the translation: covers 60..180 on both axes.
        c.clip_rrect(RRect::from_rect_and_radius(
            Rect::from_ltwh(-40.0, -40.0, 120.0, 120.0),
            Radius::circular(30.0),
        ));
        c.translate(-100.0, -100.0);
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(ORANGE));
        c.restore();
        c.restore();
    });
    assert_golden!("clip/nested_clips", rgba, SIZE, SIZE);
}

#[test]
fn clip_restore_then_draw_outside() {
    let rgba = render_with(|c| {
        c.save();
        c.clip_rect(Rect::from_ltwh(0.0, 0.0, 100.0, 100.0));
        c.draw_rect(
            Rect::from_ltwh(50.0, 50.0, 100.0, 100.0),
            &Paint::fill(Color::RED),
        );
        c.restore();
        // Outside the old clip, drawn in full.
        c.draw_rect(
            Rect::from_ltwh(120.0, 120.0, 60.0, 60.0),
            &Paint::fill(Color::BLUE),
        );
    });
    assert_golden!("clip/clip_restore_then_draw_outside", rgba, SIZE, SIZE);
}

#[test]
fn save_layer_group_opacity() {
    let rgba = render_with(|c| {
        pale_background(c);
        // Left: each shape is half transparent on its own, so the overlap is darker.
        c.draw_circle(
            Offset::new(40.0, 70.0),
            30.0,
            &Paint::fill(Color::RED.with_alpha(0.5)),
        );
        c.draw_circle(
            Offset::new(70.0, 70.0),
            30.0,
            &Paint::fill(Color::RED.with_alpha(0.5)),
        );
        // Right: opaque shapes in a 50% layer, so the overlap matches the rest.
        c.save_layer(None, 0.5);
        c.draw_circle(Offset::new(130.0, 70.0), 30.0, &Paint::fill(Color::RED));
        c.draw_circle(Offset::new(160.0, 70.0), 30.0, &Paint::fill(Color::RED));
        c.restore();
        // Bounded layer: the bounds clip the bottom strip.
        c.save_layer(Some(Rect::from_ltwh(20.0, 130.0, 160.0, 40.0)), 0.5);
        c.draw_rect(
            Rect::from_ltwh(10.0, 120.0, 100.0, 60.0),
            &Paint::fill(Color::BLUE),
        );
        c.draw_rect(
            Rect::from_ltwh(60.0, 140.0, 130.0, 50.0),
            &Paint::fill(Color::BLUE),
        );
        c.restore();
    });
    assert_golden!("layer/save_layer_group_opacity", rgba, SIZE, SIZE);
}

#[test]
fn nested_display_list_under_transform() {
    let mut inner = Canvas::new();
    inner.draw_rect(Rect::from_ltwh(0.0, 0.0, 40.0, 40.0), &Paint::fill(Color::RED));
    inner.draw_circle(Offset::new(40.0, 40.0), 15.0, &Paint::fill(Color::BLUE));
    let inner = Arc::new(inner.finish());
    let rgba = render_with(|c| {
        c.draw_display_list(Arc::clone(&inner));
        c.save();
        c.translate(90.0, 90.0);
        c.scale(2.0, 2.0);
        c.draw_display_list(Arc::clone(&inner));
        c.restore();
    });
    assert_golden!("layer/nested_display_list", rgba, SIZE, SIZE);
}
