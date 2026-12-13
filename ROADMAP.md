# molt roadmap

Goal: a usable Rust port of Flutter's UI architecture. Widgets describe UI,
elements reconcile, render objects lay out and paint, a GPU backend draws.

This file is the source of truth for what is done and what is next. Update it
in the same commit that finishes or reshapes a milestone. ARCHITECTURE.md
holds the design contract.

Status key: [x] done, [~] in progress, [ ] not started.

## M0 Workspace
- [x] Cargo workspace, lint policy, rustfmt, clippy config
- [x] CI workflow (fmt, clippy, tests on lavapipe)

## M1 Core (`molt_core`)
- [x] Offset, Size, Rect, Radius, RRect, EdgeInsets, Axis
- [x] BoxConstraints
- [x] Color
- [x] Tree<K, T> arena with typed keys
- [x] Affine
- [x] Alignment, BorderRadius, TextDirection, BoxFit, flex and stack enums

## M2 Render tree and layout (`molt_render`)
- [x] RenderTree, RenderObject, LayoutCtx, LayoutError
- [x] Relayout boundaries, dirty list, flush_layout
- [x] RenderConstrainedBox, RenderPadding, RenderColoredBox
- [x] Parent data
- [x] Intrinsic sizes and dry layout, services (protocol; padding, constrained box, proxies)
- [ ] Intrinsics and dry layout for flex, wrap, stack, align, sizing and effect objects
- [x] Baselines (protocol)
- [ ] Baseline alignment in flex

## M3 Painting (`molt_paint`, `molt_vello`, `molt_harness`)
- [x] Display list, Canvas, Path, Paint, BoxDecoration
- [x] Headless renderer, PNG goldens
- [x] DisplayList to vello::Scene
- [x] Paint protocol in molt_render (PaintCtx, paint_child)
- [ ] Gradients, real shadow blur, stroke cap and join, blend modes, images
- [x] Repaint boundaries with cached display lists

## M4 Core render objects
- [x] DecoratedBox (BoxDecoration: color, border, radius, shadow, gradient)
- [x] Align, Center, SizedBox, LimitedBox, AspectRatio, FractionallySizedBox
- [x] Flex (Row, Column, Expanded, Flexible, Spacer)
- [x] Stack and Positioned
- [x] ClipRect, ClipRRect, Opacity, Transform, FittedBox
- [x] Wrap
- [x] Hit testing

## M5 Text (`molt_text`)
- [x] Font loading, shaping and line breaking through parley
- [x] Paragraph, TextStyle, TextSpan
- [ ] RenderParagraph, Text and RichText widgets
- [ ] Ellipsis, multiple decorations per style
- [x] Glyph runs in the display list and the vello backend, with goldens
- [x] Bundled test font (Noto Sans) so goldens are stable

## M6 Widgets (`molt_widgets`)
- [~] Widget, Element, BuildContext, element tree on Tree<ElementId, _>
- [~] StatelessWidget, StatefulWidget and State, setState, build scheduling
- [~] RenderObjectWidget family, reconciliation with keys
- [~] InheritedWidget and dependency tracking
- [~] GlobalKey, widget tests without a GPU
- [ ] Basic widget library mirroring M4 and M5

## M7 Runtime
- [ ] Scheduler: frame phases, frame callbacks, post-frame callbacks
- [x] Animation values: AnimationController, curves, tweens, physics simulations (`molt_animation`)
- [ ] Tickers: per-frame State callbacks wired through the widget layer
- [ ] Pointer events, gesture arena, tap, drag, long press
- [ ] Focus and keyboard input
- [ ] Scrolling: viewport, slivers, scroll physics, ListView

## M8 Shell (`molt_shell`)
- [ ] winit window, surface presentation, event translation
- [ ] `run_app(widget)`, example apps
- [ ] Accessibility tree (accesskit)

## M9 Component library
- [ ] Theme, basic material-style widgets: Text, Button, Icon, Scaffold, AppBar,
      TextField, Checkbox, Switch, Slider, Dialog, navigation

## Working agreements
- Every milestone lands with unit tests. Visual features also land with goldens.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo fmt --all -- --check` pass before every commit.
- Goldens are rendered with lavapipe (`apt-get install -y mesa-vulkan-drivers`).
