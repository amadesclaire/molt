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
- [x] Intrinsic sizes and dry layout, services
- [x] Intrinsics and dry layout for every built-in render object
- [x] Baselines for every built-in render object
- [x] Baseline alignment in flex (no dry baseline yet, see known gaps)

## M3 Painting (`molt_paint`, `molt_vello`, `molt_harness`)
- [x] Display list, Canvas, Path, Paint, BoxDecoration
- [x] Headless renderer, PNG goldens
- [x] DisplayList to vello::Scene
- [x] Paint protocol in molt_render (PaintCtx, paint_child)
- [x] Paint v2: gradients, mask blur and real shadow blur, blend modes,
      stroke cap, join and miter limit, images, drawPaint, DRRect, arcs, drawShadow
- [x] Repaint boundaries with cached display lists

## M4 Core render objects
- [x] DecoratedBox (BoxDecoration: color, border, radius, shadow, gradient)
- [x] Align, Center, SizedBox, LimitedBox, AspectRatio, FractionallySizedBox
- [x] Flex (Row, Column, Expanded, Flexible, Spacer)
- [x] Stack, IndexedStack and Positioned
- [x] ClipRect, ClipRRect, ClipOval, ClipPath, Opacity, Transform, RotatedBox, FittedBox
- [x] Wrap
- [x] Overflow boxes, Offstage, IntrinsicWidth and IntrinsicHeight
- [x] IgnorePointer, AbsorbPointer
- [x] Hit testing

## M5 Text (`molt_text`)
- [x] Font loading, shaping and line breaking through parley
- [x] Paragraph, TextStyle, TextSpan
- [x] RenderParagraph, with intrinsics and baselines
- [x] Ellipsis, combined decorations, decoration styles, background color
- [x] Glyph runs in the display list and the vello backend, with goldens
- [x] Bundled test font (Noto Sans) so goldens are stable
- [~] Text and RichText widgets, DefaultTextStyle

## M6 Widgets (`molt_widgets`)
- [x] Widget, Element, BuildContext, element tree on Tree<ElementId, _>
- [x] StatelessWidget, StatefulWidget and State, setState, build scheduling
- [x] RenderObjectWidget family with RenderMut and UpdateKind, ParentDataWidget,
      reconciliation with keys
- [x] InheritedWidget and dependency tracking
- [x] GlobalKey, widget tests without a GPU
- [x] Basic widget library mirroring M4
- [~] Widgets for M5 (text) and M7 (animation)

## M7 Runtime
- [ ] Scheduler: frame callbacks, post-frame callbacks
- [x] Animation values: AnimationController, curves, tweens, physics simulations (`molt_animation`)
- [~] Tickers: `State::on_tick`, `BuildOwner::begin_frame`, `has_active_tickers`
      (design decided, see ARCHITECTURE.md)
- [~] Pointer events, gesture arena, tap, drag, long press, scale (`molt_gestures`,
      not wired into widgets yet)
- [~] Slivers and scrolling render objects: SliverConstraints, SliverGeometry,
      RenderViewport, lazy children through SliverChildRequests (design decided)
- [ ] Scrolling widgets and scroll physics, ListView
- [ ] Focus and keyboard input

## M8 Shell (`molt_shell`)
- [~] winit window, surface presentation, event translation
- [~] `run_app(widget)`, headless app and screenshots, example apps
- [ ] Accessibility tree and semantics (accesskit)

## M9 Component library
- [ ] Theme and basic material-style widgets: Button, Icon, Scaffold, AppBar,
      Checkbox, Switch, Slider, Dialog
- [ ] TextField and text editing
- [ ] Navigation

## Known gaps
Found in code comments. Each is documented where it lives.
- No dry baseline (Flutter's `getDryBaseline`): flex intrinsics and dry layout
  treat baseline alignment as start alignment (`molt_render` flex).
- `RenderClipPath` hit testing uses the path's bounding box; there is no
  point-in-path test yet.
- `TextOverflow::Fade` clips like `Clip`; it needs a shader mask the render
  tree cannot apply yet.
- `DrawGlyphRun` uses only the paint's color (no shader, blend or blur on text).
- `draw_shadow` is two blurred rectangles of the path's bounding box; the light
  does not move and the occluder flag is ignored.
- vello backend: blur of shapes other than rects, circular rounded rects and
  circles uses the average radius or the bounding box; `Modulate` maps to
  `Multiply`; six destructive blend modes are rewritten for single draws;
  decal gradients are done by clipping; a blend inside a clip only sees the
  clip's content; `anti_alias` is ignored.
- `FilterQuality::Medium` has no mipmaps.
- No image render object or Image widget yet; images exist only in the paint
  layer.
- `Affine` is 2D only; no perspective transforms.
- Shell pointer input is reduced to taps.
- `molt_gestures`: Flutter's `averageBoundaryPointers` (drag) and
  `trackpadScrollCausesScale` (scale) are not ported.

## Working agreements
- Every milestone lands with unit tests. Visual features also land with goldens.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo fmt --all -- --check` pass before every commit.
- Goldens are rendered with lavapipe (`apt-get install -y mesa-vulkan-drivers`).
