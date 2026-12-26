use molt_core::{Alignment, BoxFit, Color, Rect, Size, TextDirection};

use super::*;
use crate::{BoxDecoration, BoxShape, DrawOp};
use molt_core::{Affine, BorderRadius, Offset};

fn image(width: u32, height: u32) -> Image {
    Image::new(width, height, vec![0u8; (width * height * 4) as usize]).unwrap()
}

fn ltrb(l: f64, t: f64, r: f64, b: f64) -> Rect {
    Rect::from_ltrb(l, t, r, b)
}

/// The paint `paint_image` uses with default options.
fn image_paint() -> Paint {
    let mut paint = Paint::fill(Color::BLACK);
    paint.filter_quality = FilterQuality::Medium;
    paint.anti_alias = false;
    paint
}

fn ops(rect: Rect, image: &Image, options: &ImagePaintOptions) -> Vec<DrawOp> {
    let mut canvas = Canvas::new();
    paint_image(&mut canvas, rect, image, options);
    canvas.finish().ops().to_vec()
}

/// The `(src, dst)` of every image draw in `ops`.
fn draws(ops: &[DrawOp]) -> Vec<(Rect, Rect)> {
    ops.iter()
        .filter_map(|op| match op {
            DrawOp::DrawImageRect { src, dst, .. } => Some((*src, *dst)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_fit_at_three_alignments() {
    // A 200x100 image in a 100x100 box. Expected rects worked out by hand
    // from Flutter's applyBoxFit and Alignment.inscribe.
    let img = image(200, 100);
    let boxed = ltrb(0.0, 0.0, 100.0, 100.0);
    let whole = ltrb(0.0, 0.0, 200.0, 100.0);
    let alignments = [Alignment::TOP_LEFT, Alignment::CENTER, Alignment::BOTTOM_RIGHT];
    // Contain-like: the whole image, 100x50, placed vertically.
    let contained = [
        (whole, ltrb(0.0, 0.0, 100.0, 50.0)),
        (whole, ltrb(0.0, 25.0, 100.0, 75.0)),
        (whole, ltrb(0.0, 50.0, 100.0, 100.0)),
    ];
    // Cover-like: a 100x100 crop, placed horizontally, filling the box.
    let covered = [
        (ltrb(0.0, 0.0, 100.0, 100.0), boxed),
        (ltrb(50.0, 0.0, 150.0, 100.0), boxed),
        (ltrb(100.0, 0.0, 200.0, 100.0), boxed),
    ];
    let filled = [(whole, boxed); 3];
    let table = [
        (BoxFit::Fill, filled),
        (BoxFit::Contain, contained),
        (BoxFit::Cover, covered),
        (BoxFit::FitWidth, contained),
        (BoxFit::FitHeight, covered),
        (BoxFit::None, covered),
        (BoxFit::ScaleDown, contained),
    ];
    for (fit, expected) in table {
        for (alignment, (src, dst)) in alignments.iter().zip(expected) {
            let options = ImagePaintOptions {
                fit: Some(fit),
                alignment: *alignment,
                ..ImagePaintOptions::new()
            };
            assert_eq!(
                ops(boxed, &img, &options),
                [DrawOp::DrawImageRect {
                    image: img.clone(),
                    src,
                    dst,
                    paint: image_paint(),
                }],
                "{fit:?} at {alignment:?}"
            );
        }
    }
}

#[test]
fn default_fit_is_scale_down_and_rect_offset_applies() {
    let img = image(20, 10);
    let rect = ltrb(5.0, 7.0, 105.0, 57.0);
    assert_eq!(
        draws(&ops(rect, &img, &ImagePaintOptions::new())),
        [(ltrb(0.0, 0.0, 20.0, 10.0), ltrb(45.0, 27.0, 65.0, 37.0))]
    );
    // Scale 2 halves the logical size.
    let options = ImagePaintOptions {
        scale: 2.0,
        ..ImagePaintOptions::new()
    };
    assert_eq!(
        draws(&ops(rect, &img, &options)),
        [(ltrb(0.0, 0.0, 20.0, 10.0), ltrb(50.0, 29.5, 60.0, 34.5))]
    );
}

#[test]
fn empty_rect_or_image_draws_nothing() {
    assert!(ops(Rect::ZERO, &image(2, 2), &ImagePaintOptions::new()).is_empty());
    assert!(
        ops(
            ltrb(0.0, 0.0, 10.0, 10.0),
            &image(0, 0),
            &ImagePaintOptions::new()
        )
        .is_empty()
    );
}

#[test]
fn repeat_tiles_cover_the_box_column_by_column() {
    // A 20x10 image centered in a 100x50 box sits at (40, 20).
    let img = image(20, 10);
    let rect = ltrb(0.0, 0.0, 100.0, 50.0);
    let options = ImagePaintOptions {
        repeat: ImageRepeat::Repeat,
        ..ImagePaintOptions::new()
    };
    let recorded = ops(rect, &img, &options);
    assert_eq!(recorded[0], DrawOp::Save);
    assert_eq!(recorded[1], DrawOp::ClipRect(rect));
    assert_eq!(recorded.last(), Some(&DrawOp::Restore));
    let tiles: Vec<Rect> = draws(&recorded).into_iter().map(|(_, dst)| dst).collect();
    // Columns at x = 0, 20, ..., 80, rows at y = 0, 10, ..., 40.
    assert_eq!(tiles.len(), 25);
    assert_eq!(recorded.len(), 28);
    let mut expected = Vec::new();
    for i in 0..5 {
        for j in 0..5 {
            let (x, y) = (f64::from(i) * 20.0, f64::from(j) * 10.0);
            expected.push(ltrb(x, y, x + 20.0, y + 10.0));
        }
    }
    assert_eq!(tiles, expected);

    let x_only = ImagePaintOptions {
        repeat: ImageRepeat::RepeatX,
        ..ImagePaintOptions::new()
    };
    let tiles: Vec<Rect> = draws(&ops(rect, &img, &x_only))
        .into_iter()
        .map(|(_, d)| d)
        .collect();
    assert_eq!(
        tiles,
        (0..5)
            .map(|i| {
                let x = f64::from(i) * 20.0;
                ltrb(x, 20.0, x + 20.0, 30.0)
            })
            .collect::<Vec<_>>()
    );
    let y_only = ImagePaintOptions {
        repeat: ImageRepeat::RepeatY,
        alignment: Alignment::TOP_LEFT,
        ..ImagePaintOptions::new()
    };
    let tiles: Vec<Rect> = draws(&ops(rect, &img, &y_only))
        .into_iter()
        .map(|(_, d)| d)
        .collect();
    assert_eq!(tiles.len(), 5);
    assert_eq!(tiles[0], ltrb(0.0, 0.0, 20.0, 10.0));
    assert_eq!(tiles[4], ltrb(0.0, 40.0, 20.0, 50.0));
}

#[test]
fn tile_rects_reach_partial_edges() {
    // A 30-wide tile at x = 35 in a 100-wide box: tiles start at -25.
    let tiles = image_tile_rects(
        ltrb(0.0, 0.0, 100.0, 10.0),
        ltrb(35.0, 0.0, 65.0, 10.0),
        ImageRepeat::RepeatX,
    );
    let lefts: Vec<f64> = tiles.iter().map(|r| r.left).collect();
    assert_eq!(lefts, [-25.0, 5.0, 35.0, 65.0, 95.0]);
    assert_eq!(
        image_tile_rects(
            ltrb(0.0, 0.0, 10.0, 10.0),
            ltrb(0.0, 0.0, 0.0, 0.0),
            ImageRepeat::Repeat
        ),
        [Rect::ZERO]
    );
}

#[test]
fn filling_destination_skips_repetition() {
    let img = image(10, 10);
    let rect = ltrb(0.0, 0.0, 30.0, 30.0);
    let options = ImagePaintOptions {
        fit: Some(BoxFit::Fill),
        repeat: ImageRepeat::Repeat,
        ..ImagePaintOptions::new()
    };
    assert_eq!(
        ops(rect, &img, &options),
        [DrawOp::DrawImageRect {
            image: img.clone(),
            src: ltrb(0.0, 0.0, 10.0, 10.0),
            dst: rect,
            paint: image_paint(),
        }]
    );
}

#[test]
fn nine_patch_keeps_corners_and_stretches_the_middle() {
    let img = image(30, 30);
    let rect = ltrb(0.0, 0.0, 100.0, 60.0);
    let options = ImagePaintOptions {
        center_slice: Some(ltrb(10.0, 10.0, 20.0, 20.0)),
        ..ImagePaintOptions::new()
    };
    let recorded = ops(rect, &img, &options);
    assert_eq!(recorded.first(), Some(&DrawOp::Save));
    assert_eq!(recorded.last(), Some(&DrawOp::Restore));
    let sx = [0.0, 10.0, 20.0, 30.0];
    let dx = [0.0, 10.0, 90.0, 100.0];
    let dy = [0.0, 10.0, 50.0, 60.0];
    let mut expected = Vec::new();
    for row in 0..3 {
        for col in 0..3 {
            expected.push((
                ltrb(sx[col], sx[row], sx[col + 1], sx[row + 1]),
                ltrb(dx[col], dy[row], dx[col + 1], dy[row + 1]),
            ));
        }
    }
    assert_eq!(draws(&recorded), expected);
    assert_eq!(recorded.len(), 11);
}

#[test]
fn nine_patch_shrinks_borders_that_do_not_fit() {
    // 10 wide is less than the 20 of fixed borders: each border gets 5 and
    // the middle column disappears.
    let pieces = nine_patch_rects(
        Size::new(30.0, 30.0),
        ltrb(10.0, 10.0, 20.0, 20.0),
        ltrb(0.0, 0.0, 10.0, 40.0),
        1.0,
    );
    assert_eq!(pieces.len(), 6);
    assert_eq!(pieces[0], (ltrb(0.0, 0.0, 10.0, 10.0), ltrb(0.0, 0.0, 5.0, 10.0)));
    assert_eq!(
        pieces[1],
        (ltrb(20.0, 0.0, 30.0, 10.0), ltrb(5.0, 0.0, 10.0, 10.0))
    );
    // At scale 2 the corners are half as large in logical pixels.
    let scaled = nine_patch_rects(
        Size::new(30.0, 30.0),
        ltrb(10.0, 10.0, 20.0, 20.0),
        ltrb(0.0, 0.0, 40.0, 40.0),
        2.0,
    );
    assert_eq!(scaled[0].1, ltrb(0.0, 0.0, 5.0, 5.0));
    assert_eq!(scaled[4].1, ltrb(5.0, 5.0, 35.0, 35.0));
}

#[test]
fn nine_patch_with_scale_maps_the_slice_to_image_pixels() {
    // A 60x60 image at scale 2 is 30x30 logical; the slice is logical.
    let img = image(60, 60);
    let options = ImagePaintOptions {
        center_slice: Some(ltrb(10.0, 10.0, 20.0, 20.0)),
        scale: 2.0,
        ..ImagePaintOptions::new()
    };
    let pieces = draws(&ops(ltrb(0.0, 0.0, 100.0, 60.0), &img, &options));
    assert_eq!(pieces.len(), 9);
    assert_eq!(
        pieces[0],
        (ltrb(0.0, 0.0, 20.0, 20.0), ltrb(0.0, 0.0, 10.0, 10.0))
    );
    assert_eq!(
        pieces[4],
        (ltrb(20.0, 20.0, 40.0, 40.0), ltrb(10.0, 10.0, 90.0, 50.0))
    );
    assert_eq!(
        pieces[8],
        (ltrb(40.0, 40.0, 60.0, 60.0), ltrb(90.0, 50.0, 100.0, 60.0))
    );
}

#[test]
fn flip_mirrors_about_the_box_center_and_negates_alignment() {
    let img = image(50, 50);
    let rect = ltrb(0.0, 0.0, 100.0, 100.0);
    let options = ImagePaintOptions {
        alignment: Alignment::TOP_LEFT,
        flip_horizontally: true,
        ..ImagePaintOptions::new()
    };
    assert_eq!(
        ops(rect, &img, &options),
        [
            DrawOp::Save,
            DrawOp::Transform(Affine::translate(Offset::new(50.0, 0.0))),
            DrawOp::Transform(Affine::scale(-1.0, 1.0)),
            DrawOp::Transform(Affine::translate(Offset::new(-50.0, 0.0))),
            DrawOp::DrawImageRect {
                image: img.clone(),
                src: ltrb(0.0, 0.0, 50.0, 50.0),
                // On the right before mirroring, so on the left after.
                dst: ltrb(50.0, 0.0, 100.0, 50.0),
                paint: image_paint(),
            },
            DrawOp::Restore,
        ]
    );
}

#[test]
fn opacity_quality_and_blend_go_on_the_paint() {
    let img = image(10, 10);
    let options = ImagePaintOptions {
        opacity: 0.25,
        filter_quality: FilterQuality::High,
        blend_mode: BlendMode::Multiply,
        anti_alias: true,
        ..ImagePaintOptions::new()
    };
    let recorded = ops(ltrb(0.0, 0.0, 10.0, 10.0), &img, &options);
    let DrawOp::DrawImageRect { paint, .. } = &recorded[0] else {
        panic!("expected an image draw");
    };
    assert_eq!(paint.color, Color::BLACK.with_alpha(0.25));
    assert_eq!(paint.filter_quality, FilterQuality::High);
    assert_eq!(paint.blend_mode, BlendMode::Multiply);
    assert!(paint.anti_alias);
    // Out-of-range opacity is clamped.
    let loud = ImagePaintOptions {
        opacity: 3.0,
        ..ImagePaintOptions::new()
    };
    let DrawOp::DrawImageRect { paint, .. } = &ops(ltrb(0.0, 0.0, 10.0, 10.0), &img, &loud)[0] else {
        panic!("expected an image draw");
    };
    assert_eq!(paint.color.a, 1.0);
}

#[test]
fn color_filter_draws_into_a_layer() {
    let img = image(10, 10);
    let rect = ltrb(0.0, 0.0, 30.0, 10.0);
    let tint = ColorFilter::mode(Color::RED, BlendMode::SrcIn);
    let options = ImagePaintOptions {
        color_filter: Some(tint),
        opacity: 0.5,
        ..ImagePaintOptions::new()
    };
    assert_eq!(
        ops(rect, &img, &options),
        [
            DrawOp::SaveLayer {
                bounds: Some(ltrb(10.0, 0.0, 20.0, 10.0)),
                opacity: 0.5,
                blend_mode: BlendMode::SrcOver,
            },
            DrawOp::DrawImageRect {
                image: img.clone(),
                src: ltrb(0.0, 0.0, 10.0, 10.0),
                dst: ltrb(10.0, 0.0, 20.0, 10.0),
                paint: image_paint(),
            },
            DrawOp::DrawRect {
                rect: ltrb(10.0, 0.0, 20.0, 10.0),
                paint: Paint::fill(Color::RED).with_blend_mode(BlendMode::SrcIn),
            },
            DrawOp::Restore,
        ]
    );
    // With repetition the filter covers the tiles inside the clip.
    let repeated = ImagePaintOptions {
        repeat: ImageRepeat::RepeatX,
        alignment: Alignment::new(-0.5, 0.0),
        ..options
    };
    let recorded = ops(rect, &img, &repeated);
    let rects: Vec<&DrawOp> = recorded
        .iter()
        .filter(|op| matches!(op, DrawOp::DrawRect { .. }))
        .collect();
    assert_eq!(
        rects,
        [&DrawOp::DrawRect {
            rect,
            paint: Paint::fill(Color::RED).with_blend_mode(BlendMode::SrcIn),
        }]
    );
}

#[test]
fn decoration_image_paints_between_background_and_border_clipped_to_shape() {
    let img = image(10, 10);
    let rect = ltrb(0.0, 0.0, 40.0, 40.0);
    let deco = BoxDecoration::new()
        .with_color(Color::WHITE)
        .with_image(DecorationImage::new(img.clone()).with_fit(BoxFit::Fill))
        .with_border(crate::Border::all(crate::BorderSide::new(Color::BLACK, 2.0)));
    let mut canvas = Canvas::new();
    deco.paint(&mut canvas, rect);
    let recorded = canvas.finish().ops().to_vec();
    assert_eq!(recorded.len(), 3, "{recorded:?}");
    assert!(matches!(recorded[0], DrawOp::DrawRect { .. }));
    assert_eq!(draws(&recorded), [(ltrb(0.0, 0.0, 10.0, 10.0), rect)]);
    assert!(matches!(recorded[2], DrawOp::DrawRect { .. }), "border");

    // Rounded corners and circles clip the image.
    for deco in [
        BoxDecoration::new().with_border_radius(BorderRadius::circular(8.0)),
        BoxDecoration::new().with_shape(BoxShape::Circle),
    ] {
        let deco = deco.with_image(DecorationImage::new(img.clone()));
        let mut canvas = Canvas::new();
        deco.paint(&mut canvas, rect);
        let recorded = canvas.finish().ops().to_vec();
        assert_eq!(recorded[0], DrawOp::Save);
        assert_eq!(recorded[1], DrawOp::ClipPath(deco.clip_path(rect)));
        assert!(matches!(recorded[2], DrawOp::DrawImageRect { .. }));
        assert_eq!(recorded[3], DrawOp::Restore);
    }
}

#[test]
fn match_text_direction_flips_in_rtl_only() {
    let mut image_deco = DecorationImage::new(image(10, 10));
    image_deco.match_text_direction = true;
    let deco = BoxDecoration::new().with_image(image_deco);
    let rect = ltrb(0.0, 0.0, 20.0, 20.0);
    let flipped = |direction| {
        let mut canvas = Canvas::new();
        deco.paint_with_direction(&mut canvas, rect, direction);
        canvas
            .finish()
            .ops()
            .iter()
            .any(|op| matches!(op, DrawOp::Transform(_)))
    };
    assert!(flipped(Some(TextDirection::Rtl)));
    assert!(!flipped(Some(TextDirection::Ltr)));
    assert!(!flipped(None));
}

#[test]
fn decoration_lerp_switches_images_halfway() {
    let a = BoxDecoration::new().with_image(DecorationImage::new(image(1, 1)));
    let b = BoxDecoration::new();
    assert_eq!(
        BoxDecoration::lerp(Some(&a), Some(&b), 0.4).unwrap().image,
        a.image
    );
    assert_eq!(BoxDecoration::lerp(Some(&a), Some(&b), 0.6).unwrap().image, None);
    assert_eq!(a.scale(0.5).image, a.image);
}
