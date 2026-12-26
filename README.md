# molt

molt is a ground-up Rust port of Flutter's UI architecture: widgets describe
the UI, elements reconcile, render objects lay out and paint into a
backend-neutral display list, and vello draws it on the GPU.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the contract between crates and
[ROADMAP.md](ROADMAP.md) for what is done and what is next.

## Status

What works: the full widget, element and render pipeline with incremental
layout and retained painting; box and sliver layout; text shaping, rich
text and an editing model with `EditableText`; a frame callback scheduler
(`SchedulerPhase`, transient, persistent and post-frame callbacks); implicit
and explicit animations; gestures, mouse regions, focus, keyboard shortcuts;
scrolling with Flutter's physics, lazy lists, grids, `AnimatedList`,
`ReorderableListView`, `Dismissible`, `Draggable`/`DragTarget`,
`InteractiveViewer` and `Table`; overlays, Navigator 1.0 and `Hero`
transitions; a semantics tree exposed to screen readers through AccessKit;
image decoding, caching, worker-thread loading and the `Image` widget; a
Material 3 component library (theme, `Material`/`InkWell` ink features,
`MaterialApp` navigation, scaffold/drawers/bars, buttons, selection
controls, text fields and forms, dropdowns/autocomplete, tabs, dialogs,
menus, tooltips, snack bars, bottom sheets, and date/time pickers); and a
desktop shell wired to `molt_widgets`'s clipboard, text input and
`MediaQuery` view wrapper. Everything below the window is tested headless,
much of it against PNG goldens.

What is rough: the desktop shell has only been run on Linux under a virtual
display; Windows, macOS and Wayland compile but have not been run, and only
one window per app is supported. There is no mobile or web target.
Navigator 2.0 (`Router`/`pages`), `NestedScrollView`, platform channels,
devtools and hot reload are not built yet, and `molt_material` uses a small
set of original vector icons rather than the Material Icons font. APIs
change freely; nothing is published on crates.io.

## Crates

| Crate | What it holds |
|---|---|
| `molt_core` | Geometry, `Color`, `BoxConstraints`, `Affine`, scroll directions, the `Tree<K, T>` arena |
| `molt_paint` | Display list: `Paint`, gradients, `Image` and `paint_image`, `Path`, `Canvas`, `BoxDecoration` |
| `molt_semantics` | Accessibility data model: tree builder, compiler, `SemanticsOwner`, diffed updates |
| `molt_animation` | Animation controllers, curves, tweens, physics simulations |
| `molt_gestures` | Pointer events, gesture arena, recognizers, `GestureSystem` |
| `molt_scroll` | Scroll physics, scroll simulations, `ScrollPosition` |
| `molt_image` | Image decoding (PNG, JPEG, GIF, WebP, BMP), resizing, `ImageCache` |
| `molt_render` | Render tree: box and sliver layout, paint, hit testing, intrinsics, baselines, semantics, built-in render objects |
| `molt_text` | Text shaping and layout on parley, `Paragraph`, `RenderParagraph`, editing model, `RenderEditable` |
| `molt_vello` | Plays a display list into a `vello::Scene` |
| `molt_widgets` | Widgets, elements, state, `BuildOwner`, frame scheduler, input, focus, scrolling, `Image`, `Hero`, `ReorderableListView`, overlays, navigation, text editing, headless `WidgetTester` |
| `molt_material` | Material 3 theme, surfaces/ink, navigation, inputs, forms, overlays, tabs, date/time pickers and core components |
| `molt_shell` | App runner, headless renderer, winit window, AccessKit bridge, clipboard, IME, system fonts, `MediaQuery` view wrapper |
| `molt_harness` | Headless wgpu renderer and PNG golden tests |

## Hello world

A counter in a window. `run_app` comes from `molt_shell`; the rest is
`molt_widgets`, `molt_text` and `molt_core`.

```rust
use molt_core::{Color, Size};
use molt_shell::{ShellError, WindowConfig, run_app};
use molt_text::TextStyle;
use molt_widgets::{BuildCx, Center, GestureDetector, IntoWidget, State, StatefulWidget, Text, Widget};

struct Counter;
struct CounterState { count: u32 }

impl StatefulWidget for Counter {
    type State = CounterState;
    fn create_state(&self) -> CounterState { CounterState { count: 0 } }
}

impl State<Counter> for CounterState {
    fn build(&mut self, _widget: &Counter, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        let label = Text::new(format!("Tapped {} times", self.count))
            .style(TextStyle::new().with_color(Color::BLACK).with_font_size(24.0));
        let button = GestureDetector::new()
            .on_tap(move |ecx| { handle.set_state(ecx, |s| s.count += 1); })
            .child(label);
        Center::new().child(button).into_widget()
    }
}

fn main() -> Result<(), ShellError> {
    run_app(Counter, WindowConfig::new("hello", Size::new(320.0, 240.0)))
}
```

State changes go through a copyable `StateHandle` rather than a shared
mutable cell; see ARCHITECTURE.md for why. Use `run_or_screenshot` instead
of `run_app` to get the `--screenshot` flag below.

## Examples

```
cargo run -p molt_shell --example counter
cargo run -p molt_shell --example layout_gallery
cargo run -p molt_shell --example gestures_demo
cargo run -p molt_shell --example text_field_demo
cargo run -p molt_material --example material_gallery
cargo run -p molt_material --example material_inputs
```

Each example also takes `--screenshot <path>` (or the `MOLT_SCREENSHOT`
environment variable) and writes its first frame to a PNG instead of opening
a window. That needs no display, only a GPU adapter (lavapipe will do):

```
cargo run -p molt_shell --example counter -- --screenshot counter.png
```

## Running the tests

```
RUSTFLAGS="-D warnings" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Golden tests render on the GPU through wgpu. On a machine without a GPU they
need a software Vulkan driver, Mesa's lavapipe:

```
sudo apt-get install -y mesa-vulkan-drivers libvulkan1
```

A missing adapter fails the tests; they are not skipped. Goldens are
generated on lavapipe, so render them on lavapipe too to get matching pixels.

To rewrite goldens after an intended visual change:

```
UPDATE_GOLDENS=1 cargo test --workspace
```

On a mismatch, `{name}.actual.png` and `{name}.diff.png` are written beside
the golden.

## License

molt is licensed under either of the MIT license or the Apache License 2.0,
at your option (`license = "MIT OR Apache-2.0"` in `Cargo.toml`). Parts of
the code are translated from Flutter, which is under a BSD license, and the
bundled test fonts are under the SIL Open Font License 1.1. See
[NOTICE.md](NOTICE.md) for the third-party notices.
