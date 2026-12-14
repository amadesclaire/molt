use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use molt_core::{Offset, Radius};
use molt_paint::{Canvas, ColorStop, Glyph, PaintStyle};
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
            blend_mode: molt_paint::BlendMode::SrcOver,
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
            blend_mode: molt_paint::BlendMode::Multiply,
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

fn gradient(tile_mode: TileMode) -> Gradient {
    Gradient::linear(
        Offset::ZERO,
        Offset::new(10.0, 0.0),
        ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]),
        tile_mode,
    )
}

fn stop_offsets(g: &peniko::Gradient) -> Vec<f32> {
    g.stops.iter().map(|s| s.offset).collect()
}

#[test]
fn stroke_style_follows_paint() {
    let paint = Paint::stroke(Color::BLACK, 6.0)
        .with_stroke_cap(StrokeCap::Square)
        .with_stroke_join(StrokeJoin::Bevel)
        .with_stroke_miter_limit(9.0);
    let s = stroke_style(&paint, kurbo::Affine::IDENTITY);
    assert_eq!(s.width, 6.0);
    assert_eq!(s.join, Join::Bevel);
    assert_eq!(s.miter_limit, 9.0);
    assert_eq!((s.start_cap, s.end_cap), (Cap::Square, Cap::Square));
    // Flutter's defaults.
    let d = stroke_style(&Paint::stroke(Color::BLACK, 1.0), kurbo::Affine::IDENTITY);
    assert_eq!(
        (d.join, d.miter_limit, d.start_cap, d.end_cap),
        (Join::Miter, 4.0, Cap::Butt, Cap::Butt)
    );
    let round = Paint::stroke(Color::BLACK, 1.0)
        .with_stroke_cap(StrokeCap::Round)
        .with_stroke_join(StrokeJoin::Round);
    let r = stroke_style(&round, kurbo::Affine::IDENTITY);
    assert_eq!((r.join, r.start_cap), (Join::Round, Cap::Round));
}

#[test]
fn blend_modes_map_to_mix_or_compose() {
    assert_eq!(to_peniko_blend(BlendMode::SrcOver), peniko::BlendMode::default());
    assert_eq!(to_peniko_blend(BlendMode::Multiply), Mix::Multiply.into());
    assert_eq!(to_peniko_blend(BlendMode::Modulate), Mix::Multiply.into());
    assert_eq!(to_peniko_blend(BlendMode::Src), Compose::Copy.into());
    assert_eq!(to_peniko_blend(BlendMode::Dst), Compose::Dest.into());
    assert_eq!(to_peniko_blend(BlendMode::Plus), Compose::Plus.into());
    assert_eq!(to_peniko_blend(BlendMode::Xor), Compose::Xor.into());
    assert_eq!(to_peniko_blend(BlendMode::Luminosity), Mix::Luminosity.into());
    // Every mode is either a pure mix or a pure compose.
    for mode in BlendMode::ALL {
        let b = to_peniko_blend(mode);
        assert!(b.mix == Mix::Normal || b.compose == Compose::SrcOver, "{mode:?}");
    }
    let destructive: Vec<BlendMode> = BlendMode::ALL
        .into_iter()
        .filter(|m| to_peniko_blend(*m).is_destructive())
        .collect();
    assert_eq!(
        destructive,
        vec![
            BlendMode::Clear,
            BlendMode::Src,
            BlendMode::SrcIn,
            BlendMode::DstIn,
            BlendMode::SrcOut,
            BlendMode::DstATop
        ]
    );
}

#[test]
fn gradient_conversion() {
    let g = to_peniko_gradient(&gradient(TileMode::Clamp), 1.0).unwrap();
    assert_eq!(g.extend, Extend::Pad);
    assert_eq!(stop_offsets(&g), vec![0.0, 1.0]);
    assert_eq!(
        g.interpolation_alpha_space,
        InterpolationAlphaSpace::Unpremultiplied
    );
    assert!(matches!(g.kind, peniko::GradientKind::Linear(p) if p.end == Point::new(10.0, 0.0)));
    assert_eq!(
        to_peniko_gradient(&gradient(TileMode::Repeated), 1.0)
            .unwrap()
            .extend,
        Extend::Repeat
    );
    assert_eq!(
        to_peniko_gradient(&gradient(TileMode::Mirror), 1.0)
            .unwrap()
            .extend,
        Extend::Reflect
    );

    // Alpha scales every stop.
    let half = to_peniko_gradient(&gradient(TileMode::Clamp), 0.5).unwrap();
    assert!(
        half.stops
            .iter()
            .all(|s| (s.color.components[3] - 0.5).abs() < 1e-6)
    );

    // Decal without a clip area: transparent hard stops at both ends, and
    // the end colors continue to 0 and 1.
    let decal = Gradient::linear(
        Offset::ZERO,
        Offset::ZERO,
        ColorStop::from_colors(&[Color::RED, Color::BLUE], Some(&[0.25, 0.75])).unwrap(),
        TileMode::Decal,
    );
    let d = to_peniko_gradient(&decal, 1.0).unwrap();
    assert_eq!(d.extend, Extend::Pad);
    assert_eq!(stop_offsets(&d), vec![0.0, 0.0, 0.25, 0.75, DECAL_END, 1.0]);
    let alphas: Vec<f32> = d.stops.iter().map(|s| s.color.components[3]).collect();
    assert_eq!(alphas, vec![0.0, 1.0, 1.0, 1.0, 1.0, 0.0]);

    // Offsets are clamped and made non-decreasing.
    let messy = Gradient::linear(
        Offset::ZERO,
        Offset::new(1.0, 0.0),
        ColorStop::from_colors(&[Color::RED, Color::GREEN, Color::BLUE], Some(&[-1.0, 0.8, 0.4])).unwrap(),
        TileMode::Clamp,
    );
    assert_eq!(
        stop_offsets(&to_peniko_gradient(&messy, 1.0).unwrap()),
        vec![0.0, 0.8, 0.8]
    );

    // One stop is a flat color, none is nothing.
    let one = Gradient::radial(
        Offset::ZERO,
        1.0,
        ColorStop::evenly_spaced(&[Color::RED]),
        TileMode::Clamp,
    );
    assert_eq!(
        stop_offsets(&to_peniko_gradient(&one, 1.0).unwrap()),
        vec![0.0, 1.0]
    );
    let none = Gradient::radial(Offset::ZERO, 1.0, ColorStop::evenly_spaced(&[]), TileMode::Clamp);
    assert!(to_peniko_gradient(&none, 1.0).is_none());
}

#[test]
fn radial_and_sweep_geometry() {
    let stops = ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]);
    let focal = Gradient::radial(Offset::new(5.0, 5.0), 4.0, Arc::clone(&stops), TileMode::Clamp)
        .with_focal(Offset::new(4.0, 3.0), 1.0);
    let g = to_peniko_gradient(&focal, 1.0).unwrap();
    let peniko::GradientKind::Radial(p) = g.kind else {
        panic!("expected radial");
    };
    assert_eq!((p.start_center, p.start_radius), (Point::new(4.0, 3.0), 1.0));
    assert_eq!((p.end_center, p.end_radius), (Point::new(5.0, 5.0), 4.0));

    let sweep = Gradient::sweep(Offset::new(1.0, 2.0), 0.5, 2.5, stops, TileMode::Clamp);
    let g = to_peniko_gradient(&sweep, 1.0).unwrap();
    let peniko::GradientKind::Sweep(p) = g.kind else {
        panic!("expected sweep");
    };
    assert_eq!(
        (p.center, p.start_angle, p.end_angle),
        (Point::new(1.0, 2.0), 0.5, 2.5)
    );
}

#[test]
fn brush_transform_composes_base_and_gradient_transform() {
    let plain = Paint::fill(Color::RED);
    let source = paint_source(&plain, None).unwrap();
    assert!(matches!(source.brush, Brush::Solid(_)));
    assert_eq!(source.transform, None);
    assert!(source.clip.is_none());

    let g = gradient(TileMode::Clamp).with_transform(Affine::scale(2.0, 1.0));
    let shaded = Paint::fill(Color::BLACK).with_shader(g);
    let source = paint_source(&shaded, None).unwrap();
    assert!(matches!(source.brush, Brush::Gradient(_)));
    assert_eq!(source.transform, Some(kurbo::Affine::scale_non_uniform(2.0, 1.0)));
    let base = kurbo::Affine::translate((5.0, 0.0));
    let source = paint_source(&shaded, Some(base)).unwrap();
    assert_eq!(
        source.transform,
        Some(base * kurbo::Affine::scale_non_uniform(2.0, 1.0))
    );
    let unshifted = Paint::fill(Color::BLACK).with_shader(gradient(TileMode::Clamp));
    assert_eq!(
        paint_source(&unshifted, Some(base)).unwrap().transform,
        Some(base)
    );

    let empty = Paint::fill(Color::BLACK).with_shader(Gradient::linear(
        Offset::ZERO,
        Offset::new(1.0, 0.0),
        ColorStop::evenly_spaced(&[]),
        TileMode::Clamp,
    ));
    assert!(paint_source(&empty, None).is_none());
}

#[test]
fn decal_clips() {
    let stops = ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]);
    assert!(decal_clip(&gradient(TileMode::Clamp)).is_none());

    // Linear: the band between x = 0 and x = 10, very tall.
    let band = decal_clip(&gradient(TileMode::Decal)).unwrap().bounding_box();
    assert!(
        (band.x0, band.x1) == (0.0, 10.0) && band.y0 < -1e4 && band.y1 > 1e4,
        "{band:?}"
    );
    let flat = Gradient::linear(Offset::ZERO, Offset::ZERO, Arc::clone(&stops), TileMode::Decal);
    assert!(decal_clip(&flat).is_none());

    // Radial: the end circle, unless the focal circle pokes out of it.
    let radial = Gradient::radial(Offset::new(5.0, 5.0), 4.0, Arc::clone(&stops), TileMode::Decal);
    let circle = decal_clip(&radial).unwrap().bounding_box();
    assert!(
        (circle.x0 - 1.0).abs() < 1e-6 && (circle.x1 - 9.0).abs() < 1e-6,
        "{circle:?}"
    );
    assert!(decal_clip(&radial.clone().with_focal(Offset::new(6.0, 5.0), 1.0)).is_some());
    let poking = radial.with_focal(Offset::new(8.0, 5.0), 2.0);
    assert!(decal_clip(&poking).is_none());
    // Without a clip the ramp gets transparent ends; with one it just pads.
    assert_eq!(to_peniko_gradient(&poking, 1.0).unwrap().stops.len(), 4);
    let padded = to_peniko_gradient(&gradient(TileMode::Decal), 1.0).unwrap();
    assert_eq!((padded.extend, padded.stops.len()), (Extend::Pad, 2));

    // Sweep: a quarter-turn wedge from the center down and right.
    let sweep = Gradient::sweep(
        Offset::ZERO,
        0.0,
        std::f64::consts::FRAC_PI_2,
        stops,
        TileMode::Decal,
    );
    let wedge = decal_clip(&sweep).unwrap().bounding_box();
    assert!(
        wedge.x0.abs() < 1e-6 && wedge.y0.abs() < 1e-6 && wedge.x1 > 1e4 && wedge.y1 > 1e4,
        "{wedge:?}"
    );
}

#[test]
fn blur_stand_ins() {
    let oval = BlurShape::oval(kurbo::Rect::new(0.0, 0.0, 20.0, 10.0));
    assert_eq!(oval.radius, 5.0);
    let rrect = RRect::from_rect_and_corners(
        Rect::from_ltwh(0.0, 0.0, 40.0, 40.0),
        Radius::circular(4.0),
        Radius::circular(8.0),
        Radius::elliptical(4.0, 8.0),
        Radius::ZERO,
    );
    assert_eq!(BlurShape::rrect(rrect).radius, 4.5);
    // Never more than half the shorter side.
    let big = RRect::from_rect_and_radius(Rect::from_ltwh(0.0, 0.0, 10.0, 4.0), Radius::circular(30.0));
    assert_eq!(BlurShape::rrect(big).radius, 2.0);

    // A gradient blur uses the average stop color times the paint alpha.
    let shaded = Paint::fill(Color::BLACK.with_alpha(0.5)).with_shader(gradient(TileMode::Clamp));
    assert_eq!(blur_color(&shaded).components, [0.5, 0.0, 0.5, 0.5]);
    assert_eq!(
        blur_color(&Paint::fill(Color::RED)).components,
        [1.0, 0.0, 0.0, 1.0]
    );
}

#[test]
fn arc_paths() {
    use kurbo::ParamCurve;
    let rect = Rect::from_ltwh(0.0, 0.0, 20.0, 10.0);
    let pie = arc_path(rect, 0.0, std::f64::consts::FRAC_PI_2, true);
    let els = pie.elements();
    assert_eq!(els[0], kurbo::PathEl::MoveTo(Point::new(10.0, 5.0)));
    assert_eq!(els[1], kurbo::PathEl::LineTo(Point::new(20.0, 5.0)));
    assert_eq!(els.last(), Some(&kurbo::PathEl::ClosePath));
    // A quarter turn clockwise on screen ends at the bottom.
    let end = pie.segments().last().map(|seg| seg.end());
    assert!(end.is_some_and(|p| (p - Point::new(10.0, 5.0)).hypot() < 1e-9));

    let open = arc_path(rect, 0.0, std::f64::consts::FRAC_PI_2, false);
    assert_eq!(open.elements()[0], kurbo::PathEl::MoveTo(Point::new(20.0, 5.0)));
    assert!(!open.elements().contains(&kurbo::PathEl::ClosePath));
    let last = open.segments().last().map(|seg| seg.end());
    assert!(last.is_some_and(|p| (p - Point::new(10.0, 10.0)).hypot() < 1e-9));

    // A full turn without the center is the whole ellipse.
    let full = arc_path(rect, 1.0, 7.0, false);
    assert!((full.bounding_box().width() - 20.0).abs() < 1e-6);
    assert!(full.elements().contains(&kurbo::PathEl::ClosePath));
}

#[test]
fn image_quality_mapping() {
    assert_eq!(to_image_quality(FilterQuality::None), ImageQuality::Low);
    assert_eq!(to_image_quality(FilterQuality::Low), ImageQuality::Medium);
    assert_eq!(to_image_quality(FilterQuality::Medium), ImageQuality::Medium);
    assert_eq!(to_image_quality(FilterQuality::High), ImageQuality::High);
}

/// Number of draw objects with each tag in the scene's encoding.
fn count_tags(scene: &Scene, tag: DrawTag) -> usize {
    scene.encoding().draw_tags.iter().filter(|t| **t == tag).count()
}

#[test]
fn non_src_over_blend_wraps_the_draw_in_a_layer() {
    let mut c = Canvas::new();
    c.draw_rect(unit_rect(), &red());
    c.draw_rect(unit_rect(), &red().with_blend_mode(BlendMode::Multiply));
    c.draw_oval(unit_rect(), &red().with_blend_mode(BlendMode::Clear));
    c.draw_line(
        Offset::ZERO,
        Offset::new(5.0, 5.0),
        &red().with_blend_mode(BlendMode::Screen),
    );
    c.draw_path(
        &{
            let mut p = Path::new();
            p.add_oval(unit_rect());
            p
        },
        &Paint::stroke(Color::BLUE, 2.0).with_blend_mode(BlendMode::SrcIn),
    );
    c.draw_rect(
        unit_rect(),
        &red().with_mask_blur(2.0).with_blend_mode(BlendMode::Darken),
    );
    let scene = encode_balanced(&c.finish());
    assert_eq!(clip_tags(&scene), (5, 5));
}

#[test]
fn every_new_op_encodes_balanced() {
    let image = Image::new(2, 2, vec![255u8; 16]).unwrap();
    let mut path = Path::new();
    path.add_oval(unit_rect());
    let outer = RRect::from_rect_and_radius(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0), Radius::circular(4.0));
    let inner = RRect::from_rect_and_radius(Rect::from_ltwh(5.0, 5.0, 10.0, 10.0), Radius::circular(2.0));
    let shaded = Paint::fill(Color::BLACK).with_shader(gradient(TileMode::Decal));

    let mut c = Canvas::new();
    c.clip_rect(Rect::from_ltwh(0.0, 0.0, 100.0, 100.0));
    c.draw_paint(&shaded);
    c.draw_color(Color::RED, BlendMode::Multiply);
    c.draw_drrect(outer, inner, &red());
    c.draw_drrect(outer, inner, &Paint::stroke(Color::BLUE, 1.0));
    // Inner not inside outer: nothing.
    c.draw_drrect(inner, outer, &red());
    c.draw_arc(unit_rect(), 0.0, 1.0, true, &red());
    c.draw_arc(unit_rect(), 0.0, 1.0, false, &Paint::stroke(Color::BLUE, 1.0));
    c.draw_shadow(&path, Color::BLACK, 6.0, false);
    c.draw_shadow(&Path::new(), Color::BLACK, 6.0, false);
    c.draw_image(&image, Offset::new(1.0, 1.0), &Paint::new());
    c.draw_image_rect(
        &image,
        Rect::from_ltwh(0.0, 0.0, 1.0, 1.0),
        unit_rect(),
        &Paint::new().with_filter_quality(FilterQuality::High),
    );
    // A zero-sized source draws nothing.
    c.draw_image_rect(
        &image,
        Rect::from_ltwh(0.0, 0.0, 0.0, 1.0),
        unit_rect(),
        &Paint::new(),
    );
    c.draw_rect(unit_rect(), &shaded.clone().with_mask_blur(3.0));
    c.draw_oval(unit_rect(), &red().with_mask_blur(3.0));
    c.draw_rrect(outer, &red().with_mask_blur(3.0));
    c.draw_path(&path, &red().with_mask_blur(3.0).with_style(PaintStyle::Fill));
    c.save_layer_with_blend(None, 1.0, BlendMode::Screen);
    c.draw_rect(unit_rect(), &red());
    c.restore();
    let scene = encode_balanced(&c.finish());
    // One clip, the decal clip of the painted gradient, one blended
    // draw_color, one save layer. The blurred decal rect ignores its shader.
    assert_eq!(clip_tags(&scene), (4, 4));
    // One shadow of two layers (the empty path casts none), plus four
    // blurred fills.
    assert_eq!(count_tags(&scene, DrawTag::BLUR_RECT), 6);
    assert_eq!(count_tags(&scene, DrawTag::IMAGE), 2);
}

#[test]
fn images_are_cached_once_per_id() {
    let a = Image::new(1, 1, vec![1u8, 2, 3, 4]).unwrap();
    let b = Image::new(1, 1, vec![1u8, 2, 3, 4]).unwrap();
    let mut c = Canvas::new();
    c.draw_image(&a, Offset::ZERO, &Paint::new());
    c.draw_image(&a.clone(), Offset::new(2.0, 0.0), &Paint::new());
    c.draw_image(&b, Offset::new(4.0, 0.0), &Paint::new());
    let list = c.finish();
    let mut encoder = SceneEncoder::new();
    let mut scene = Scene::new();
    encoder.encode(&list, &mut scene, Affine::IDENTITY);
    encoder.encode(&list, &mut scene, Affine::IDENTITY);
    assert_eq!(encoder.cached_image_count(), 2);
    let blob_id = encoder.images.get(&a.id()).map(|d| d.data.id());
    encoder.encode(&list, &mut scene, Affine::IDENTITY);
    assert_eq!(encoder.images.get(&a.id()).map(|d| d.data.id()), blob_id);
    encoder.clear_image_cache();
    assert_eq!(encoder.cached_image_count(), 0);
}

#[test]
fn destructive_modes_become_non_destructive_passes() {
    let source = |paint: &Paint| paint_source(paint, None).unwrap();
    let blends = |paint: &Paint| -> Vec<Option<peniko::BlendMode>> {
        passes(paint, &source(paint)).iter().map(|p| p.blend).collect()
    };
    let p = |mode| Paint::fill(Color::RED.with_alpha(0.25)).with_blend_mode(mode);
    assert_eq!(blends(&p(BlendMode::SrcOver)), vec![None]);
    assert_eq!(blends(&p(BlendMode::Clear)), vec![Some(Compose::DestOut.into())]);
    assert_eq!(
        blends(&p(BlendMode::Src)),
        vec![Some(Compose::DestOut.into()), Some(Compose::Plus.into())]
    );
    // Src-in, src-out, dst-atop and modulate: the opaque source, then the
    // scale by its alpha, skipped when the color is opaque.
    let dst_out = Some(Compose::DestOut.into());
    assert_eq!(
        blends(&p(BlendMode::SrcIn)),
        vec![Some(Compose::SrcAtop.into()), dst_out]
    );
    assert_eq!(
        blends(&p(BlendMode::SrcOut)),
        vec![Some(Compose::Xor.into()), dst_out]
    );
    assert_eq!(
        blends(&p(BlendMode::DstATop)),
        vec![Some(Compose::DestOver.into()), dst_out]
    );
    let multiply_atop = Some(peniko::BlendMode::new(Mix::Multiply, Compose::SrcAtop));
    assert_eq!(blends(&p(BlendMode::Modulate)), vec![multiply_atop, dst_out]);
    let opaque = Paint::fill(Color::RED).with_blend_mode(BlendMode::Modulate);
    assert_eq!(blends(&opaque), vec![multiply_atop]);
    let modulate = passes(&p(BlendMode::Modulate), &source(&p(BlendMode::Modulate)));
    assert!(matches!(modulate[0].brush, Brush::Solid(c) if c.components[3] == 1.0));
    assert!(matches!(modulate[1].brush, Brush::Solid(c) if c.components[3] == 0.75));
    assert_eq!(blends(&p(BlendMode::Multiply)), vec![Some(Mix::Multiply.into())]);
    // No pass is destructive, so a bounding-box layer clip is safe.
    for mode in BlendMode::ALL {
        for pass in passes(&p(mode), &source(&p(mode))) {
            assert!(!pass.blend.is_some_and(|b| b.is_destructive()), "{mode:?}");
        }
    }
    // Clear erases with an opaque mask; dst-in with the inverted alpha.
    let clear = passes(&p(BlendMode::Clear), &source(&p(BlendMode::Clear)));
    assert!(matches!(clear[0].brush, Brush::Solid(c) if c.components[3] == 1.0));
    let dst_in = passes(&p(BlendMode::DstIn), &source(&p(BlendMode::DstIn)));
    assert!(matches!(dst_in[0].brush, Brush::Solid(c) if c.components[3] == 0.75));
    let shaded = Paint::fill(Color::BLACK)
        .with_shader(gradient(TileMode::Clamp))
        .with_blend_mode(BlendMode::DstIn);
    let Brush::Gradient(g) = &passes(&shaded, &source(&shaded))[0].brush else {
        panic!("expected a gradient");
    };
    assert!(g.stops.iter().all(|s| s.color.components[3] == 0.0));
}
