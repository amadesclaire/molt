use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use molt_core::{Offset, Radius};
use molt_paint::{Canvas, Glyph};
use vello::low_level::vello_encoding::DrawTag;

use super::*;

/// Number of begin-clip and end-clip tags in the scene's encoding.
fn clip_tags(scene: &Scene) -> (usize, usize) {
    let tags = &scene.encoding().draw_tags;
    let begins = tags.iter().filter(|t| **t == DrawTag::BEGIN_CLIP).count();
    let ends = tags.iter().filter(|t| **t == DrawTag::END_CLIP).count();
    (begins, ends)
}

/// Encodes `list` into a fresh scene and checks the layer stack is balanced.
fn encode_balanced(list: &DisplayList) -> Scene {
    let mut scene = Scene::new();
    encode(list, &mut scene, Affine::IDENTITY);
    let (begins, ends) = clip_tags(&scene);
    assert_eq!(begins, ends, "unbalanced layers for {list:?}");
    assert_eq!(scene.encoding().n_open_clips, 0);
    scene
}

fn red() -> Paint {
    Paint::fill(Color::RED)
}

fn unit_rect() -> Rect {
    Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)
}

#[test]
fn affine_conversion_keeps_coefficients() {
    let t = Affine::new([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    assert_eq!(to_kurbo_affine(t).as_coeffs(), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    // Same point mapping and composition order.
    let a = Affine::rotate(0.3) * Affine::translate(Offset::new(4.0, -2.0));
    let p = a.transform_point(Offset::new(7.0, 9.0));
    let q = to_kurbo_affine(a) * Point::new(7.0, 9.0);
    assert!((p.dx - q.x).abs() < 1e-12 && (p.dy - q.y).abs() < 1e-12);
}

#[test]
fn rect_point_and_color_conversions() {
    assert_eq!(
        to_kurbo_rect(Rect::from_ltrb(1.0, 2.0, 3.0, 4.0)),
        kurbo::Rect::new(1.0, 2.0, 3.0, 4.0)
    );
    assert_eq!(to_kurbo_point(Offset::new(1.5, -2.0)), Point::new(1.5, -2.0));
    let c = to_peniko_color(Color::new(0.25, 0.5, 0.75, 0.5));
    assert_eq!(c.components, [0.25, 0.5, 0.75, 0.5]);
    assert_eq!(
        to_peniko_color(Color::RED).to_rgba8().to_u8_array(),
        [255, 0, 0, 255]
    );
}

#[test]
fn bez_path_mirrors_elements() {
    let mut path = Path::new();
    path.move_to(Offset::new(1.0, 1.0))
        .line_to(Offset::new(2.0, 1.0))
        .quad_to(Offset::new(3.0, 2.0), Offset::new(4.0, 1.0))
        .cubic_to(
            Offset::new(5.0, 0.0),
            Offset::new(6.0, 2.0),
            Offset::new(7.0, 1.0),
        )
        .close();
    let bez = to_bez_path(&path);
    assert_eq!(
        bez.elements(),
        &[
            kurbo::PathEl::MoveTo(Point::new(1.0, 1.0)),
            kurbo::PathEl::LineTo(Point::new(2.0, 1.0)),
            kurbo::PathEl::QuadTo(Point::new(3.0, 2.0), Point::new(4.0, 1.0)),
            kurbo::PathEl::CurveTo(Point::new(5.0, 0.0), Point::new(6.0, 2.0), Point::new(7.0, 1.0)),
            kurbo::PathEl::ClosePath,
        ]
    );
    assert!(to_bez_path(&Path::new()).elements().is_empty());
}

#[test]
fn circular_rrect_uses_rounded_rect() {
    let rr = RRect::from_rect_and_radius(Rect::from_ltwh(0.0, 0.0, 100.0, 50.0), Radius::circular(10.0));
    let KurboRRect::Rounded(shape) = to_kurbo_rrect(rr) else {
        panic!("expected a rounded rect");
    };
    assert_eq!(shape.rect(), kurbo::Rect::new(0.0, 0.0, 100.0, 50.0));
    assert_eq!(shape.radii(), kurbo::RoundedRectRadii::from_single_radius(10.0));

    // Mixed circular and square corners are still exact.
    let mixed = RRect::from_rect_and_corners(
        Rect::from_ltwh(0.0, 0.0, 40.0, 40.0),
        Radius::circular(5.0),
        Radius::ZERO,
        Radius::elliptical(-1.0, 3.0),
        Radius::circular(20.0),
    );
    let KurboRRect::Rounded(shape) = to_kurbo_rrect(mixed) else {
        panic!("expected a rounded rect");
    };
    assert_eq!(shape.radii(), kurbo::RoundedRectRadii::new(5.0, 0.0, 0.0, 20.0));
}

#[test]
fn elliptical_or_oversized_rrect_uses_path() {
    let rect = Rect::from_ltwh(0.0, 0.0, 100.0, 50.0);
    let elliptical = RRect::from_rect_and_radius(rect, Radius::elliptical(20.0, 10.0));
    let KurboRRect::Path(path) = to_kurbo_rrect(elliptical) else {
        panic!("expected a path");
    };
    let mut expected = Path::new();
    expected.add_rrect(elliptical);
    assert_eq!(path, to_bez_path(&expected));
    assert_eq!(path.bounding_box(), kurbo::Rect::new(0.0, 0.0, 100.0, 50.0));

    // kurbo would clamp a radius of 40 to 25 on its own; molt scales all
    // corners together, so the path is used.
    let oversized = RRect::from_rect_and_radius(rect, Radius::circular(40.0));
    assert!(matches!(to_kurbo_rrect(oversized), KurboRRect::Path(_)));
}

#[test]
fn hairline_is_one_device_pixel() {
    assert_eq!(hairline_width(kurbo::Affine::IDENTITY), 1.0);
    assert_eq!(hairline_width(kurbo::Affine::scale(4.0)), 0.25);
    assert!((hairline_width(kurbo::Affine::rotate(0.7) * kurbo::Affine::scale(2.0)) - 0.5).abs() < 1e-12);
    // Degenerate transforms fall back to one unit.
    assert_eq!(hairline_width(kurbo::Affine::scale(0.0)), 1.0);
    assert_eq!(
        stroke_style(&Paint::stroke(Color::BLACK, 0.0), kurbo::Affine::scale(2.0)).width,
        0.5
    );
    assert_eq!(
        stroke_style(&Paint::stroke(Color::BLACK, -3.0), kurbo::Affine::IDENTITY).width,
        1.0
    );
    assert_eq!(
        stroke_style(&Paint::stroke(Color::BLACK, 3.0), kurbo::Affine::scale(2.0)).width,
        3.0
    );
}

#[test]
fn every_op_encodes_balanced() {
    let mut path = Path::new();
    path.move_to(Offset::ZERO)
        .quad_to(Offset::new(5.0, 10.0), Offset::new(10.0, 0.0));
    let mut inner = Canvas::new();
    inner.draw_rect(unit_rect(), &red());
    let inner = inner.finish();

    let mut c = Canvas::new();
    c.save();
    c.translate(5.0, 5.0);
    c.scale(2.0, 2.0);
    c.rotate(FRAC_PI_2);
    c.clip_rect(unit_rect());
    c.clip_rrect(RRect::from_rect_and_radius(
        unit_rect(),
        Radius::elliptical(2.0, 3.0),
    ));
    c.clip_path(&path);
    c.save_layer(Some(unit_rect()), 0.5);
    c.draw_rect(unit_rect(), &red());
    c.draw_rrect(
        RRect::from_rect_and_radius(unit_rect(), Radius::circular(2.0)),
        &red(),
    );
    c.draw_oval(unit_rect(), &Paint::stroke(Color::BLUE, 2.0));
    c.draw_line(Offset::ZERO, Offset::new(10.0, 10.0), &red());
    c.draw_path(&path, &Paint::stroke(Color::GREEN, 0.0));
    c.draw_path(&Path::new(), &red());
    c.restore();
    c.save_layer(None, 0.25);
    c.draw_display_list(inner);
    c.restore();
    c.restore();
    let scene = encode_balanced(&c.finish());
    // Three clips and two alpha layers.
    assert_eq!(clip_tags(&scene), (5, 5));
}

#[test]
fn unbalanced_saves_are_closed_at_the_end() {
    let list = DisplayList::from_ops(vec![
        DrawOp::Save,
        DrawOp::ClipRect(unit_rect()),
        DrawOp::SaveLayer {
            bounds: None,
            opacity: 0.5,
        },
        DrawOp::Save,
        DrawOp::ClipRect(unit_rect()),
        DrawOp::ClipRect(unit_rect()),
        DrawOp::DrawRect {
            rect: unit_rect(),
            paint: red(),
        },
    ]);
    let scene = encode_balanced(&list);
    assert_eq!(clip_tags(&scene), (4, 4));
}

#[test]
fn restore_underflow_is_ignored() {
    let list = DisplayList::from_ops(vec![
        DrawOp::Restore,
        DrawOp::ClipRect(unit_rect()),
        DrawOp::Restore,
        DrawOp::Restore,
        DrawOp::Save,
        DrawOp::ClipRect(unit_rect()),
        DrawOp::Restore,
        DrawOp::Restore,
    ]);
    let mut scene = Scene::new();
    // An outer layer opened by the caller must survive the extra restores.
    scene.push_clip_layer(
        Fill::NonZero,
        kurbo::Affine::IDENTITY,
        &kurbo::Rect::new(0.0, 0.0, 1.0, 1.0),
    );
    encode(&list, &mut scene, Affine::IDENTITY);
    assert_eq!(scene.encoding().n_open_clips, 1);
    // The caller's layer plus two clips opened, the two clips closed.
    assert_eq!(clip_tags(&scene), (3, 2));
}

#[test]
fn clips_without_save_stay_open_until_the_end() {
    let list = DisplayList::from_ops(vec![
        DrawOp::ClipRect(unit_rect()),
        DrawOp::ClipPath(Path::new()),
        DrawOp::DrawRect {
            rect: unit_rect(),
            paint: red(),
        },
    ]);
    let mut scene = Scene::new();
    encode(&list, &mut scene, Affine::IDENTITY);
    let tags = &scene.encoding().draw_tags;
    // Both clips open before the fill, and both close after it.
    let last_begin = tags.iter().rposition(|t| *t == DrawTag::BEGIN_CLIP);
    let first_end = tags.iter().position(|t| *t == DrawTag::END_CLIP);
    assert!(last_begin < first_end);
    assert_eq!(clip_tags(&scene), (2, 2));
}

#[test]
fn unbalanced_nested_list_does_not_leak() {
    let nested = Arc::new(DisplayList::from_ops(vec![
        DrawOp::Save,
        DrawOp::Transform(Affine::scale(100.0, 100.0)),
        DrawOp::ClipRect(unit_rect()),
        DrawOp::Restore,
        DrawOp::Restore,
        DrawOp::Restore,
        DrawOp::ClipRect(unit_rect()),
        DrawOp::Transform(Affine::scale(3.0, 3.0)),
        DrawOp::SaveLayer {
            bounds: None,
            opacity: f32::NAN,
        },
    ]));
    let list = DisplayList::from_ops(vec![
        DrawOp::Save,
        DrawOp::ClipRect(unit_rect()),
        DrawOp::DrawDisplayList(Arc::clone(&nested)),
        // This restore must close the outer save, not something nested.
        DrawOp::Restore,
        DrawOp::DrawDisplayList(Arc::clone(&nested)),
        DrawOp::DrawDisplayList(Arc::new(DisplayList::from_ops(vec![DrawOp::DrawDisplayList(
            nested,
        )]))),
    ]);
    let scene = encode_balanced(&list);
    assert_eq!(clip_tags(&scene), (1 + 3 * 3, 1 + 3 * 3));
}

#[test]
fn nested_list_leaves_outer_transform_alone() {
    // The outer transform after a nested list that transforms without saving
    // must be unchanged: compare against encoding without the nested list.
    let nested = Arc::new(DisplayList::from_ops(vec![DrawOp::Transform(Affine::scale(
        5.0, 5.0,
    ))]));
    let rect = DrawOp::DrawRect {
        rect: unit_rect(),
        paint: red(),
    };
    let with = DisplayList::from_ops(vec![DrawOp::DrawDisplayList(nested), rect.clone()]);
    let without = DisplayList::from_ops(vec![rect]);
    let a = encode_balanced(&with);
    let b = encode_balanced(&without);
    assert_eq!(a.encoding().transforms, b.encoding().transforms);
}

#[test]
fn empty_list_encodes_nothing() {
    let scene = encode_balanced(&DisplayList::new());
    assert!(scene.encoding().is_empty());
}

#[test]
fn glyph_run_with_no_glyphs_or_bad_font_is_skipped() {
    let empty_run = GlyphRun {
        font: FontBlob::new(Vec::<u8>::new(), 0),
        font_size: 16.0,
        glyphs: Arc::from(Vec::<Glyph>::new()),
        normalized_coords: Arc::from(Vec::<i16>::new()),
        synthetic_skew: Some(0.2),
        hint: false,
        bounds: Rect::ZERO,
    };
    let bad_font = GlyphRun {
        glyphs: Arc::from(vec![Glyph {
            id: 1,
            x: 0.0,
            y: 0.0,
        }]),
        font: FontBlob::new(vec![1, 2, 3, 4], 0),
        ..empty_run.clone()
    };
    let mut c = Canvas::new();
    c.draw_glyph_run(&empty_run, Offset::new(5.0, 5.0), &red());
    c.draw_glyph_run(&bad_font, Offset::new(5.0, 5.0), &red());
    let mut encoder = SceneEncoder::new();
    let mut scene = Scene::new();
    encoder.encode(&c.finish(), &mut scene, Affine::IDENTITY);
    assert!(scene.encoding().is_empty());
    assert_eq!(encoder.cached_font_count(), 0);
}

/// An OpenType file with a header and no tables. Parses, has no glyphs.
fn tableless_font() -> Vec<u8> {
    let mut data = 0x0001_0000_u32.to_be_bytes().to_vec();
    data.extend_from_slice(&[0; 8]);
    data
}

#[test]
fn glyph_run_caches_the_font_once() {
    let font = FontBlob::new(tableless_font(), 0);
    let run = GlyphRun {
        font: font.clone(),
        font_size: 12.0,
        glyphs: Arc::from(vec![Glyph {
            id: 3,
            x: 1.0,
            y: 2.0,
        }]),
        normalized_coords: Arc::from(vec![0_i16, 16384]),
        synthetic_skew: Some(0.25),
        hint: true,
        bounds: Rect::ZERO,
    };
    let mut c = Canvas::new();
    c.scale(2.0, 2.0);
    c.draw_glyph_run(&run, Offset::new(10.0, 20.0), &red());
    c.draw_glyph_run(&run, Offset::new(10.0, 40.0), &red());
    let list = c.finish();

    let mut encoder = SceneEncoder::new();
    let mut scene = Scene::new();
    encoder.encode(&list, &mut scene, Affine::IDENTITY);
    encoder.encode(&list, &mut scene, Affine::IDENTITY);
    assert_eq!(encoder.cached_font_count(), 1);
    let first = encoder.fonts.get(&font.id()).map(|f| f.data.id());
    encoder.encode(&list, &mut scene, Affine::IDENTITY);
    assert_eq!(encoder.fonts.get(&font.id()).map(|f| f.data.id()), first);
    encoder.clear_font_cache();
    assert_eq!(encoder.cached_font_count(), 0);
}

#[test]
fn font_header_check() {
    assert!(looks_like_font(&tableless_font(), 0));
    assert!(!looks_like_font(&tableless_font(), 1));
    assert!(!looks_like_font(&[], 0));
    assert!(!looks_like_font(b"OTTO", 0));
    // Claims one table but the directory is cut short.
    let mut truncated = tableless_font();
    truncated[5] = 1;
    assert!(!looks_like_font(&truncated, 0));
    truncated.extend_from_slice(&[0; 16]);
    assert!(looks_like_font(&truncated, 0));

    // A collection with one face at offset 16.
    let mut ttc = b"ttcf".to_vec();
    ttc.extend_from_slice(&[0, 1, 0, 0]);
    ttc.extend_from_slice(&1_u32.to_be_bytes());
    ttc.extend_from_slice(&16_u32.to_be_bytes());
    ttc.extend_from_slice(&tableless_font());
    assert!(looks_like_font(&ttc, 0));
    assert!(!looks_like_font(&ttc, 1));
    let mut bad_offset = ttc.clone();
    bad_offset[15] = 200;
    assert!(!looks_like_font(&bad_offset, 0));
}

#[test]
fn transform_argument_maps_the_list() {
    let mut c = Canvas::new();
    c.draw_rect(unit_rect(), &red());
    let list = c.finish();
    let mut scene = Scene::new();
    encode(&list, &mut scene, Affine::translate(Offset::new(3.0, 4.0)));
    let transforms = &scene.encoding().transforms;
    assert_eq!(transforms.len(), 1);
    assert_eq!(transforms[0].matrix, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(transforms[0].translation, [3.0, 4.0]);
}
