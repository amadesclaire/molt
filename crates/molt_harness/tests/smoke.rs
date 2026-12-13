//! Renders a red rectangle on lavapipe and checks exact pixel values.

mod common;

use common::{SIZE, pixel, red_rect_scene};
use molt_harness::render_scene_to_rgba;

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

#[test]
fn red_rect_exact_pixels() {
    let rgba = render_scene_to_rgba(&red_rect_scene(), SIZE, SIZE);
    assert_eq!(rgba.len(), (SIZE * SIZE * 4) as usize);

    assert_eq!(pixel(&rgba, SIZE, 100, 100), RED, "center");
    let last = SIZE - 1;
    for (x, y) in [(0, 0), (last, 0), (0, last), (last, last)] {
        assert_eq!(pixel(&rgba, SIZE, x, y), WHITE, "corner ({x}, {y})");
    }
    assert_eq!(pixel(&rgba, SIZE, 51, 51), RED, "just inside");
    assert_eq!(pixel(&rgba, SIZE, 48, 48), WHITE, "just outside");
}
