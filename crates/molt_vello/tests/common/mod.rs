//! Shared helpers for the GPU tests.

use molt_core::Affine;
use molt_harness::render_scene_to_rgba;
use molt_paint::{Canvas, DisplayList};
use vello::Scene;

/// Width and height of every test image.
pub const SIZE: u32 = 200;

/// Renders `list` on a white background at `SIZE` x `SIZE`.
pub fn render(list: &DisplayList) -> Vec<u8> {
    let mut scene = Scene::new();
    molt_vello::encode(list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, SIZE, SIZE)
}

/// Records with `draw` and renders the result.
pub fn render_with(draw: impl FnOnce(&mut Canvas)) -> Vec<u8> {
    let mut canvas = Canvas::new();
    draw(&mut canvas);
    render(&canvas.finish())
}

/// The RGBA value of the pixel at `(x, y)`.
// Each test binary compiles this module, and the golden tests do not read pixels.
#[allow(dead_code)]
pub fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}
