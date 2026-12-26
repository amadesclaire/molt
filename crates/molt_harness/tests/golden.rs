//! Golden test of the red rectangle scene, plus adapter and determinism checks.

mod common;

use common::{SIZE, pixel, red_rect_scene};
use molt_harness::{GpuContext, assert_golden, render_scene_to_rgba};

#[test]
fn red_rect_matches_golden() {
    let rgba = render_scene_to_rgba(&red_rect_scene(), SIZE, SIZE);
    assert_golden!("smoke/red_rect", rgba, SIZE, SIZE);
}

#[test]
fn adapter_info_and_determinism() {
    let start = std::time::Instant::now();
    let mut context = GpuContext::new().expect("no GPU context");
    let created = start.elapsed();
    let info = context.adapter_info();
    println!(
        "adapter: {} ({:?}, {:?}, driver {} {}), software: {}",
        info.name,
        info.backend,
        info.device_type,
        info.driver,
        info.driver_info,
        context.is_software()
    );

    let scene = red_rect_scene();
    let white = molt_harness::vello::peniko::Color::WHITE;
    let render_start = std::time::Instant::now();
    let first = context.render_scene_to_rgba(&scene, SIZE, SIZE, white).unwrap();
    println!(
        "context creation {created:?}, first render {:?}",
        render_start.elapsed()
    );
    let second = context.render_scene_to_rgba(&scene, SIZE, SIZE, white).unwrap();
    assert_eq!(
        differing_bytes(&first, &second),
        0,
        "two renders of the same scene differ"
    );
    // The shared context must agree with a separate one.
    let shared = render_scene_to_rgba(&scene, SIZE, SIZE);
    assert_eq!(
        differing_bytes(&first, &shared),
        0,
        "shared context render differs"
    );
}

/// Number of differing bytes, so a failure does not print two whole images.
fn differing_bytes(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).filter(|(x, y)| x != y).count()
}

#[test]
fn zero_size_is_rejected() {
    let mut context = GpuContext::new().expect("no GPU context");
    let white = molt_harness::vello::peniko::Color::WHITE;
    let scene = red_rect_scene();
    assert!(context.render_scene_to_rgba(&scene, 0, 10, white).is_err());
    assert!(context.render_scene_to_rgba(&scene, 10, 0, white).is_err());
}

#[test]
fn odd_width_strips_row_padding() {
    // 13 * 4 = 52 bytes per row, padded to 256 on the GPU side.
    let rgba = render_scene_to_rgba(&red_rect_scene(), 13, 7);
    assert_eq!(rgba.len(), 13 * 7 * 4);
    for y in 0..7 {
        for x in 0..13 {
            assert_eq!(pixel(&rgba, 13, x, y), [255, 255, 255, 255], "({x}, {y})");
        }
    }
}
