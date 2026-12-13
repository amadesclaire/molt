# molt architecture

molt is a ground-up Rust port of Flutter's UI architecture. This file is the
contract between crates. Change it in the same commit as any change to a
crate boundary or a core protocol.

Sections marked "decided, not in code yet" describe agreed design that has
not landed. Everything else describes the code as it is.

## Rules that apply everywhere

- No `unsafe`. No `unwrap`/`expect` outside tests. Clippy pedantic is on and
  CI runs with `-D warnings`.
- No `Rc<RefCell<T>>` or `Arc<Mutex<T>>` for tree nodes. Every tree is a
  `molt_core::tree::Tree<K, T>` and every link is a typed `slotmap` key.
- All coordinates are `f64` logical pixels.
- Names follow Flutter where a direct counterpart exists (`BoxConstraints`,
  `EdgeInsets`, `RenderPadding`, `perform_layout`), in Rust casing.
- Public items have doc comments. Fallible operations return `Result` with a
  crate-local error enum that implements `std::error::Error` by hand.
- Each crate has unit tests next to the code. Anything visual also gets a
  golden test through `molt_harness`.

## Crates and dependency direction

```
molt_core       geometry, Color, BoxConstraints, Affine, Tree<K, T>
   ^
molt_paint      backend-neutral display list: Paint, Shader, Image, Path, Canvas, DisplayList
   ^
molt_render     RenderTree, layout, paint, hit testing, intrinsics, baselines, box render objects
   ^
   +-- molt_text     parley shaping, Paragraph, RenderParagraph     (core, paint, render, parley)
   +-- molt_widgets  widget, element and state layer, BuildOwner    (core, paint, render; text, animation in progress)
          ^
       molt_shell    app core, headless renderer, winit window      (core, paint, render, widgets, vello)

molt_vello      DisplayList -> vello::Scene                         (core, paint, vello)
molt_animation  controllers, curves, tweens, simulations            (core only)
molt_gestures   pointer events, gesture arena, recognizers          (core only)
molt_harness    headless wgpu + vello renderer, PNG goldens         (vello only; dev-dependency of the others)
```

Dependencies only point up the graph. `molt_render` must never depend on
`vello`, `wgpu` or `parley`. This matches Flutter, where `rendering` depends
on `painting` and render objects paint themselves through a canvas. Text
plugs into the render tree from above: `RenderParagraph` lives in
`molt_text`, which depends on `molt_render`, not the other way round.

Text widgets, animation widgets (tickers) and gesture wiring are in
progress. They add `molt_text` and `molt_animation` (and later
`molt_gestures`) to `molt_widgets`' dependencies, which keeps the direction
above: all three sit below `molt_widgets`.

Planned later: a component library (`molt_material`) and an accessibility
tree.

## molt_core

- `Offset`, `Size`, `Rect`, `Radius`, `RRect`, `EdgeInsets`, `Axis`.
- `BorderRadius`, `EdgeInsetsDirectional`.
- `Alignment`, `AlignmentDirectional`, `TextDirection`, `BoxFit` with
  `apply_box_fit` and `FittedSizes`.
- Flex, stack and clip settings: `MainAxisAlignment`, `MainAxisSize`,
  `CrossAxisAlignment`, `VerticalDirection`, `FlexFit`, `StackFit`, `Clip`.
- `BoxConstraints` with Flutter's full helper set.
- `Color`: straight-alpha sRGB, `f32` components.
- `Affine`: 2D affine transform, `[a, b, c, d, e, f]` mapping
  `(x, y) -> (a*x + c*y + e, b*x + d*y + f)`. Flutter uses a 4x4 matrix. molt
  is 2D-only for now, so perspective transforms are out of scope.
- `tree::Tree<K, T>`: arena forest with an intrusive child list. `append_child`,
  `insert_child_after`, `detach`, `reparent`, `move_child_after`, `remove`,
  `remove_subtree`. Every mutation validates first, so a refused call changes
  nothing. Cycles and double parents are refused with `TreeError`.
- Re-exports `slotmap` so other crates declare keys without their own
  dependency.

## molt_paint

A recorded list of drawing commands. Pure data: `Debug + Clone + PartialEq`,
so paint output can be asserted in plain unit tests with no GPU.

- `Paint` mirrors Flutter's `Paint`, with Flutter's defaults:
  `color`, `style: PaintStyle::{Fill, Stroke}`, `stroke_width` (zero is a
  hairline), `stroke_cap: StrokeCap::{Butt, Round, Square}`,
  `stroke_join: StrokeJoin::{Miter, Round, Bevel}`, `stroke_miter_limit`
  (default 4), `blend_mode: BlendMode` (all 29 of Flutter's modes, default
  `SrcOver`), `shader: Option<Shader>`, `mask_blur_sigma: Option<f64>`
  (Flutter's `MaskFilter.blur(BlurStyle.normal, sigma)`),
  `filter_quality: FilterQuality::{None, Low, Medium, High}` and
  `anti_alias`. `Paint` is `Clone` but not `Copy`, because a shader holds
  its stops behind an `Arc`. Builders are `with_*`. When a shader is set it
  replaces the color, except for the color's alpha, which still scales it.
- `Shader::Gradient(Gradient)`. `Gradient::{Linear, Radial, Sweep}` in local
  coordinates, with `ColorStop { offset, color }` stops in an
  `Arc<[ColorStop]>`, a `TileMode::{Clamp, Repeated, Mirror, Decal}`, an
  optional transform and, for radial, an optional focal point.
  `GradientSpec` is the same set relative to a box (Flutter's
  `LinearGradient` and friends, positioned with `Alignment`), turned into a
  `Gradient` with `resolve(rect)`.
- `Image`: decoded RGBA8 pixels with straight alpha, in an `Arc<[u8]>`.
  Each image gets a process-unique `id()` shared by clones; equality is by
  id, so backends can key texture caches on it.
- `Path`: `move_to`, `line_to`, `quad_to`, `cubic_to`, `close`, plus
  `add_rect`, `add_rrect`, `add_oval` and `bounds()`. Stored as `Vec<PathEl>`.
- `DrawOp` enum: `Save`, `SaveLayer { bounds, opacity, blend_mode }`,
  `Restore`, `Transform(Affine)`, `ClipRect`, `ClipRRect`, `ClipPath`,
  `DrawRect`, `DrawRRect`, `DrawOval`, `DrawLine`, `DrawPath`,
  `DrawGlyphRun`, `DrawPaint`, `DrawDRRect`, `DrawArc`, `DrawShadow`,
  `DrawImage`, `DrawImageRect`, `DrawDisplayList(Arc<DisplayList>)`.
- `Canvas`: the recorder. Methods mirror Flutter's `Canvas` (`save`,
  `save_layer`, `save_layer_with_blend`, `save_layer_with_paint`, `restore`,
  `restore_to_count`, `translate`, `scale`, `rotate`, `transform`,
  `clip_*`, `draw_rect`, `draw_circle`, `draw_paint`, `draw_color`,
  `draw_drrect`, `draw_arc`, `draw_shadow`, `draw_image`,
  `draw_image_rect`, ...). `restore` with nothing saved is ignored, as in
  Flutter. `finish()` closes any open saves and returns a `DisplayList`.
- `DisplayList { ops }` with `ops()` and a conservative `bounds()`.
- `shadow_layers(bounds, color, elevation)`: the model behind
  `draw_shadow`. Flutter asks Skia for a physically based shadow of the
  path. molt draws an ambient and a spot layer, each a blurred rectangle of
  the path's bounding box, so a circle casts a soft square shadow. The light
  does not move with the shape, and opaque and transparent occluders are
  drawn the same.
- `BoxDecoration` (color, `GradientSpec` gradient, background blend mode,
  border, radius, box shadows, shape) paints through a `Canvas`.
  `BoxShadow` blur is a real Gaussian blur through `mask_blur_sigma`.
- Glyph types are plain data here (`FontBlob { data: Arc<[u8]>, index }`,
  `Glyph`, `GlyphRun`), so the display list stays independent of the
  shaping library. `DrawGlyphRun` uses only the paint's color.

## molt_render

### Storage

```rust
slotmap::new_key_type! { pub struct RenderId; }

pub struct RenderTree {
    tree: Tree<RenderId, RenderNode>,
    // root, dirty list, first layout error, services
}

struct RenderNode {
    object: Option<Box<dyn RenderObject>>, // None only while this node is running layout
    size: Size,
    offset: Offset,                        // position in the parent's coordinates, written by the parent
    constraints: Option<BoxConstraints>,   // constraints of the last layout
    needs_layout: bool,
    relayout_boundary: Option<RenderId>,
    parent_data: Option<Box<dyn Any>>,
    needs_paint: bool,
    paint_cache: Option<Arc<DisplayList>>, // repaint boundaries and the flush_paint root
    intrinsic_cache: IntrinsicCache,
}
```

Heterogeneous render objects are `Box<dyn RenderObject>`. The trait is open,
so users can write their own. Typed access goes through
`tree.object::<T>(id)`, `tree.update::<T>(id, |obj| ...)` and
`tree.update_paint_only::<T>(id, |obj| ...)`, using trait upcasting to
`dyn Any`. `update` marks the node as needing layout and paint, which is
what Flutter's property setters do. `update_paint_only` marks paint only,
for properties such as a color. Both return false for a stale id or a type
mismatch.

Geometry (`size`, `offset`) lives in the node, not in the object, so the tree
can read it without downcasting. Flutter keeps the child offset in
`BoxParentData`. Here it is the `offset` field. Extra per-child data that a
parent needs (flex factor, stack positioning) goes in `parent_data`.

`RenderTree::debug_dump(root)` prints a subtree's layout state.

### Layout protocol

Constraints go down, sizes come up, and the parent sets the child's position.

```rust
pub trait RenderObject: Any + Debug {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size;
    // paint, hit testing, intrinsics, dry layout and baselines have defaults
}
```

`LayoutCtx` holds `&mut RenderTree` and the id of the node being laid out:

- `child()`, `first_child()`, `last_child()`, `next_sibling(c)`,
  `prev_sibling(c)`, `child_count()`, `children() -> Vec<RenderId>`
- `layout_child(child, constraints) -> Size`. The parent depends on the size.
- `layout_child_ignoring_size(child, constraints)`. The parent does not
  depend on the size, which makes the child a relayout boundary.
- `position_child(child, offset)`, `child_size(child)`, `child_offset(child)`
- `child_parent_data::<T>(child)`
- `child_min/max_intrinsic_width/height`, `child_dry_layout`,
  `child_baseline` (the parent then depends on the child)
- `service::<T>()`, `service_mut::<T>()`

How the borrow works: `layout_child` takes the child's object out of its node
(`Option::take`), runs `perform_layout` with a context for the child, then
puts the object back and stores the size and constraints. While the object is
out, the whole tree is free to borrow mutably. No `RefCell` needed.

Layout is recursive on purpose. A Flutter parent calls `child.layout()` in
the middle of its own `performLayout` and uses the result immediately (flex
lays children out more than once). An explicit stack would turn every render
object into a state machine. UI trees are shallow enough for recursion.

Checks, reported as `LayoutError` from `RenderTree::layout` and
`flush_layout` (the first error wins, layout carries on with a clamped or
zero size so one bad node does not poison the frame):

- constraints handed to a child must be normalized
- the returned size must satisfy the constraints and be finite
- `layout_child` may only be called on a direct child of the current node
- `RenderTree::layout` may only be called on a node without a parent

Incremental layout, as in Flutter:

- `layout_child` returns the cached size when the child is clean and the
  constraints are unchanged.
- A node is a relayout boundary when it has no parent, its constraints are
  tight, or its parent ignores its size.
- `mark_needs_layout(id)` walks up to the nearest relayout boundary and puts
  it on the dirty list. It also clears intrinsic caches up the tree. Tree
  mutations call it for the affected parents.
- `flush_layout()` lays out dirty boundaries, shallowest first.

### Parent data

`RenderNode.parent_data: Option<Box<dyn Any>>` holds what a parent needs to
know about one child, such as a flex factor or stack positioning. It belongs
to the child slot: it is cleared when the child leaves its parent and kept
when the child is only reordered.

- `tree.set_parent_data(child, data)` stores it and marks the parent dirty.
- `tree.parent_data::<T>(child)` and `ctx.child_parent_data::<T>(child)` read it.
- `tree.clear_parent_data(child)` removes it.

### Paint protocol

```rust
fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) { ctx.paint_children(offset) }
```

`offset` is this node's origin in the canvas's current coordinate space, the
same convention as Flutter's `paint(context, offset)`. A parent paints a
child with `ctx.paint_child(child, offset + child_offset)`.

`PaintCtx` holds `&RenderTree`, `&mut Canvas` and the current id. Paint takes
`&self` and a shared tree borrow, so nothing is taken out of the arena.
It offers `canvas()`, `size()`, the child getters, `child_size(c)`,
`child_offset(c)`, `child_parent_data::<T>(c)`, `service::<T>()`,
`paint_child(c, offset)` and `paint_children(offset)`.

`RenderTree::paint(root) -> DisplayList` paints a subtree. Painting a node
whose layout is dirty is an error (`PaintError::NeedsLayout`).

Effects use the canvas: clips are `save` + `clip_*` + `restore`, opacity is
`save_layer`, transforms are `save` + `transform` + `restore`.

`RenderTree::paint(&self, id)` always records from scratch and touches no
cache. It is the reference that retained painting is tested against.

Retained painting: molt does not port Flutter's layer tree class by class.
A repaint boundary caches its own `Arc<DisplayList>`, and its parent's list
embeds it with `DrawOp::DrawDisplayList`. `mark_needs_paint(id)` marks the
node and every ancestor, because each ancestor boundary embeds the old `Arc`
and must re-record. Re-recording is cheap: clean sibling boundaries are
embedded again by `Arc` without calling their `paint`. `flush_paint(root)`
returns the current list and re-records only dirty boundaries. Layout marks
paint dirty before every `perform_layout`, as Flutter does. Composited
scrolling and platform views would need real layers and are out of scope
until the shell needs them.

Services: things render objects need during layout that do not belong to one
node, such as the font collection, live in a typed map on the tree
(`tree.insert_service::<T>(value)`, `ctx.service_mut::<T>()`). This replaces
the global singletons and shared handles Flutter uses.

### Hit testing

```rust
fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool
```

`position` is in the node's local coordinates. The default returns false
outside `size`, otherwise tests children front to back (last child first,
`position - child_offset`), then `hit_test_self`. A node that reports a hit
is appended to the result, so the result path runs from the deepest target
up to the root. `RenderTree::hit_test(root, position) -> HitTestResult`,
where each entry is `{ id, local_position }`. Objects that transform or clip
their children override `hit_test` to map or reject the position.

### Intrinsic sizes and dry layout

`compute_min/max_intrinsic_width(ctx, height)`,
`compute_min/max_intrinsic_height(ctx, width)` and
`compute_dry_layout(ctx, constraints)`, as in Flutter's `RenderBox`. Objects
answer through `&self` and an `IntrinsicCtx` over a shared tree borrow,
asking children with `ctx.child_*`. The tree entry points
(`tree.min_intrinsic_width(id, height)`, ..., `tree.dry_layout(id,
constraints)`) take `&mut RenderTree`: each pass moves the service map out
of the tree into the pass (so text can measure with the font collection
mutably) and a guard puts it back however the pass ends. Answers are cached
per node, keyed by query and argument, and cleared by `mark_needs_layout`.

Every built-in render object implements intrinsics and dry layout. Single
child pass-through objects share the helpers in `objects::proxy`, like
Flutter's `RenderProxyBoxMixin`.

### Baselines

```rust
fn compute_distance_to_actual_baseline(&self, ctx: &BaselineCtx<'_>, baseline: TextBaseline) -> Option<f64>
```

`TextBaseline::{Alphabetic, Ideographic}`. A baseline is read after layout,
from stored sizes and offsets, over a shared tree borrow.
`ctx.child_baseline(child, baseline)` reads a child (add its offset), and
`default_distance_to_first_actual_baseline` and
`default_distance_to_highest_actual_baseline` are Flutter's helpers.
`tree.distance_to_baseline(id, baseline)` is `None` for a stale id, a dirty
or never laid out node, or a subtree without that baseline. Every built-in
render object reports its baseline.

`RenderFlex` supports `CrossAxisAlignment::Baseline` in a horizontal flex,
with an optional `text_baseline` (Alphabetic when `None`). There is no dry
baseline yet (Flutter's `getDryBaseline`), so intrinsics and dry layout
treat baseline alignment as start alignment.

### Built-in render objects

Box objects in `molt_render::objects`: `RenderConstrainedBox`,
`RenderPadding`, `RenderColoredBox`, `RenderDecoratedBox`,
`RenderPositionedBox` (align and center), `RenderLimitedBox`,
`RenderAspectRatio`, `RenderFractionallySizedBox`,
`RenderConstrainedOverflowBox`, `RenderSizedOverflowBox`, `RenderOffstage`,
`RenderIntrinsicWidth`, `RenderIntrinsicHeight`, `RenderFlex`
(`FlexParentData`), `RenderWrap`, `RenderStack` and `RenderIndexedStack`
(`StackParentData`), `RenderClipRect`, `RenderClipRRect`, `RenderClipOval`,
`RenderClipPath`, `RenderOpacity`, `RenderTransform`, `RenderRotatedBox`,
`RenderFractionalTranslation`, `RenderFittedBox`, `RenderRepaintBoundary`,
`RenderIgnorePointer`, `RenderAbsorbPointer`. `RenderParagraph` is in
`molt_text`.

### Slivers (decided, not in code yet)

Scrolling uses the same tree and the same `RenderObject` trait, with a
second layout protocol beside the box one. A sliver object implements
`perform_sliver_layout(ctx, constraints: SliverConstraints) ->
SliverGeometry` instead of `perform_layout`, as Flutter's `RenderSliver`
does. There is no separate sliver tree and no second trait.

The scroll offset is a plain number on `RenderViewport`, set from above
like any other property. Scroll physics, controllers and position
bookkeeping live in the widget layer, not in the render tree.

Lazy children without re-entrancy: Flutter's sliver lists call back into
the element tree in the middle of layout to build children. molt does not.
A sliver list records the index ranges it needs in a `SliverChildRequests`
service (an outbox on the tree) and lays out with the children it has. The
widget layer drains the outbox after `flush_layout`, builds or removes
children, and flushes again, until no requests remain.

## molt_vello

`encode(list: &DisplayList, scene: &mut vello::Scene, transform: molt_core::Affine)`
plays a list with a temporary encoder. `SceneEncoder` does the same and
caches fonts (by `FontBlob::id`) and images (by `Image::id`) across calls;
keep one per window. Public conversion helpers: `to_kurbo_affine`,
`to_kurbo_rect`, `to_kurbo_point`, `to_kurbo_rrect`, `to_bez_path`,
`to_peniko_color`, `to_peniko_blend`, `to_peniko_gradient`, `decal_clip`,
`arc_path`, `to_image_quality`.

Uses `vello::kurbo` and `vello::peniko` re-exports. Never add `wgpu`,
`kurbo` or `peniko` as direct dependencies, so versions cannot drift from
the ones vello pins.

Encoding rules: keep a stack of `(transform, open layer count)` frames. `Save`
pushes a frame. `Transform` multiplies the top transform. Each clip pushes a
vello clip layer and bumps the top frame's count. `SaveLayer` pushes a frame
and a layer with its opacity and blend mode, clipped to `bounds` when given.
`Restore` pops the layers its frame opened, then the frame. Layers still
open at the end of a list are popped. `DrawDisplayList` recurses with the
current transform and its own frame stack.

Paint mapping: fills use the nonzero rule, strokes use width, cap, join and
miter limit, a zero width is a one device pixel hairline, gradients become
peniko gradient brushes scaled by the paint color's alpha, images become
image brushes (`FilterQuality::None` nearest, `Low` and `Medium` bilinear,
`High` bicubic), and `DrawPaint` fills a huge rectangle limited by the
clips.

Known approximations, documented in `crates/molt_vello/src/lib.rs`:

- Blur: vello's only blur is a blurred rounded rectangle. A blurred fill is
  exact for rectangles, rounded rectangles with one circular radius, and
  circles. Rounded rectangles with mixed or elliptical corners use the
  average radius, non-circular ovals become a blurred stadium, and paths,
  arcs and `DRRect`s become their blurred bounding box. The blur uses the
  paint color, or the average stop color of a gradient. Blurred strokes,
  lines, glyphs and images are drawn sharp.
- Blend modes: a non-`SrcOver` draw is wrapped in a vello blend layer
  clipped to the shape's bounding box. `Modulate` maps to `Multiply`, which
  only matches where both colors are opaque. The six modes that change the
  destination where the source is transparent (`Clear`, `Src`, `SrcIn`,
  `DstIn`, `SrcOut`, `DstATop`) are rewritten for single draws: `Clear`,
  `Src` and `DstIn` exactly (images count as opaque for `DstIn`), `SrcIn`,
  `SrcOut` and `DstATop` as `SrcATop`, `Xor` and `DstOver`, which differ
  under a translucent source. `SaveLayer` uses the mode as is. A blend
  inside a clip sees only what was drawn inside that clip (vello#1198).
- Decal gradients: peniko has no decal mode. The gradient pads and the draw
  is clipped to the area where the gradient is in range (`decal_clip`).
  Where there is no such area, the ramp gets transparent end stops instead.
- `DrawShadow` draws the blurred rectangles of `shadow_layers`, so the
  shadow follows the path's bounding box.
- `Paint::anti_alias` is ignored; vello always anti-aliases.

## molt_text

Depends on `molt_core`, `molt_paint`, `molt_render` and `parley`.
`molt_paint` owns the plain-data glyph types, so the display list does not
see parley.

- `TextStyle` (color, size, family, weight, style, letter and word spacing,
  height, decoration, decoration color, style and thickness, background
  color), merged down a `TextSpan` tree. `TextDecoration` values combine
  (`TextDecoration::combine`), so one style can underline and strike
  through at once. `TextDecorationStyle::{Solid, Double, Dotted, Dashed,
  Wavy}`; dotted and dashed are rows of small rectangles and wavy is a
  stroked curve, so the paint layer needs no dash support.
- `ParagraphStyle`: alignment, direction, `max_lines`, `ellipsis`. The
  ellipsis follows SkParagraph: the last line gets it when more text
  follows or the line is too wide, cut at a grapheme boundary.
- `FontCollection`: only registered fonts are used, never the machine's, so
  layout is deterministic. The default `test-fonts` feature bundles Noto
  Sans Regular and Bold (`FontCollection::with_test_fonts`).
- `Paragraph`: layout to a max width (or a min and max width), metrics,
  intrinsic widths, baselines, line metrics, hit position to text offset
  and back, caret rects, boxes for a range, word boundaries, and
  `paint(canvas, offset)` as positioned glyph runs plus decorations and
  backgrounds. Text offsets are UTF-8 byte offsets.
- `RenderParagraph`: a leaf `RenderObject` showing a `ParagraphConfig`
  (span, base style, align, direction, soft wrap, `TextOverflow`, max lines,
  text scale factor). It reads fonts from the tree's `FontCollection`
  service, which the app must insert before the first layout; without it
  the paragraph is an empty box and `missing_fonts()` is true. It
  implements intrinsics, dry layout and both baselines. Updates go through
  `RenderParagraph::update_in(tree, id, config)`, which compares and marks
  layout, paint only, or nothing (`RenderParagraphChange`).
  `TextOverflow::Fade` clips like `Clip` until the render tree can apply a
  shader mask.

## molt_animation

A port of Flutter's `animation` and `physics` libraries as plain values: no
scheduler, no listeners, no shared state. The owner of an
`AnimationController` calls `tick(frame_time: Duration)` and reads the
returned `TickResult`. Also `Curve` and the presets in `curves`, `Lerp`,
`Tween`, `Animatable`, `CurvedAnimation`, `AnimationStatus`, and the
`Simulation`s (spring, friction, gravity, clamped). Simulation times are
`f64` seconds.

## molt_gestures (in progress)

A port of Flutter's `gestures` library as plain data and logic: pointer
events, `VelocityTracker`, `GestureArenaManager` (operations return
`ArenaOutcome`s instead of calling members back), recognizers (tap, double
tap, long press, drags, scale, eager) and `GestureSystem`, which the owner
feeds with hit-test results, events and the clock, and which returns
`GestureEvent`s. `molt_widgets` owns one `GestureSystem` in its
`BuildOwner` (see below).

## molt_widgets

The reactive layer. Three trees, as in Flutter:

```
Widget   immutable description, cheap to build, thrown away every rebuild
Element  long-lived instance, Tree<ElementId, ElementNode>, owns State
Render   molt_render::RenderTree
```

### Widgets

Widgets are immutable and shared, so they are held as `Rc<dyn AnyWidget>`
behind a `Widget` handle. This does not break the tree rule: there is no
interior mutability and no widget points at a parent.

Users implement one of five traits, never `AnyWidget` directly:

```rust
trait StatelessWidget: 'static { fn build(&self, cx: &mut BuildCx<'_>) -> Widget; }

trait StatefulWidget: Sized + 'static {
    type State: State<Self>;
    fn create_state(&self) -> Self::State;
}
trait State<W>: 'static {
    fn init_state(&mut self, _w: &W, _cx: &mut BuildCx<'_>) {}
    fn did_update_widget(&mut self, _old: &W, _new: &W) {}
    fn did_change_dependencies(&mut self, _cx: &mut BuildCx<'_>) {}
    fn build(&mut self, w: &W, cx: &mut BuildCx<'_>) -> Widget;
    fn deactivate(&mut self) {}
    fn activate(&mut self) {}
    fn dispose(&mut self) {}
}

trait InheritedWidget: 'static {
    fn child(&self) -> &Widget;
    fn update_should_notify(&self, old: &Self) -> bool;
}

trait RenderObjectWidget: 'static {
    type Render: RenderObject;
    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> Self::Render;
    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, Self::Render>);
    fn children(&self) -> Children<'_> { Children::None } // None, One(&Widget), Many(&[Widget])
}

trait ParentDataWidget: 'static {                         // Expanded, Positioned
    type Data: Any + PartialEq;
    fn child(&self) -> &Widget;
    fn parent_data(&self) -> Self::Data;
}
```

`update_render_object` changes the render object only through `RenderMut`:
`layout(|r| ...)` and `paint(|r| ...)` (and `layout_if` / `paint_if`, which
run only when a predicate says the object differs) mark exactly the dirty
flag each change needs, like a Flutter property setter, and record the
strongest one as an `UpdateKind::{None, Paint, Layout}`. A widget that
changes nothing leaves the render object clean, so its cached layout and
display list are kept.

A `ParentDataWidget` writes its data onto the nearest render object below
it with `RenderTree::set_parent_data`, only when it differs from what is
stored. A render object that ends up without a parent data widget above it
has its parent data cleared.

Conversion to the `Widget` handle is `IntoWidget<Marker>` with one blanket
impl per trait and a distinct marker type each, so a type that implements
exactly one of the five traits converts with `.into_widget()` and child
parameters can take `impl IntoWidget<M>`. `Widget::kind()` returns the
`WidgetKind`. Keys are an optional `Key` (`ValueKey`, `UniqueKey`,
`GlobalKey`) on the handle. `can_update(old, new)` is "same concrete type
and equal key". An element whose new widget is the same allocation with an
equal key is not updated, like Flutter's `const` widgets.

### Elements

```rust
slotmap::new_key_type! { pub struct ElementId; }

struct ElementNode {
    widget: Widget,
    kind: ElementKind,          // Stateless | Stateful { state: Option<Box<dyn AnyState>>, .. }
                                // | Inherited { dependents } | Render { render: RenderId } | ParentData
    lifecycle: Lifecycle,       // Active | Inactive
    dirty: bool,
    depth: usize,
    inherited: Option<Rc<InheritedMap>>,  // TypeId -> ElementId, shared down the tree
    dependencies: HashSet<ElementId>,
}

pub struct BuildOwner {
    elements: Tree<ElementId, ElementNode>,
    render: RenderTree,
    dirty: Vec<ElementId>,
    inactive: Vec<ElementId>,
    global_keys: HashMap<GlobalKey, ElementId>,
    root: Option<ElementId>,
    // errors, build count, last layout
}
```

State lives in the element node. A state method takes the state box out of
the node for the duration of the call, the same trick layout uses. For
`update_render_object` the render tree is moved out of the owner for the
call.

### setState without shared mutable cells

A `State` gets a typed, copyable `StateHandle<S> { element: ElementId }`
from `cx.handle()`. Callbacks are `Rc<dyn Fn(&mut EventCx<'_>)>`
(`Callback`, and `ValueCallback<T>` with a value). Inside one:

```rust
let handle = cx.handle();
GestureDetector::new().on_tap(move |ecx| { handle.set_state(ecx, |s| s.count += 1); })
```

`set_state` looks the element up in the arena, downcasts the state, runs the
closure and marks the element dirty. A handle to an unmounted element is a
no-op that returns false. Calling it while that state is building records
`BuildError::SetStateDuringBuild`. `StateHandle` takes any `OwnerContext`
(`BuildOwner`, `BuildCx`, `EventCx`, `WidgetTester`). No
`Rc<RefCell<State>>` anywhere.

### Reconciliation

`BuildOwner::build_scope` rebuilds dirty elements in depth order, then
unmounts elements removed during the build, children before parents
(Flutter's `buildScope` plus `finalizeTree`). `set_root` and `clear_root`
run a build scope too. Child reconciliation follows Flutter's `updateChild`
and the keyed `updateChildren` list diff: same type and key updates in
place, otherwise deactivate and inflate. A `GlobalKey` element removed in
one place and inflated in another during the same build is moved, not
rebuilt (`_retakeInactiveElement`). Render-object elements attach their
render object under the nearest render-object ancestor with
`insert_child_after(parent, child, previous_sibling_render)`, which is
exactly Flutter's slot model. Component elements in between are
transparent.

`InheritedWidget`: `cx.depend_on::<T>() -> Option<Rc<T>>` records a
dependency, `cx.get_inherited::<T>()` reads without one. When an inherited
widget updates and `update_should_notify` is true, its dependents are
marked dirty and get `did_change_dependencies`.

### Frame pipeline

`BuildOwner::pump(constraints) -> FrameOutput { display_list, size }` runs
`build_scope` -> layout (`flush_layout` when the root and constraints are
unchanged) -> `flush_paint`. All phases run even when an earlier one
reports an error. The shell encodes the display list to a scene.
`molt_widgets` has a headless test harness (`testing::WidgetTester`: pump a
widget, find by type or key, tap at a position or on an element, read
render sizes, rects and state) that needs no GPU.

Widget library so far: the M4 render objects as widgets (`Container`,
`Padding`, `Align`, `Center`, `SizedBox`, `Row`, `Column`, `Flex`,
`Expanded`, `Flexible`, `Spacer`, `Stack`, `Positioned`, `IndexedStack`,
`Wrap`, the clips, `Opacity`, `Transform`, `RotatedBox`, `FittedBox`,
`AspectRatio`, `IntrinsicWidth`/`Height`, `Offstage`, the overflow boxes,
`IgnorePointer`, `AbsorbPointer`, `RepaintBoundary`, ...), `Builder`,
`StatefulBuilder`, and the input widgets below.

### Input (pointers, focus, keys)

The `BuildOwner` owns the input state; widgets only register into it, so
nothing input-related lives in shared cells.

- Pointers: `BuildOwner::handle_pointer_event(PointerEvent)` hit tests on
  down (and pan-zoom start), collects `Listener` callbacks and the
  recognizers of `RawGestureDetector`/`GestureDetector` along the hit path
  deepest first, each with its global-to-local transform (computed in
  `geometry.rs` from the transforming render objects, since hit test
  entries carry no transform), and feeds `GestureSystem`. Gesture events
  come back as `(RecognizerId, GestureEvent)` and run the detector's
  callbacks with an `EventCx`. Recognizers are kept per element in the
  owner (matched by type across rebuilds) and disposed when the element
  unmounts; their final events are delivered after the build scope.
  `advance_time(now)` fires gesture timers, `next_gesture_deadline()` says
  when the next is due. A mouse tracker diffs the `MouseRegion`s under the
  mouse after every pointer event and every frame (exit deepest first,
  enter outermost first, then hover) and resolves `mouse_cursor()`.
- Focus: Flutter's `FocusManager`/`FocusNode`/`FocusScopeNode` as a
  `Tree<FocusId, FocusNodeData>` in the owner, handled by copyable
  `FocusHandle`s. `Focus` (and `FocusScope`, `FocusTraversalGroup`,
  `Shortcuts`, which build one) attach their node under the nearest
  enclosing node on every build. Focus requests are applied after the
  input event or the build scope, with `on_focus_change` callbacks and
  rebuilds. Unmounting detaches nodes with Flutter's
  `previouslyFocusedChild` rule. Traversal: reading order (left to right
  only) and widget order policies, groups, next/previous (closed loop) and
  directional focus.
- Keys: `BuildOwner::handle_key_event(KeyEvent)` updates the held keys
  (`HardwareKeyboard`) and bubbles the event from the primary focus up
  through `on_key_event` handlers (`Handled` stops, `SkipRemainingHandlers`
  stops unhandled). `Shortcuts` maps activators to intents (typed by
  `TypeId`) and invokes the nearest `Actions` action from the primary
  focus; `DefaultKeyboardActions` installs Flutter's `WidgetsApp` defaults.

### Tickers (decided, not in code yet)

No shared mutable animation controllers. A `State` owns its
`AnimationController` as a plain field. The framework calls
`State::on_tick(elapsed)` on states with an active ticker, and the state
advances its controller there and changes itself as in `set_state`.
`BuildOwner::begin_frame(timestamp)` ticks the active states before the
build scope of the frame. `BuildOwner::has_active_tickers()` tells the
shell whether to schedule another frame.

## molt_shell (in progress)

`AppRunner` is the platform-free core: it owns the `BuildOwner`, turns
`AppEvent`s into widget callbacks and draws frames into a reusable
`vello::Scene`. `HeadlessApp` renders frames to RGBA8 offscreen.
`run_app` (feature `winit`, on by default) opens a window and presents on a
wgpu surface, and `run_or_screenshot` writes one frame to a PNG instead
when given `--screenshot <path>` or `MOLT_SCREENSHOT` (feature
`screenshot`). Platform pointer reports become `PointerEvent`s with a fresh
pointer id per contact (hover, added and removed for the mouse); key events
go to `handle_key_event`, window focus to `set_app_focused`. The runner
keeps the app clock (`set_time`): gesture timers fire from it, tickers get
it as the frame timestamp, and the window sleeps until `next_wakeup`.
`needs_frame` is true only when something is dirty or a ticker runs, so
input that changes nothing draws nothing. A `FontCollection` with the
bundled test fonts is installed at startup (`molt_text` has no system
fonts).

## molt_harness

`molt_harness` depends only on `vello` (plus `pollster` and `png`). Crates
that want visual tests take it as a dev-dependency.

- `GpuContext::new()` picks an adapter, falling back to a software adapter
  (lavapipe). No adapter is a hard error (`HarnessError::NoAdapter`), not a
  skipped test.
- `render_scene_to_rgba(scene, width, height) -> Vec<u8>` renders to an
  offscreen `Rgba8Unorm` texture with one shared context per process and
  reads it back, with row padding removed.
- `assert_matches_golden(name, rgba, width, height)`, `check_golden` and
  the `assert_golden!` macro, with optional `GoldenOptions`.
  `UPDATE_GOLDENS=1` rewrites goldens. On mismatch it writes
  `{name}.actual.png` and `{name}.diff.png` beside the golden.
- Goldens are generated on lavapipe. CI must use lavapipe too
  (`apt-get install -y mesa-vulkan-drivers libvulkan1`), so pixels are
  reproducible.

## Verification

```
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```
