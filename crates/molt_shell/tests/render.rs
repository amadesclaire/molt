//! Rendering through the headless target, on the GPU (lavapipe on CI).

#[allow(dead_code)]
#[path = "../examples/counter.rs"]
mod counter;
#[allow(dead_code)]
#[path = "../examples/gestures_demo.rs"]
mod gestures_demo;
#[allow(dead_code)]
#[path = "../examples/layout_gallery.rs"]
mod layout_gallery;

use molt_core::{Affine, Alignment, Color, Offset, Size};
use molt_harness::{GoldenOptions, compare_rgba};
use molt_shell::{AppConfig, AppEvent, HeadlessApp, PointerKind};
use molt_widgets::{Align, ColoredBox, SizedBox};

/// The RGBA8 pixel at `(x, y)`.
fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

#[test]
fn counter_first_frame_golden() {
    let mut app = HeadlessApp::new(counter::app(), counter::window_config().app_config(1.0)).unwrap();
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (400, 300));
    molt_harness::assert_golden!("counter_first_frame", rgba, width, height);
}

#[test]
fn counter_after_three_taps_golden() {
    let mut app = HeadlessApp::new(counter::app(), counter::window_config().app_config(1.0)).unwrap();
    let (first, _, _) = app.render_to_rgba().unwrap();
    let center = Offset::new(200.0, 150.0);
    for _ in 0..3 {
        let runner = app.runner_mut();
        runner.handle_event(AppEvent::PointerDown {
            pointer: 0,
            position: center,
            kind: PointerKind::Mouse,
        });
        runner.handle_event(AppEvent::PointerUp {
            pointer: 0,
            position: center,
            kind: PointerKind::Mouse,
        });
        runner.draw_frame().unwrap();
    }
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_ne!(first, rgba);
    molt_harness::assert_golden!("counter_three_taps", rgba, width, height);
}

#[test]
fn gestures_demo_first_frame_golden() {
    let mut app = HeadlessApp::new(
        gestures_demo::app(),
        gestures_demo::window_config().app_config(1.0),
    )
    .unwrap();
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (480, 320));
    molt_harness::assert_golden!("gestures_demo_first_frame", rgba, width, height);
}

#[test]
fn layout_gallery_first_frame_golden() {
    let mut app = HeadlessApp::new(
        layout_gallery::app(),
        layout_gallery::window_config().app_config(1.0),
    )
    .unwrap();
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (480, 360));
    molt_harness::assert_golden!("layout_gallery_first_frame", rgba, width, height);
}

#[test]
fn scale_factor_two_scales_the_pixels() {
    // A 10 x 10 logical red square in the top left of a 20 x 20 logical
    // white surface.
    let root =
        Align::new(Alignment::TOP_LEFT).child(SizedBox::new(10.0, 10.0).child(ColoredBox::new(Color::RED)));
    let config = AppConfig {
        logical_size: Size::new(20.0, 20.0),
        scale_factor: 1.0,
        background: Color::WHITE,
    };
    let mut app = HeadlessApp::new(root, config).unwrap();
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (20, 20));
    assert_eq!(pixel(&rgba, width, 9, 9), RED);
    assert_eq!(pixel(&rgba, width, 10, 9), WHITE);
    assert_eq!(pixel(&rgba, width, 9, 10), WHITE);

    app.runner_mut().handle_event(AppEvent::Resized {
        logical_size: Size::new(20.0, 20.0),
        scale_factor: 2.0,
    });
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (40, 40));
    for (x, y) in [(0, 0), (19, 0), (0, 19), (19, 19), (10, 10)] {
        assert_eq!(pixel(&rgba, width, x, y), RED, "({x}, {y}) is inside the square");
    }
    for (x, y) in [(20, 0), (0, 20), (20, 20), (20, 19), (19, 20), (39, 39)] {
        assert_eq!(
            pixel(&rgba, width, x, y),
            WHITE,
            "({x}, {y}) is outside the square"
        );
    }
}

#[test]
fn headless_rendering_matches_the_harness_renderer() {
    let config = AppConfig {
        background: Color::WHITE,
        ..layout_gallery::window_config().app_config(1.5)
    };
    let mut app = HeadlessApp::new(layout_gallery::app(), config).unwrap();
    let (ours, width, height) = app.render_to_rgba().unwrap();
    assert_eq!((width, height), (720, 540));

    let list = app.runner().display_list().unwrap();
    let mut scene = molt_harness::vello::Scene::new();
    molt_vello::encode(list, &mut scene, Affine::scale(1.5, 1.5));
    let theirs = molt_harness::render_scene_to_rgba(&scene, width, height);

    let options = GoldenOptions::default();
    let comparison = compare_rgba(&ours, &theirs, width, height, &options);
    assert!(
        comparison.passes(&options),
        "{} pixels differ, max channel delta {}",
        comparison.mismatched_pixels,
        comparison.max_channel_delta
    );
}
