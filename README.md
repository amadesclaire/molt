# molt

molt is a ground-up Rust port of Flutter's UI architecture: widgets describe
the UI, elements reconcile, render objects lay out and paint into a
backend-neutral display list, and vello draws it on the GPU.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the contract between crates and
[ROADMAP.md](ROADMAP.md) for what is done and what is next.

## Crates

| Crate | What it holds |
|---|---|
| `molt_core` | Geometry, `Color`, `BoxConstraints`, `Affine`, the `Tree<K, T>` arena |
| `molt_paint` | Display list: `Paint`, gradients, `Image`, `Path`, `Canvas`, `BoxDecoration` |
| `molt_render` | Render tree: layout, paint, hit testing, intrinsics, baselines, box render objects |
| `molt_text` | Text shaping and layout on parley, `Paragraph`, `RenderParagraph` |
| `molt_vello` | Plays a display list into a `vello::Scene` |
| `molt_animation` | Animation controllers, curves, tweens, physics simulations |
| `molt_widgets` | Widgets, elements, state, `BuildOwner`, headless `WidgetTester` |
| `molt_gestures` | Pointer events, gesture arena, recognizers (in progress) |
| `molt_shell` | App runner, headless renderer, winit window (in progress) |
| `molt_harness` | Headless wgpu renderer and PNG golden tests |

## Running the tests

```
cargo test --workspace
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
