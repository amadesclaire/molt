//! Exact-pixel checks of the most important playback semantics.

mod common;

use common::{pixel, render_with};
use molt_core::{Color, Offset, Rect};
use molt_paint::{Paint, Path, PathFillType};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

#[test]
fn fill_color_at_known_pixel() {
    let rgba = render_with(|c| {
        c.draw_rect(Rect::from_ltwh(40.0, 40.0, 50.0, 50.0), &Paint::fill(Color::RED));
    });
    assert_eq!(pixel(&rgba, 60, 60), RED);
    assert_eq!(pixel(&rgba, 40, 40), RED);
    assert_eq!(pixel(&rgba, 39, 60), WHITE);
    assert_eq!(pixel(&rgba, 90, 60), WHITE);
}

#[test]
fn clip_excludes_pixel() {
    let rgba = render_with(|c| {
        c.save();
        c.clip_rect(Rect::from_ltwh(0.0, 0.0, 100.0, 200.0));
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(Color::RED));
        c.restore();
    });
    assert_eq!(pixel(&rgba, 99, 50), RED);
    assert_eq!(pixel(&rgba, 100, 50), WHITE);
    assert_eq!(pixel(&rgba, 150, 50), WHITE);
}

#[test]
fn clip_ends_at_restore() {
    let rgba = render_with(|c| {
        c.save();
        c.clip_rect(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0));
        c.restore();
        c.draw_rect(
            Rect::from_ltwh(100.0, 100.0, 20.0, 20.0),
            &Paint::fill(Color::BLUE),
        );
    });
    assert_eq!(pixel(&rgba, 110, 110), BLUE);
}

#[test]
fn restore_drops_the_transform() {
    let rgba = render_with(|c| {
        c.save();
        c.translate(100.0, 100.0);
        c.restore();
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0), &Paint::fill(Color::RED));
    });
    assert_eq!(pixel(&rgba, 10, 10), RED);
    assert_eq!(pixel(&rgba, 110, 110), WHITE);
}

#[test]
fn group_opacity_overlap_matches_non_overlap() {
    let rgba = render_with(|c| {
        c.save_layer(None, 0.5);
        c.draw_rect(
            Rect::from_ltwh(20.0, 20.0, 100.0, 100.0),
            &Paint::fill(Color::RED),
        );
        c.draw_rect(
            Rect::from_ltwh(60.0, 60.0, 100.0, 100.0),
            &Paint::fill(Color::RED),
        );
        c.restore();
    });
    let alone = pixel(&rgba, 30, 30);
    let overlap = pixel(&rgba, 90, 90);
    assert_eq!(alone, overlap);
    // Half red over white, give or take sRGB rounding.
    assert_eq!(alone[0], 255);
    assert!((126..=129).contains(&alone[1]), "{alone:?}");
    assert_eq!(alone[1], alone[2]);
}

#[test]
fn hairline_covers_one_pixel() {
    let rgba = render_with(|c| {
        c.scale(4.0, 4.0);
        // A horizontal hairline centered on device row 40.5, so it fills row 40 exactly.
        c.draw_line(
            Offset::new(5.0, 10.125),
            Offset::new(40.0, 10.125),
            &Paint::stroke(Color::BLACK, 0.0),
        );
    });
    assert_eq!(pixel(&rgba, 80, 40), [0, 0, 0, 255]);
    assert_eq!(pixel(&rgba, 80, 39), WHITE);
    assert_eq!(pixel(&rgba, 80, 41), WHITE);
}

/// Two clockwise squares, one inside the other.
fn nested_squares(fill_type: PathFillType) -> Path {
    let mut path = Path::new();
    path.add_rect(Rect::from_ltwh(20.0, 20.0, 160.0, 160.0));
    path.add_rect(Rect::from_ltwh(60.0, 60.0, 80.0, 80.0));
    path.with_fill_type(fill_type)
}

#[test]
fn path_fill_type_decides_the_hole() {
    for (fill_type, center) in [(PathFillType::NonZero, RED), (PathFillType::EvenOdd, WHITE)] {
        let path = nested_squares(fill_type);
        // The renderer and Path::contains agree.
        assert_eq!(path.contains(Offset::new(100.0, 100.0)), center == RED);
        let rgba = render_with(|c| c.draw_path(&path, &Paint::fill(Color::RED)));
        assert_eq!(pixel(&rgba, 100, 100), center, "{fill_type:?}");
        assert_eq!(pixel(&rgba, 40, 100), RED, "{fill_type:?}");
        assert_eq!(pixel(&rgba, 10, 100), WHITE, "{fill_type:?}");

        let clipped = render_with(|c| {
            c.save();
            c.clip_path(&path);
            c.draw_rect(Rect::from_ltwh(0.0, 0.0, 200.0, 200.0), &Paint::fill(Color::RED));
            c.restore();
        });
        assert_eq!(pixel(&clipped, 100, 100), center, "clip {fill_type:?}");
        assert_eq!(pixel(&clipped, 40, 100), RED, "clip {fill_type:?}");
        assert_eq!(pixel(&clipped, 10, 100), WHITE, "clip {fill_type:?}");
    }
}
