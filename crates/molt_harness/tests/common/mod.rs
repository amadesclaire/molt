//! Scenes shared by the integration tests.

use molt_harness::vello::Scene;
use molt_harness::vello::kurbo::{Affine, Rect};
use molt_harness::vello::peniko::{Color, Fill};

/// Width and height of the smoke-test image.
pub const SIZE: u32 = 200;

/// A solid red rectangle covering 50..150 on both axes.
pub fn red_rect_scene() -> Scene {
    let mut scene = Scene::new();
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgba8(255, 0, 0, 255),
        None,
        &Rect::new(50.0, 50.0, 150.0, 150.0),
    );
    scene
}

/// The RGBA value at `(x, y)` of a tightly packed image `width` pixels wide.
pub fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}
