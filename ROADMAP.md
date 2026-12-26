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
- [x] Scroll directions (AxisDirection, GrowthDirection, ScrollDirection), lerp

## M2 Render tree and layout (`molt_render`)
- [x] RenderTree, RenderObject, LayoutCtx, LayoutError
- [x] Relayout boundaries, dirty list, flush_layout
- [x] RenderConstrainedBox, RenderPadding, RenderColoredBox
- [x] Parent data
- [x] Intrinsic sizes and dry layout, services
- [x] Intrinsics and dry layout for every built-in box render object
- [x] Baselines for every built-in box render object
- [x] Baseline alignment in flex (no dry baseline yet, see known gaps)
- [x] `update_with` and `Dirty` for compare-then-mark setters
- [x] Child paint transforms (`child_paint_transform`, `transform_to_ancestor`,
      `global_rect`) and transforms on hit test entries

## M3 Painting (`molt_paint`, `molt_vello`, `molt_harness`)
- [x] Display list, Canvas, Path, Paint, BoxDecoration
- [x] Headless renderer, PNG goldens
- [x] DisplayList to vello::Scene
- [x] Paint protocol in molt_render (PaintCtx, paint_child)
- [x] Paint v2: gradients, mask blur and real shadow blur, blend modes,
      stroke cap, join and miter limit, images, drawPaint, DRRect, arcs, drawShadow
- [x] Repaint boundaries with cached display lists
- [x] Path fill types, `contains`, shape recognition; shape-aware shadows and blur
- [x] Two-pass rewrites for destructive blend modes
- [x] Glyph runs with shader, blend mode and stroke
- [x] `paint_image`, `ColorFilter::mode`, `DecorationImage`, lerp for decorations

## M4 Core render objects
- [x] DecoratedBox (BoxDecoration: color, border, radius, shadow, gradient, image)
- [x] Align, Center, SizedBox, LimitedBox, AspectRatio, FractionallySizedBox
- [x] Flex (Row, Column, Expanded, Flexible, Spacer)
- [x] Stack, IndexedStack and Positioned
- [x] ClipRect, ClipRRect, ClipOval, ClipPath, Opacity, Transform, RotatedBox, FittedBox
- [x] Wrap
- [x] Overflow boxes, Offstage, IntrinsicWidth and IntrinsicHeight
- [x] IgnorePointer, AbsorbPointer
- [x] Hit testing, with point-in-path for ClipPath
- [x] Leader and follower layers (layer links without compositing layers)
- [x] RenderImage

## M5 Text (`molt_text`)
- [x] Font loading, shaping and line breaking through parley
- [x] Paragraph, TextStyle, TextSpan
- [x] RenderParagraph, with intrinsics and baselines
- [x] Ellipsis, combined decorations, decoration styles, background color
- [x] Glyph runs in the display list and the vello backend, with goldens
- [x] Bundled test fonts (Noto Sans, Noto Sans Hebrew) so goldens are stable
- [x] Text and RichText widgets, DefaultTextStyle
- [x] Strut, text height behavior, width basis, shadows, font features and
      variations, fallback families, TextStyle::lerp
- [x] Inline placeholders: RenderParagraph lays out its children in the text
- [x] Fade overflow with a gradient mask
- [x] Editing model: TextEditingValue, TextEditor, EditingLayout, input
      formatters, undo history
- [x] RenderEditable

## M6 Widgets (`molt_widgets`)
- [x] Widget, Element, BuildContext, element tree on Tree<ElementId, _>
- [x] StatelessWidget, StatefulWidget and State, setState, build scheduling
- [x] RenderObjectWidget family with RenderMut and UpdateKind, ParentDataWidget,
      reconciliation with keys
- [x] InheritedWidget and dependency tracking
- [x] GlobalKey, widget tests without a GPU
- [x] Basic widget library mirroring M4, plus custom paint and custom layouts
- [x] Text widgets (M5) and animation widgets (M7)
- [x] Build and layout loop in `pump` (sliver child requests, layout builder
      requests, after-layout hooks, `MAX_LAYOUT_ROUNDS`)
- [x] LayoutBuilder, OrientationBuilder, MediaQuery, notifications

## M7 Runtime
- [~] Scheduler: post-build callbacks and after-layout hooks exist; no general
      frame callback registry
- [x] Animation values: AnimationController, curves, tweens, physics simulations (`molt_animation`)
- [x] Tickers: `State::on_tick`, `BuildOwner::begin_frame`, `has_active_tickers`
- [x] Implicit animations, AnimatedSize, AnimatedCrossFade, AnimatedSwitcher, transitions
- [x] Pointer events, gesture arena, tap, double tap, drag, long press, scale
      (`molt_gestures`), wired into widgets through `GestureSystem` in the owner
- [x] Mouse tracker, MouseRegion, cursors
- [x] Slivers and scrolling render objects: SliverConstraints, SliverGeometry,
      viewports (center, reverse growth, shrink wrap), lazy children through
      SliverChildRequests, grids, persistent headers, keep-alive
- [x] Scroll physics, simulations and ScrollPosition (`molt_scroll`)
- [x] Scrolling widgets: Scrollable, ListView, GridView, CustomScrollView,
      SingleChildScrollView, PageView, Scrollbar, ScrollController, keep-alive
- [x] Focus tree, traversal, key events, Shortcuts and Actions

## M8 Shell (`molt_shell`)
- [x] winit window, surface presentation, event translation (pointers, wheel,
      trackpad, keys, focus, lifecycle)
- [x] `run_app(widget)`, headless app and screenshots, example apps
- [x] Semantics data model (`molt_semantics`), render tree semantics, semantics
      widgets and action delivery
- [x] AccessKit bridge (feature `accesskit`)
- [x] System clipboard, IME, system fonts, window handle, frame stats
- [~] Switch to the services defined in `molt_widgets` (clipboard, text input)
      and a MediaQuery from the window

## M9 Text editing, overlays and navigation (`molt_widgets`)
- [x] TextEditingController, EditableText, SelectableText, editing shortcuts
- [x] Text input and clipboard services
- [x] Overlay, OverlayPortal, CompositedTransformTarget/Follower
- [x] Navigator 1.0: routes, named routes, PageRoute transitions, dialogs,
      popup positioning, PopScope

## M10 Images
- [x] Decoding, resizing, ImageCache (`molt_image`)
- [x] RenderImage and image painting at the render level
- [~] Image widget (adds `molt_image` to `molt_widgets`)
- [~] Hero

## M11 Component library (`molt_material`)
- [x] Theme: ColorScheme (with from_seed), TextTheme, ThemeData, AnimatedTheme,
      IconTheme, WidgetStateProperty
- [x] Material surfaces, InkWell with state layers and ripples
- [x] MaterialApp, Scaffold, AppBar, buttons, IconButton, FAB, Checkbox,
      Radio, Switch, Slider, Card, Chip, Badge, Divider, ListTile,
      NavigationBar, progress indicators, Icon
- [~] Overlays: dialogs, menus, tooltips, snack bars, bottom sheets
- [~] Tabs
- [~] TextField, InputDecoration and forms
- [ ] Date and time pickers

## M12 Later
- [ ] Router and declarative navigation (Navigator 2.0 `pages`)
- [ ] NestedScrollView
- [ ] ReorderableListView
- [ ] A platform channels equivalent (calling platform code from widgets)
- [ ] Mobile targets (Android, iOS)
- [ ] Web target
- [ ] Performance work: benchmarks, profiling, GPU-side layer caching
- [ ] Devtools: widget inspector, layout explorer
- [ ] Hot reload (see below)
- [ ] Publishing to crates.io (every crate is `publish = false` today)
- [ ] API docs coverage: every public item documented and `cargo doc` clean
      with `-D warnings` in CI

### Hot reload

Flutter's hot reload swaps Dart code in a running VM and keeps the element
tree and its states. Rust has no VM: code is compiled ahead of time, types
have fixed layouts, and `State` structs are plain Rust values that a new
build cannot reinterpret. Loading a changed `cdylib` is possible in
principle, but it needs `unsafe`, which this workspace forbids, and breaks
as soon as a type's layout changes. A realistic alternative is fast restart
with state kept as data: rebuild and relaunch quickly, restore selected
state that apps opt into serializing, and keep the window position. Tools
in the Rust ecosystem that patch functions at runtime can be evaluated
later as an optional dev-only feature.

## Known gaps
Found in code comments. Each is documented where it lives.
- No dry baseline (Flutter's `getDryBaseline`): flex intrinsics and dry layout
  treat baseline alignment as start alignment (`molt_render` flex).
- Viewports report intrinsic sizes of zero instead of asserting.
- `draw_shadow`: the light does not move with the shape and the occluder flag
  is ignored. Paths other than rectangles, rounded rectangles and ovals cast
  the shadow of their bounding box.
- vello backend: blur of rounded rectangles with mixed or elliptical corners
  uses the average radius, non-circular ovals blur as a stadium, other paths,
  partial arcs and DRRects blur as their bounding box; `SrcIn`, `SrcOut`,
  `DstATop` and `Modulate` rewrites are off on anti-aliased edges of
  translucent sources (and `Modulate` over translucent backdrops);
  `SaveLayer` maps `Modulate` to `Multiply`; decal gradients are done by
  clipping; a blend inside a clip only sees the clip's content (vello#1198);
  color glyphs use the brush only as their foreground color; mask blur on
  glyphs, strokes, lines and images is ignored; `anti_alias` is ignored.
- `FilterQuality::Medium` has no mipmaps.
- `ColorFilter` has only Flutter's `ColorFilter.mode`.
- Text shadows are all painted before any glyph and carry no decorations.
- `Affine` is 2D only; no perspective transforms.
- `molt_gestures`: Flutter's `averageBoundaryPointers` (drag) and
  `trackpadScrollCausesScale` (scale) are not ported.
- The widget layer computes the gesture recognizers' global-to-local
  transforms in `molt_widgets/src/geometry.rs` from four known transforming
  render objects instead of using `HitTestResult::transform`, so gestures
  under a `CompositedTransformFollower` or a custom transforming render
  object get a translation-only transform.
- Focus traversal reading order is left to right only.
- Overlay entries below the topmost opaque one that maintain state are laid
  out (Flutter skips their layout).
- Navigator: no declarative `pages` API, `Router`, restoration, `Hero` or
  swipe-back gesture.
- PageView: no `keepPage`/`PageStorage`, no `padEnds: false`, and no
  one-viewport cache extent for `allowImplicitScrolling`.
- `MediaQuery` is not installed by `molt_widgets` itself; the shell or app
  provides it.
- `molt_material`: `ColorScheme::from_seed` skips the `DynamicScheme`
  contrast adjustments; the HCT solver is the older search one, not
  bit-identical; `ThemeData` has no visual density, platform adaptation or
  Cupertino override; `InkWell` paints its own ink rather than on the
  nearest `Material`; the built-in icons are simple originals, not the
  Material Icons glyphs; `MaterialApp` has no navigator yet.
- Shell: one window per app; Windows, macOS and Wayland compile but have not
  been run.

## Working agreements
- Every milestone lands with unit tests. Visual features also land with goldens.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo fmt --all -- --check` pass before every commit.
- Goldens are rendered with lavapipe (`apt-get install -y mesa-vulkan-drivers`).
