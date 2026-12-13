# molt roadmap

Goal: a usable Rust port of Flutter's UI architecture. Widgets describe UI,
elements reconcile, render objects lay out and paint, a GPU backend draws.

This file is the source of truth for what is done and what is next. Update it
in the same commit that finishes or reshapes a milestone. ARCHITECTURE.md
holds the design contract.

Status key: [x] done, [~] in progress, [ ] not started.

## M0 Workspace
- [x] Cargo workspace, lint policy, rustfmt, clippy config
- [ ] CI workflow (fmt, clippy, tests on lavapipe)

## M1 Core (`molt_core`)
- [x] Offset, Size, Rect, Radius, RRect, EdgeInsets, Axis
- [x] BoxConstraints
- [x] Color
- [x] Tree<K, T> arena with typed keys
- [~] Affine
- [ ] Alignment, FractionalOffset, BorderRadius, text direction

## M2 Render tree and layout (`molt_render`)
- [~] RenderTree, RenderObject, LayoutCtx, LayoutError
- [~] Relayout boundaries, dirty list, flush_layout
- [~] RenderConstrainedBox, RenderPadding
- [ ] Parent data
- [ ] Intrinsic sizes and dry layout
- [ ] Baselines

## M3 Painting (`molt_paint`, `molt_vello`, `molt_harness`)
- [~] Display list, Canvas, Path, Paint
- [~] Headless renderer, PNG goldens
- [ ] DisplayList to vello::Scene
- [ ] Paint protocol in molt_render (PaintCtx, paint_child)
- [ ] Gradients, shadows, blend modes, images
- [ ] Repaint boundaries and a retained layer tree

## M4 Core render objects
- [ ] ColoredBox, DecoratedBox (BoxDecoration: color, border, radius, shadow, gradient)
- [ ] Align, Center, SizedBox, LimitedBox, AspectRatio, FractionallySizedBox
- [ ] Flex (Row, Column, Expanded, Flexible, Spacer)
- [ ] Stack and Positioned
- [ ] ClipRect, ClipRRect, Opacity, Transform
- [ ] Wrap
- [ ] Hit testing

## M5 Text (`molt_text`)
- [ ] Font loading, shaping and line breaking through parley
- [ ] RenderParagraph, TextStyle, TextSpan
- [ ] Glyph runs in the display list and the vello backend
- [ ] Bundled test font so goldens are stable

## M6 Widgets (`molt_widgets`)
- [ ] Widget, Element, BuildContext, element tree on Tree<ElementId, _>
- [ ] StatelessWidget, StatefulWidget and State, setState, build scheduling
- [ ] RenderObjectWidget family, reconciliation with keys
- [ ] InheritedWidget and dependency tracking
- [ ] GlobalKey, widget tests without a GPU
- [ ] Basic widget library mirroring M4 and M5

## M7 Runtime
- [ ] Scheduler: frame phases, frame callbacks, post-frame callbacks
- [ ] Animation: Ticker, AnimationController, curves, tweens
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
