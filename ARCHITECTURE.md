# molt architecture

molt is a ground-up Rust port of Flutter's UI architecture. This file is the
contract between crates. Change it in the same commit as any change to a
crate boundary or a core protocol.

Sections marked "decided, not in code yet" describe agreed design that has
not landed. Sections marked "in progress" describe code that exists but is
still being built. Everything else describes the code as it is.

## Rules that apply everywhere

- No `unsafe`. No `unwrap`/`expect` outside tests. Clippy pedantic is on and
  CI runs with `-D warnings`.
- No `Rc<RefCell<T>>` or `Arc<Mutex<T>>` for tree nodes. Every tree is a
  `molt_core::tree::Tree<K, T>` and every link is a typed `slotmap` key.
- No shared mutable objects in the widget layer either. Where Flutter hands
  out a mutable object (a `FocusNode`, a `ScrollController`, an
  `AnimationController`, an `OverlayState`), molt keeps the state in the
  owner or in a `State`, and hands out a `Copy` id that the owner resolves
  when it is used. See "The handle pattern" under `molt_widgets`.
- All coordinates are `f64` logical pixels.
- Names follow Flutter where a direct counterpart exists (`BoxConstraints`,
  `EdgeInsets`, `RenderPadding`, `perform_layout`), in Rust casing.
- Public items have doc comments. Fallible operations return `Result` with a
  crate-local error enum that implements `std::error::Error` by hand.
- Each crate has unit tests next to the code. Anything visual also gets a
  golden test through `molt_harness`.

## Crates and dependency direction

```
molt_core        geometry, Color, BoxConstraints, Affine, scroll directions, Tree<K, T>
   ^
   +-- molt_paint      backend-neutral display list: Paint, Shader, Image, Path, Canvas, DisplayList   (core)
   +-- molt_semantics  accessibility data model: builder, compiler, SemanticsOwner, updates         (core)
   +-- molt_animation  controllers, curves, tweens, simulations                                     (core)
   +-- molt_gestures   pointer events, gesture arena, recognizers, GestureSystem                    (core)
   +-- molt_scroll     scroll physics, scroll simulations, ScrollPosition                           (core, animation)
   +-- molt_image      image decoding, resizing, ImageCache                                         (core, paint, image, gif)

molt_render      RenderTree, box and sliver layout, paint, hit testing,       (core, paint, semantics)
   ^             intrinsics, baselines, semantics, built-in render objects
   |
   +-- molt_text      parley shaping, Paragraph, RenderParagraph,            (core, paint, render, parley,
   |                  editing model, RenderEditable                           unicode-segmentation)
   |
molt_widgets     widget, element and state layer, BuildOwner, scheduler,      (core, paint, render, text,
   ^             input, focus, scrolling, semantics, images, overlays,         animation, gestures, scroll,
   |             navigation, heroes, text editing                              semantics, image)
   +-- molt_material  Material 3 theme and components                         (core, paint, render, text,
   |                                                                           animation, gestures, widgets)
   +-- molt_shell     AppRunner, headless renderer, winit window,             (core, paint, render, text,
                      AccessKit bridge, clipboard, system fonts                gestures, semantics, widgets,
                                                                               vello; winit, accesskit,
                                                                               arboard behind features)

molt_vello       DisplayList -> vello::Scene                                  (core, paint, vello)
molt_harness     headless wgpu + vello renderer, PNG goldens                  (vello only; dev-dependency of the others)
```

Dependencies only point up the graph. `molt_render` must never depend on
`vello`, `wgpu` or `parley`. This matches Flutter, where `rendering` depends
on `painting` and render objects paint themselves through a canvas. Text
plugs into the render tree from above: `RenderParagraph` lives in
`molt_text`, which depends on `molt_render`, not the other way round.

The leaf crates under `molt_core` (`molt_semantics`, `molt_animation`,
`molt_gestures`, `molt_scroll`, `molt_image`) know nothing about the render
tree or widgets. Each is plain data and logic driven by its owner, so it is
tested on its own.

`molt_widgets` depends on `molt_image` for the `Image` widget; `molt_image`
sits below `molt_widgets`, so the dependency direction holds.
`molt_material` and `molt_shell` take `molt_vello`, `molt_harness` and each
other only as dev-dependencies, for goldens and examples.

## molt_core

- `Offset`, `Size`, `Rect`, `Radius`, `RRect`, `EdgeInsets`, `Axis`.
- `BorderRadius`, `EdgeInsetsDirectional`.
- `Alignment`, `AlignmentDirectional`, `TextDirection`, `BoxFit` with
  `apply_box_fit` and `FittedSizes`.
- Flex, stack and clip settings: `MainAxisAlignment`, `MainAxisSize`,
  `CrossAxisAlignment`, `VerticalDirection`, `FlexFit`, `StackFit`, `Clip`.
- Scrolling directions shared by the render tree and the scroll crate:
  `AxisDirection`, `GrowthDirection`, `ScrollDirection`.
- `BoxConstraints` with Flutter's full helper set.
- `Color`: straight-alpha sRGB, `f32` components.
- `Affine`: 2D affine transform, `[a, b, c, d, e, f]` mapping
  `(x, y) -> (a*x + c*y + e, b*x + d*y + f)`. Flutter uses a 4x4 matrix. molt
  is 2D-only for now, so perspective transforms are out of scope.
- `lerp` on the geometry and color types that Flutter interpolates
  (`Offset`, `Size`, `Rect`, `Radius`, `RRect`, `EdgeInsets`,
  `BorderRadius`, `Alignment`, `BoxConstraints`, `Color`, ...).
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
- Image painting, Flutter's `paintImage`: `paint_image(canvas, rect, image,
  &ImagePaintOptions)` fits (`BoxFit`), aligns, tiles (`ImageRepeat`),
  nine-patches (`center_slice`), flips, fades and tints an image into a
  box. `ColorFilter::mode(color, blend_mode)` is Flutter's
  `ColorFilter.mode`, painted as the image plus a blended rectangle inside a
  layer. `DecorationImage` is the same set as a `BoxDecoration` field.
  `image_tile_rects` and `nine_patch_rects` expose the geometry.
- `Path`: `move_to`, `line_to`, `quad_to`, `cubic_to`, `close`, plus
  `add_rect`, `add_rrect`, `add_oval`, `add_circle`, `add_arc`, `transform`
  and `bounds()`. Stored as `Vec<PathEl>` with a `PathFillType::{NonZero,
  EvenOdd}` (default `NonZero`). `contains(point)` and `winding_number`
  hit test with the fill type, `length` and `point_at` measure, and
  `as_rect`, `as_rrect` and `as_oval` recognize paths that are exactly one
  of those shapes, so backends can draw them as such.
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
  `draw_image_rect`, `draw_display_list`, ...). `restore` with nothing
  saved is ignored, as in Flutter. `finish()` closes any open saves and
  returns a `DisplayList`.
- `DisplayList { ops }` with `ops()` and a conservative `bounds()`.
- `shadow_layers(bounds, color, elevation)`: the model behind
  `draw_shadow`. Flutter asks Skia for a physically based shadow of the
  path. molt draws an ambient layer (the bounds, blur sigma `elevation / 4`)
  and a spot layer (moved down by `elevation / 2`, sigma `elevation / 2`).
  A backend draws each layer in the path's own shape when the path is a
  rectangle, rounded rectangle or oval, so a circle casts a round shadow,
  and as the blurred bounding box for any other path. The light does not
  move with the shape, and opaque and transparent occluders are drawn the
  same.
- `BoxDecoration` (color, `GradientSpec` gradient, background blend mode,
  border, radius, box shadows, shape, `DecorationImage`) paints through a
  `Canvas`. `BoxShadow` blur is a real Gaussian blur through
  `mask_blur_sigma`.
- Interpolation for animated decorations: `BorderSide::lerp`,
  `Border::lerp`, `BoxShadow::lerp` and `lerp_list`, `BoxDecoration::lerp`,
  `Gradient::lerp`, `GradientSpec::lerp`, `ColorStop::lerp_stops`.
- Glyph types are plain data here (`FontBlob { data: Arc<[u8]>, index }`,
  `Glyph`, `GlyphRun`), so the display list stays independent of the
  shaping library. `DrawGlyphRun` honors the paint's color or shader, blend
  mode and stroke style. Mask blur does not apply to glyphs.

## molt_render

### Storage

```rust
slotmap::new_key_type! { pub struct RenderId; }

pub struct RenderTree {
    tree: Tree<RenderId, RenderNode>,
    // root, dirty list, first layout error, services,
    // semantics dirty flag, semantics root transform, last semantics error
}

struct RenderNode {
    object: Option<Box<dyn RenderObject>>,     // None only while this node is running layout
    size: Size,
    offset: Offset,                            // position in the parent's coordinates, written by the parent
    constraints: Option<BoxConstraints>,       // last box layout; None if last laid out as a sliver
    sliver_constraints: Option<SliverConstraints>, // last sliver layout; None if last laid out as a box
    sliver_geometry: SliverGeometry,
    needs_layout: bool,
    relayout_boundary: Option<RenderId>,
    parent_data: Option<Box<dyn Any>>,
    needs_paint: bool,
    paint_cache: Option<Arc<DisplayList>>,     // repaint boundaries and the flush_paint root
    intrinsic_cache: IntrinsicCache,
}
```

Heterogeneous render objects are `Box<dyn RenderObject>`. The trait is open,
so users can write their own. Typed access goes through
`tree.object::<T>(id)` and three update entry points, using trait upcasting
to `dyn Any`:

- `tree.update::<T>(id, |obj| ...)` marks the node as needing layout and
  paint, which is what Flutter's property setters do.
- `tree.update_paint_only::<T>(id, |obj| ...)` marks paint only, for
  properties such as a color.
- `tree.update_with::<T>(id, |obj| -> Dirty)` marks what the closure
  returns: `Dirty::None`, `Dirty::Paint` or `Dirty::Layout`. Use it for
  setters that compare the old and new value.

All three return false for a stale id or a type mismatch.
`update_semantics_only` is the fourth, for properties that only change
semantics (see "Semantics").

Geometry (`size`, `offset`) lives in the node, not in the object, so the tree
can read it without downcasting. Flutter keeps the child offset in
`BoxParentData`. Here it is the `offset` field. Extra per-child data that a
parent needs (flex factor, stack positioning, sliver index) goes in
`parent_data`.

`RenderTree::debug_dump(root)` prints a subtree's layout state.

### Layout protocol

Constraints go down, sizes come up, and the parent sets the child's position.

```rust
pub trait RenderObject: Any + Debug {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size;
    // sliver layout, paint, hit testing, intrinsics, dry layout, baselines,
    // semantics and the child paint transform have defaults
}
```

`LayoutCtx` holds `&mut RenderTree` and the id of the node being laid out:

- `child()`, `first_child()`, `last_child()`, `next_sibling(c)`,
  `prev_sibling(c)`, `child_count()`, `children() -> Vec<RenderId>`
- `layout_child(child, constraints) -> Size`. The parent depends on the size.
- `layout_child_ignoring_size(child, constraints)`. The parent does not
  depend on the size, which makes the child a relayout boundary.
- `layout_sliver_child(child, sliver_constraints) -> SliverGeometry` and
  `child_sliver_geometry(child)` (see "Slivers")
- `position_child(child, offset)`, `child_size(child)`, `child_offset(child)`
- `child_parent_data::<T>(child)`, `child_parent_data_mut::<T>(child)`
- `child_min/max_intrinsic_width/height`, `child_dry_layout`,
  `child_baseline` (the parent then depends on the child)
- `service::<T>()`, `service_mut::<T>()`
- `report(error)` and `report_wrong_protocol()`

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
- a returned sliver geometry must be valid for its constraints
- `layout_child` may only be called on a direct child of the current node
- a box parent must lay out box children and a sliver parent sliver
  children (`LayoutError::WrongProtocol`)
- `RenderTree::layout` may only be called on a node without a parent

Incremental layout, as in Flutter:

- `layout_child` returns the cached size when the child is clean and the
  constraints are unchanged. `layout_sliver_child` does the same with the
  geometry.
- A node is a relayout boundary when it has no parent, its constraints are
  tight, or its parent ignores its size. A sliver is never a relayout
  boundary.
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
- `tree.update_parent_data::<T>(child, |d| ...)` changes it in place and
  marks the parent dirty only if it changed.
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
`child_offset(c)`, the sliver constraints and geometry,
`child_parent_data::<T>(c)`, `service::<T>()`, `tree()`,
`paint_child(c, offset)` and `paint_children(offset)`. Any `save` an object
leaves open is restored by the tree.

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
node, such as the font collection, the sliver child requests or the layer
links, live in a typed map on the tree (`tree.insert_service::<T>(value)`,
`ctx.service_mut::<T>()`). This replaces the global singletons and shared
handles Flutter uses.

### Transforms

`RenderObject::child_paint_transform(ctx, child) -> Affine` is the one
transform hook, Flutter's `applyPaintTransform`: the transform from the
child's coordinates to the parent's, as used when painting it. The default
is a translation by the child's offset, which matches the default `paint`
and also viewports and slivers. Objects that paint a child through a canvas
transform (`RenderTransform`, `RenderRotatedBox`, `RenderFittedBox`,
`RenderFractionalTranslation`, `RenderFollowerLayer`) return that transform
times the translation.

Everything that needs a transform reads it: `tree.child_paint_transform`,
`tree.transform_to_ancestor(id, ancestor)`, `local_to_global`,
`global_to_local`, `global_rect(id)`, hit testing, semantics and the debug
dump.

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

Every entry also carries the transform from the root's coordinates to the
node's, like Flutter's `HitTestEntry.transform`, read with
`result.transform(index)` or `transform_of(id)`. `ctx.hit_test_child`
treats the step to a child as the translation between the two positions
(exact for offsets, scroll offsets and translations), and
`ctx.hit_test_child_with_paint_transform` takes the full transform, which
the built-in transforming objects use. `RenderClipPath` hit tests with
`Path::contains`.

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

Every built-in box render object implements intrinsics and dry layout.
Single child pass-through objects share the helpers in `objects::proxy`,
like Flutter's `RenderProxyBoxMixin`. Viewports answer dry layout only;
their intrinsic sizes are the trait's default zero (Flutter's viewports
assert instead).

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
box render object reports its baseline.

`RenderFlex` supports `CrossAxisAlignment::Baseline` in a horizontal flex,
with an optional `text_baseline` (Alphabetic when `None`). There is no dry
baseline yet (Flutter's `getDryBaseline`), so intrinsics and dry layout
treat baseline alignment as start alignment.

### Slivers

Scrolling uses the same tree and the same `RenderObject` trait, with a
second layout protocol beside the box one, as Flutter's `RenderSliver`
does. There is no separate sliver tree and no second trait. A sliver
implements `perform_sliver_layout(ctx, constraints: SliverConstraints) ->
SliverGeometry` and `hit_test_sliver`, and gives `perform_layout` a body
that calls `ctx.report_wrong_protocol()`. Which protocol a node is laid out
with is decided by its parent: `layout_child` or `layout_sliver_child`.
`LayoutProtocol::{Box, Sliver}` names the two.

- `SliverConstraints` and `SliverGeometry` are Flutter's fields
  (`scroll_offset`, `remaining_paint_extent`, `cache_origin`,
  `remaining_cache_extent`, `overlap`, `axis_direction`,
  `growth_direction`, ...; `scroll_extent`, `paint_extent`,
  `layout_extent`, `max_paint_extent`, `hit_test_extent`,
  `scroll_offset_correction`, `cache_extent`,
  `max_scroll_obstruction_extent`, ...).
- Coordinates inside a sliver are physical, like everywhere else in molt.
  A sliver's node size is the region it paints, and its children are
  positioned relative to that region's top left corner, so the generic
  paint and hit testing code works unchanged.
  `SliverConstraints::sliver_position` and `physical_position` convert to
  and from Flutter's main axis and cross axis positions for
  `hit_test_sliver`.
- Viewports: `RenderViewport` (with Flutter's `center` and `anchor`: the
  slivers from the center on grow forward from scroll offset zero, the ones
  before it grow in reverse, so `min_scroll_extent` can be negative),
  `RenderShrinkWrappingViewport` (forward only) and
  `RenderSingleChildViewport` (a box child, for `SingleChildScrollView`).
  The scroll offset is a plain number on the viewport, set from above like
  any other property. After layout the viewport exposes its scroll extents
  and any correction it applied to the offset. Scroll physics, controllers
  and position bookkeeping live in `molt_scroll` and `molt_widgets`, not in
  the render tree.
- Slivers: `RenderSliverToBoxAdapter`, `RenderSliverPadding`,
  `RenderSliverList`, `RenderSliverFixedExtentList`, `RenderSliverGrid`
  (`SliverGridDelegate`, `SliverGridLayout`, `SliverGridGeometry`),
  `RenderSliverFillViewport`, `RenderSliverFillRemaining`,
  `RenderSliverOpacity`, `RenderSliverIgnorePointer`,
  `RenderSliverOffstage`, and `RenderSliverPersistentHeader` with a
  `PersistentHeaderMode` (scrolling, pinned, floating, floating and
  pinned). A pinned header reports `max_scroll_obstruction_extent` and
  paints over the following slivers, which get it as `overlap`.

Lazy children without re-entrancy: Flutter's sliver lists call back into
the element tree in the middle of layout to build children. molt does not.
A lazy sliver lays out the children it has and records a `ChildRequest`
(the needed index range, the children to remove, whether it reached the
end) in the `SliverChildRequests` service, an outbox on the tree. The
widget layer drains the outbox after layout, builds or removes children
(each with `SliverMultiBoxParentData::new(index)`), and lays out again,
until no requests remain. A sliver records nothing when it already holds
exactly what it needs, so the loop ends.

Keep-alive: a child whose `SliverMultiBoxParentData::keep_alive` is set is
not listed for removal when it leaves the needed range. It stays attached
but is not laid out, painted, hit tested or visited for semantics until its
index is needed again: the counterpart of Flutter's keep-alive bucket.

### Layer links

`RenderLeaderLayer` and `RenderFollowerLayer` are Flutter's
`CompositedTransformTarget` and `CompositedTransformFollower` without
compositing layers. The leader registers under its `LayerLink` in the
tree's `LayerLinks` service during layout. The follower's
`child_paint_transform` is `inverse(follower to global) * (leader to
global) * translate(link offset)`, read straight from the laid-out tree, so
there is no one-frame lag and paint order does not matter. `flush_paint`
first marks followers whose link transform changed since they were last
painted, so a follower inside a clean repaint boundary still moves with its
leader. Nesting deeper than `MAX_FOLLOWER_NESTING` is treated as unlinked.

### Semantics

The render tree describes itself to `molt_semantics` as plain data, the
render half of Flutter's `flushSemantics`. Hooks on `RenderObject`, all
with defaults that make an object transparent:

- `describe_semantics_configuration(&mut SemanticsConfiguration)`
- `semantics_clip(size)` and `paint_clip(size)` (Flutter's
  `describeSemanticsClip` and `describeApproximatePaintClip`)
- `excludes_semantics_of_descendants()`
- `visit_children_for_semantics(ctx, visit)`: children in paint order,
  leaving out what is not painted (offstage children, hidden indexed stack
  children, slivers outside the cache area, dormant kept-alive children)
- `semantic_child_count(ctx)` for scrollables' child counts
- the transform comes from `child_paint_transform` (through the
  compatibility method `semantics_child_transform`)

`tree.build_semantics(root, root_transform) -> SemanticsInput` walks the
tree with its own stack and streams one `SemanticsElement` per render
object into a `SemanticsTreeBuilder`, keyed by `semantics_key(id)` (the
`RenderId`'s ffi value), so platform node ids stay stable.
`tree.flush_semantics(&mut SemanticsOwner) -> Option<SemanticsUpdate>` is
the per-frame path. Semantics cost nothing until it is called. Every change
that marks paint also clears one "semantics clean" flag on the tree;
semantics-only changes go through `update_semantics_only` or
`mark_needs_semantics_update`. A flush rebuilds the whole input when the
flag is cleared and does nothing otherwise, and the `SemanticsOwner` diffs
the result so the update holds only what changed.
`semantics_action_target` maps an `ActionDispatch` back to a render object.

The annotating objects are `RenderSemanticsAnnotations`,
`RenderMergeSemantics`, `RenderExcludeSemantics`, `RenderBlockSemantics`
and `RenderIndexedSemantics`. Viewports add scroll actions and their
scroll position.

### Built-in render objects

Box objects in `molt_render::objects`: `RenderConstrainedBox`,
`RenderPadding`, `RenderColoredBox`, `RenderDecoratedBox`
(`DecorationPosition`), `RenderPositionedBox` (align and center),
`RenderLimitedBox`, `RenderAspectRatio`, `RenderFractionallySizedBox`,
`RenderConstrainedOverflowBox`, `RenderSizedOverflowBox`, `RenderOffstage`,
`RenderIntrinsicWidth`, `RenderIntrinsicHeight`, `RenderFlex`
(`FlexParentData`), `RenderWrap`, `RenderStack` and `RenderIndexedStack`
(`StackParentData`), `RenderClipRect`, `RenderClipRRect`, `RenderClipOval`,
`RenderClipPath` (`PathClipper`), `RenderOpacity`, `RenderTransform`,
`RenderRotatedBox`, `RenderFractionalTranslation`, `RenderFittedBox`,
`RenderRepaintBoundary`, `RenderIgnorePointer`, `RenderAbsorbPointer`,
`RenderImage`, `RenderLeaderLayer`, `RenderFollowerLayer`, the semantics
objects, and the viewports and slivers above. `RenderParagraph` and
`RenderEditable` are in `molt_text`. Widget-specific render objects
(custom paint, custom layouts, mouse regions, overlays) are in
`molt_widgets` and `molt_material`.

`RenderImage` is Flutter's `RenderImage` behind `RawImage`: it sizes itself
by the image size, `scale` and optional `width`/`height`, and paints with
`paint_image` (fit, alignment, repeat, center slice, opacity, color filter,
filter quality, mirroring for right-to-left). `set_image` with
`update_with` repaints without relayout when the new image has the same
size.

## molt_vello

`encode(list: &DisplayList, scene: &mut vello::Scene, transform: molt_core::Affine)`
plays a list with a temporary encoder. `SceneEncoder` does the same and
caches fonts (by `FontBlob::id`) and images (by `Image::id`) across calls;
keep one per window. Public conversion helpers: `to_kurbo_affine`,
`to_kurbo_rect`, `to_kurbo_point`, `to_kurbo_rrect`, `to_bez_path`,
`to_peniko_color`, `to_peniko_fill`, `to_peniko_blend`,
`to_peniko_gradient`, `decal_clip`, `arc_path`, `to_image_quality`.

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

Paint mapping: fills use the nonzero rule, except paths, which use their
`PathFillType` for drawing and clipping. Strokes use width, cap, join and
miter limit, and a zero width is a one device pixel hairline. Gradients
become peniko gradient brushes scaled by the paint color's alpha. Glyph
runs take the paint's brush (color or gradient), blend mode and stroke
style (outlined text). Images become image brushes (`FilterQuality::None`
nearest, `Low` and `Medium` bilinear, `High` bicubic). `DrawPaint` fills a
huge rectangle limited by the clips.

Known approximations, documented in `crates/molt_vello/src/lib.rs`:

- Blur: vello's only blur is a blurred rounded rectangle. A blurred fill is
  exact for rectangles, rounded rectangles with one circular radius, and
  circles. Rounded rectangles with mixed or elliptical corners use the
  average radius, and ovals that are not circles become a blurred stadium.
  A path that is a rectangle, rounded rectangle or oval, and a full-turn
  arc, are blurred as that shape. Other paths, partial arcs and `DRRect`s
  become their blurred bounding box. The blur uses the paint color, or the
  average stop color of a gradient. Blurred strokes, lines, glyphs and
  images are drawn sharp.
- Blend modes: a non-`SrcOver` draw is wrapped in a vello blend layer
  clipped to the shape's bounding box. Modes that change the destination
  where the source is transparent (`Clear`, `Src`, `SrcIn`, `DstIn`,
  `SrcOut`, `DstATop`, `Modulate`) are rewritten for single draws as one or
  two passes that leave the destination alone outside the shape. `Clear`,
  `Src` and `DstIn` are exact. `SrcIn`, `SrcOut` and `DstATop` draw the
  opaque source and then scale by its alpha: exact for opaque sources and
  inside the shape for translucent ones, off by at most a quarter of
  `1 - alpha` on anti-aliased edges. `Modulate` does the same with multiply
  and is exact over opaque and transparent backdrops; over a translucent
  backdrop its color comes out too light (alpha stays exact). Images count
  as opaque in these rewrites. A `SaveLayer` uses the mode as it is
  (`Modulate` as multiply, which only matches where both are opaque). A
  blend inside a clip sees only what was drawn inside that clip
  (vello#1198).
- Glyphs: color glyphs (COLR and bitmap emoji) use the brush only as their
  foreground color, as vello does. Mask blur on glyphs is ignored.
- Decal gradients: peniko has no decal mode. The gradient pads and the draw
  is clipped to the area where the gradient is in range (`decal_clip`).
  Where there is no such area, the ramp gets transparent end stops instead.
- `DrawShadow` draws each layer of `shadow_layers` in the path's shape when
  the path is a rectangle, rounded rectangle or oval (same rules as a
  blurred fill), and as the blurred bounding box for any other path.
- `Paint::anti_alias` is ignored; vello always anti-aliases.
- `FilterQuality::Medium` has no mipmaps.

## molt_text

Depends on `molt_core`, `molt_paint`, `molt_render`, `parley` (with its
system font discovery compiled out) and `unicode-segmentation` (grapheme
and word segments for editing without a layout). `molt_paint` owns the
plain-data glyph types, so the display list does not see parley.

- `TextStyle` (color, size, family and fallback families, weight, style,
  letter and word spacing, height and `TextLeadingDistribution`,
  decoration, decoration color, style and thickness, background color,
  `Shadow`s, `FontFeature`s, `FontVariation`s), merged down a `TextSpan`
  tree, with `TextStyle::lerp` and `apply` (`TextStyleApply`).
  `TextDecoration` values combine (`TextDecoration::combine`), so one style
  can underline and strike through at once. `TextDecorationStyle::{Solid,
  Double, Dotted, Dashed, Wavy}`; dotted and dashed are rows of small
  rectangles and wavy is a stroked curve, so the paint layer needs no dash
  support. Shadows paint as blurred, offset copies of the glyph runs, all
  before any glyph (Flutter paints each run's shadows just before it).
- `TextSpan::placeholder(PlaceholderSpan)`: an inline box of given
  dimensions and `PlaceholderAlignment`, held in the text as
  `PLACEHOLDER_CHAR`.
- `ParagraphStyle`: alignment, direction, `max_lines`, `ellipsis`,
  `StrutStyle`, `TextHeightBehavior` and `TextWidthBasis`. The ellipsis
  follows SkParagraph: the last line gets it when more text follows or the
  line is too wide, cut at a grapheme boundary.
- `FontCollection`: only registered fonts are used, never the machine's, so
  layout is deterministic. A collection has a default family and fallback
  families tried after a style's own. The default `test-fonts` feature
  bundles Noto Sans Regular and Bold (`FontCollection::with_test_fonts`)
  and Noto Sans Hebrew (`test_fonts::HEBREW`, for right-to-left tests),
  all under the SIL Open Font License 1.1 (`assets/fonts/OFL.txt`,
  `assets/fonts/OFL-NotoSansHebrew.txt`). A COLR test font under Apache 2.0
  is used by tests only. Windowed apps load system fonts through
  `molt_shell`.
- `Paragraph`: layout to a max width (or a min and max width), metrics,
  intrinsic widths, baselines, line metrics, hit position to text offset
  and back, caret rects, boxes for a range, word boundaries, placeholder
  boxes, and `paint(canvas, offset)` as positioned glyph runs plus
  decorations, shadows and backgrounds. Text offsets are UTF-8 byte
  offsets.
- `RenderParagraph`: a `RenderObject` showing a `ParagraphConfig` (span,
  base style, align, direction, soft wrap, `TextOverflow`, max lines, text
  scale factor), with strut, height behavior and width basis in
  `ParagraphLayoutOptions` (`set_layout_options`). Its render children are
  laid out in the span's placeholders, in order, as Flutter's
  `RenderParagraph` does for `WidgetSpan`s. It reads fonts from the tree's
  `FontCollection` service, which the app must insert before the first
  layout; without it the paragraph is an empty box and `missing_fonts()`
  is true. It implements intrinsics, dry layout and both baselines.
  Updates go through `RenderParagraph::update_in(tree, id, config)`, which
  compares and marks layout, paint only, or nothing
  (`RenderParagraphChange`). `TextOverflow::Fade` fades the end edge (or
  the bottom, for too many lines) with a gradient drawn with
  `BlendMode::DstIn` inside a layer.

### Editing model

The data and operations behind Flutter's `EditableText`, with no widgets:

- `TextEditingValue` (text, `TextSelection`, composing `TextRange`) and
  `TextEditingDelta`, with grapheme and word helpers
  (`next_grapheme_boundary`, `previous_word_start`, ...) and UTF-8/UTF-16
  offset conversion.
- `TextEditor`: the editing operations behind Flutter's default text
  editing intents on a value: moves by character, word, line, paragraph and
  document (logical and visual, up and down), deletes, word, line and full
  selection, copy, cut and paste, composing and commits, deltas, and undo
  and redo. It uses an `EditingLayout` for the visual queries. `Paragraph` and `RenderEditable`
  implement `EditingLayout`.
- Input formatters: `TextInputFormatter`, `FilteringTextInputFormatter`,
  `LengthLimitingTextInputFormatter` with `MaxLengthEnforcement`, applied
  by `format_edit_update`.
- `UndoHistory`, with Flutter's `UNDO_THROTTLE`.
- `RenderEditable`: Flutter's editable text render object, a leaf showing
  an `EditableConfig` (text, style, alignment, direction, scale, min and
  max lines, obscuring, composing range, cursor width, read only) with a
  caret, a selection highlight and its own scroll offset. Updates go through
  `RenderEditableChange` like `RenderParagraph`.

## molt_animation

A port of Flutter's `animation` and `physics` libraries as plain values: no
scheduler, no listeners, no shared state. The owner of an
`AnimationController` calls `tick(frame_time: Duration)` and reads the
returned `TickResult`. Also `Curve` and the presets in `curves`, `Lerp`,
`Tween`, `TweenSequence`, `Animatable`, `CurvedAnimation`,
`AnimationStatus`, and the `Simulation`s (spring, friction, gravity,
clamped, scroll spring). Simulation times are `f64` seconds.

## molt_gestures

A port of Flutter's `gestures` library as plain data and logic: pointer
events, `VelocityTracker`, `GestureArenaManager` (operations return
`ArenaOutcome`s instead of calling members back), recognizers (tap, double
tap, long press, vertical, horizontal and pan drag, scale, eager) and
`GestureSystem`, Flutter's `GestureBinding`, `PointerRouter` and arena
owner in one struct. The owner feeds it hit-test results (with each
target's global-to-local transform, `pointer_down_transformed`), events and
the clock, and it returns `(RecognizerId, GestureEvent)` pairs in the order
Flutter would invoke the callbacks. `next_deadline` says when a timer (long
press, double tap) is due. `molt_widgets` owns one `GestureSystem` in its
`BuildOwner`. Not ported: Flutter's `averageBoundaryPointers` (drag) and
`trackpadScrollCausesScale` (scale).

## molt_scroll

A port of Flutter's scroll physics, scroll simulations and scroll position,
with no widgets and no render tree.

- `ScrollMetrics` and `FixedScrollMetrics`: range, offset and viewport.
- `ScrollPhysics` and its implementations (`ClampingScrollPhysics`,
  `BouncingScrollPhysics`, `PageScrollPhysics`,
  `FixedExtentScrollPhysics`, `NeverScrollableScrollPhysics`,
  `AlwaysScrollableScrollPhysics`, `RangeMaintainingScrollPhysics`),
  chained through parents as in Flutter.
- `ClampingScrollSimulation` and `BouncingScrollSimulation` on
  `molt_animation`'s `Simulation`.
- `ScrollPosition`: an owned state machine that takes drag, wheel and
  programmatic input (`jump_to`, `animate_to`, `correct_by`) plus frame
  ticks, and queues `ScrollNotification`s.
- Page arithmetic (`page_from_pixels`, `PageMetrics`) and scrollbar
  geometry (`scrollbar_geometry`) as pure functions.

Nothing reads a clock. A ballistic or driven activity starts its own clock
at zero, and `ScrollPosition::tick(dt)` advances it, so the same calls
produce the same pixels bit for bit. The owner feeds viewport and content
dimensions during layout, input as it arrives and a tick per frame while
`is_animating`, then copies `pixels` to the viewport and drains
`take_notifications`.

## molt_semantics

The accessibility data model, a port of Flutter's semantics layer and
`dart:ui`'s `SemanticsFlag`, `SemanticsAction` and `SemanticsUpdate`. It
does not know about the render tree.

Builder contract: a producer pushes one `SemanticsElement` per source
object (a `SourceKey`, bounds, transform to the parent, paint and semantics
clips, a `SemanticsConfiguration`, and whether descendants are excluded)
into a `SemanticsTreeBuilder` in paint order, with `push`/`pop` for
elements with children and `leaf` for those without. `finish()` returns a
`SemanticsInput` or a `SemanticsBuildError` for an unbalanced stream.

`SemanticsOwner::update(&input)` recompiles the whole tree from the input
every time, the way Flutter's `flushSemantics` does: configs without a
boundary merge into the nearest annotated ancestor, incompatible ones
become their own nodes, `explicit_child_nodes`, merge, exclude and block
are honored, and clipped nodes are marked hidden or dropped. Nodes are
matched to the previous tree by `SourceKey`, so platform `NodeId`s stay
stable. `SemanticsOwner::flush()` returns a `SemanticsUpdate` with only the
nodes that changed since the last flush, as plain data. Actions from the
platform are resolved with `perform_action(node, action, args)` to an
`ActionDispatch` naming the source key; no callbacks are stored.

## molt_image

Image decoding, resizing and caching, synchronous and pure Rust.

- `decode(bytes)` turns PNG, JPEG, GIF, WebP and BMP into a `DecodedImage`:
  one or more `Frame`s of straight-alpha RGBA8 `molt_paint::Image`s with
  frame delays, a `LoopCount` and the `ImageFormat`. EXIF orientation is
  applied. Malformed data returns an `ImageError`, never a panic.
  `MAX_DECODED_BYTES` bounds the output.
- `decode_resized` decodes and scales down, Flutter's `cacheWidth` and
  `cacheHeight`. `resize` is an exact area average in linear light.
- `peek_size` reads the size from the headers only.
- `ImageCache`: least recently used out, within Flutter's default limits of
  1000 entries and 100 MiB.
- `ImageSource`: bytes in memory or a file, loaded synchronously.

`DecodedImage` is `Send + Sync`, so `molt_widgets::image` decodes files and
large images on the owner's worker thread (`BuildOwner::spawn_async`) and
shares decoded images through `BuildOwner::image_cache`.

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
    fn did_update_widget_with_cx(&mut self, old: &W, new: &W, cx: &mut BuildCx<'_>) { /* calls did_update_widget */ }
    fn on_tick(&mut self, _w: &W, _cx: &mut BuildCx<'_>, _elapsed: Duration) {}
    fn did_change_dependencies(&mut self, _cx: &mut BuildCx<'_>) {}
    fn build(&mut self, w: &W, cx: &mut BuildCx<'_>) -> Widget;
    fn deactivate(&mut self) {}
    fn activate(&mut self) {}
    fn dispose(&mut self) {}
    fn wants_keep_alive(&self) -> bool { false }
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
    fn should_apply(&self, current: Option<&Self::Data>) -> bool { /* differs */ }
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
it with `RenderTree::set_parent_data`, only when `should_apply` says so
(by default, when it differs from what is stored). A render object that
ends up without a parent data widget above it has its parent data cleared.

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
    tickers: HashMap<ElementId, TickerEntry>,
    input: InputState,          // GestureSystem, listeners, recognizers, mouse tracker
    focus: FocusManager,        // focus tree, held keys
    scroll: ScrollRegistry,     // scrollables, lazy slivers, controllers
    semantics_handlers: HashMap<ElementId, SemanticsHandlers>,
    hooks: FrameHooks,          // post-build callbacks, after-layout hooks
    scheduler: FrameScheduler,  // transient, persistent and post-frame callbacks
    async_work: AsyncWork,      // worker-thread jobs and completions
    heroes: HeroRegistry,       // hero transitions waiting for layout and in flight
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
let handle = cx.handle::<Self>();
GestureDetector::new().on_tap(move |ecx| { handle.set_state(ecx, |s| s.count += 1); })
```

`set_state` looks the element up in the arena, downcasts the state, runs the
closure and marks the element dirty. `read` reads without marking. A handle
to an unmounted element is a no-op that returns false. Calling it while
that state is building records `BuildError::SetStateDuringBuild`.
`StateHandle` takes any `OwnerContext` (`BuildOwner`, `BuildCx`,
`EventCx`, `WidgetTester`). No `Rc<RefCell<State>>` anywhere.

### The handle pattern

Every piece of long-lived mutable state has exactly one owner: the
`BuildOwner` (focus nodes, recognizers, text editing values, the services)
or a `State` (a scroll position, an overlay's entries, a navigator's route
stack, an animation controller). Everything else holds a `Copy` id and goes
through an `OwnerContext` to use it:

| Handle | Resolves to |
|---|---|
| `StateHandle<S>` | the state of one element |
| `FocusHandle` | a node of the owner's focus tree |
| `ScrollController`, `ScrollableHandle`, `PageController` | the `ScrollPosition` in the attached `ScrollableState`s |
| `OverlayHandle` | the entries in an `OverlayState` |
| `OverlayPortalController` | an `OverlayPortal`'s shown flag |
| `NavigatorHandle` | the route stack in a `NavigatorState` |
| `TextEditingController` | a `TextEditingValue` and undo history in an owner service |

A handle to something that went away is a no-op that returns false or
`None`. Handles created through `BuildCx` (`create_focus_node`,
`create_text_editing_controller`) belong to the element that made them and
are released when it unmounts.

### Reconciliation

`BuildOwner::build_scope` rebuilds dirty elements in depth order, then
unmounts elements removed during the build, children before parents
(Flutter's `buildScope` plus `finalizeTree`), then runs the post-build
callbacks (`add_post_build_callback`), whose rebuilds happen in the same
scope. `set_root` and
`clear_root` run a build scope too. Child reconciliation follows Flutter's
`updateChild` and the keyed `updateChildren` list diff: same type and key
updates in place, otherwise deactivate and inflate. A `GlobalKey` element
removed in one place and inflated in another during the same build is
moved, not rebuilt (`_retakeInactiveElement`). Render-object elements
attach their render object under the nearest render-object ancestor with
`insert_child_after(parent, child, previous_sibling_render)`, which is
exactly Flutter's slot model. Component elements in between are
transparent.

`InheritedWidget`: `cx.depend_on::<T>() -> Option<Rc<T>>` records a
dependency, `cx.get_inherited::<T>()` reads without one. When an inherited
widget updates and `update_should_notify` is true, its dependents are
marked dirty and get `did_change_dependencies`.

Notifications bubble up the element tree as data:
`BuildOwner::dispatch_notification(element, notification)` calls every
`NotificationListener<N>` on the way to the root, nearest first, until one
returns true.

### Frame pipeline

Each frame moves through `SchedulerPhase` in Flutter's order:

- `BuildOwner::begin_frame(timestamp)` enters
  `SchedulerPhase::TransientCallbacks`: active tickers run in tree order
  (see "Tickers"), followed by one-shot transient callbacks registered with
  `schedule_frame_callback` (canceled via `cancel_frame_callback`) in
  registration order; callbacks scheduled during this phase wait for the
  next frame. It then enters `SchedulerPhase::MidFrameMicrotasks` to run
  post-tick callbacks (`run_after_ticks`) and deliver scroll notifications,
  then returns to `SchedulerPhase::Idle`.
- `BuildOwner::pump(constraints) -> Result<FrameOutput, FrameError>`
  (`FrameOutput { display_list, size }`) enters
  `SchedulerPhase::PersistentCallbacks`:

1. Finished worker-thread completions (`spawn_async`) are polled and scroll
   notifications queued since the last event are delivered.
2. Each round: `build_scope`; every scrollable's pixels are copied to its
   viewport; layout of the root render object (`flush_layout` when the
   root and constraints are unchanged); then the outboxes layout left
   behind: scroll positions take the new viewport and content extents,
   lazy slivers get the children they asked for through
   `SliverChildRequests`, layout builders get their new constraints
   through `LayoutBuilderRequests`, editable text scrolls its caret into
   view, after-layout hooks run (persistent headers and `AnimatedSize`
   read what layout produced), pending hero flights measure their rects,
   and scroll notifications are delivered. If any of that dirtied an
   element or a render object, another round runs.
3. After at most `MAX_LAYOUT_ROUNDS` (16) rounds, `flush_paint`. A frame
   cut off this way paints what it has and reports
   `FrameError::LayoutDidNotSettle`, and the next frame carries on. The
   mouse tracker checks the regions under the mouse.
4. Persistent frame callbacks (`add_persistent_frame_callback`, removed
   with `remove_persistent_frame_callback`) run in registration order; they
   do not schedule frames on their own.
5. `SchedulerPhase::PostFrameCallbacks`: one-shot callbacks registered with
   `add_post_frame_callback` run in registration order (callbacks added
   during this phase wait for the next frame), then the phase returns to
   `SchedulerPhase::Idle`.

A frame where nothing asks for more work runs one round.
`last_frame_layout_rounds()` reports how many the last frame took. All
phases run even when an earlier one reports an error.
`BuildOwner::needs_frame()` reports whether another frame is needed (dirty
elements, active tickers, or scheduled transient/post-frame callbacks).
Semantics are separate: `BuildOwner::flush_semantics(&mut SemanticsOwner)`
after `pump`. The shell encodes the display list to a scene.

`molt_widgets` has a headless test harness (`testing::WidgetTester`: pump a
widget, optionally with a `MediaQuery`, pump for a duration or until
settled, find by type, key or text, tap, long press, drag, fling, hover
and wheel at a position or on an element, send keys, scroll until visible,
read render sizes, rects, state and semantics, and perform semantics
actions) that needs no GPU.

### Widget library

- Box layout and painting: `Container`, `Padding`, `Align`, `Center`,
  `SizedBox`, `ConstrainedBox`, `LimitedBox`, `Row`, `Column`, `Flex`,
  `Expanded`, `Flexible`, `Spacer`, `Stack`, `Positioned`, `IndexedStack`,
  `Wrap`, `Table`, the clips, `Opacity`, `Transform`, `RotatedBox`,
  `FittedBox`, `FractionalTranslation`, `AspectRatio`,
  `IntrinsicWidth`/`Height`, `Offstage`, `Visibility`, the overflow boxes,
  `UnconstrainedBox`, `Baseline`, `ColoredBox`, `DecoratedBox`,
  `PhysicalModel`, `CustomPaint`, `CustomSingleChildLayout`,
  `CustomMultiChildLayout`, `IgnorePointer`, `AbsorbPointer`,
  `RepaintBoundary`, `SafeArea`, `Placeholder`, `Builder`,
  `StatefulBuilder`, `LayoutBuilder`, `OrientationBuilder`, `MediaQuery`,
  `Directionality`, `DefaultTargetPlatform`.
- Images: `Image` (`ImageProvider`, `ImageKey`, `precache_image`,
  worker-thread decoding via `spawn_async`, animated GIF/WebP/PNG),
  `RawImage`.
- Text: `Text`, `RichText`, `DefaultTextStyle`, `SelectableText`,
  `EditableText`.
- Animation: `AnimatedContainer`, `AnimatedOpacity`, `AnimatedAlign`,
  `AnimatedPadding`, `AnimatedPositioned`, `AnimatedRotation`,
  `AnimatedScale`, `AnimatedSlide`, `TweenAnimationBuilder`,
  `AnimatedSize`, `AnimatedCrossFade`, `AnimatedSwitcher`, and the
  `*Transition` widgets.
- Input: `Listener`, `MouseRegion`, `GestureDetector`,
  `RawGestureDetector`, `Draggable`, `LongPressDraggable`, `DragTarget`,
  `Dismissible`, `InteractiveViewer` (`TransformationController`), `Focus`,
  `FocusScope`, `FocusTraversalGroup`, `Shortcuts`, `CallbackShortcuts`,
  `Actions`, `FocusableActionDetector`.
- Scrolling: `Scrollable`, `ListView`, `GridView`, `CustomScrollView`,
  `SingleChildScrollView`, `PageView`, `AnimatedList`/`SliverAnimatedList`,
  `ReorderableListView`/`ReorderableList`/`SliverReorderableList`,
  `Scrollbar`, the viewports and slivers, `SliverPersistentHeader`,
  `KeepAlive`, `AutomaticKeepAlive`, `NotificationListener`,
  `ScrollConfiguration`.
- Semantics: `Semantics`, `MergeSemantics`, `ExcludeSemantics`,
  `BlockSemantics`, `IndexedSemantics`.
- Overlays and navigation: `Overlay`, `OverlayPortal`,
  `CompositedTransformTarget`/`Follower`, `Navigator`, `PageRoute`,
  `RawDialogRoute`, `PopupRoute`, `ModalBarrier`, `PopScope`, `Hero`,
  `HeroController`, `HeroControllerScope`.

### Tickers

No shared mutable animation controllers. A `State` owns its
`AnimationController` as a plain field, and the owner keeps a ticker entry
per element. While it is on, `BuildOwner::begin_frame(timestamp)` calls
`State::on_tick(widget, cx, elapsed)` once per frame, before the build
scope, with the time since the ticker's first frame. The state ticks its
controller, rebuilds itself through `cx` when the value changed, and stops
the ticker when it is done. Start and stop with `cx.start_ticker()` /
`cx.stop_ticker()` (in `init_state`, `did_update_widget_with_cx`, `build`
and `on_tick`) or `StateHandle::start_ticker` from an event callback. A
ticker stops for good when its element unmounts. States that only change at
known times (such as the caret blink) override `State::next_tick_after`,
which `BuildOwner::next_ticker_deadline()` exposes so the shell can sleep
until then; `BuildOwner::has_active_tickers()` tells the shell whether any
ticker is running. `ImplicitlyAnimatedWidget`, `TweenAnimationBuilder`, the
`Animated*` widgets, scrolling, the caret blink and route transitions all
build on this.

### Input (pointers, focus, keys)

The `BuildOwner` owns the input state; widgets only register into it, so
nothing input-related lives in shared cells.

- Pointers: `BuildOwner::handle_pointer_event(PointerEvent)` hit tests on
  down (and pan-zoom start), runs `Listener` callbacks along the hit path
  deepest first, then hands the recognizers of
  `RawGestureDetector`/`GestureDetector` along the path to the owner's
  `GestureSystem` with their global-to-local transforms. Move, up and
  cancel go to the kept path. Hover and scroll signals are hit tested
  afresh. Gesture events come back as `(RecognizerId, GestureEvent)` and
  run the detector's callbacks with an `EventCx`. Recognizers are kept per
  element in the owner (matched by type across rebuilds) and disposed when
  the element unmounts; their final events are delivered after the build
  scope. `advance_time(now)` fires gesture timers,
  `next_gesture_deadline()` says when the next is due. A mouse tracker
  diffs the `MouseRegion`s under the mouse after every pointer event and
  every frame (exit deepest first, enter outermost first, then hover) and
  resolves `mouse_cursor()`. Global rectangles (focus, text input, tests)
  come from `RenderTree::global_rect`, and recognizers' global-to-local
  transforms come from `HitTestResult::transform` (through
  `crates/molt_widgets/src/geometry.rs::hit_entry_transform`, falling back
  to a solved translation only for entries pushed outside a hit test), so
  `CompositedTransformFollower` and custom transforming render objects are
  honored the same way as the built-in ones.
- Focus: Flutter's `FocusManager`/`FocusNode`/`FocusScopeNode` as a
  `Tree<FocusId, FocusNodeData>` in the owner, handled by copyable
  `FocusHandle`s. `Focus` (and `FocusScope`, `FocusTraversalGroup`,
  `Shortcuts`, which build one) attach their node under the nearest
  enclosing node on every build. Focus requests are applied after the
  input event or the build scope, with `on_focus_change` callbacks and
  rebuilds. Unmounting detaches nodes with Flutter's
  `previouslyFocusedChild` rule. Traversal: reading order (left to right
  only) and widget order policies, groups, next/previous (a closed loop
  by default) and directional focus. `set_app_focused` tracks window focus.
- Keys: `BuildOwner::handle_key_event(KeyEvent)` updates the held keys
  (`HardwareKeyboard`) and bubbles the event from the primary focus up
  through `on_key_event` handlers (`Handled` stops, `SkipRemainingHandlers`
  stops unhandled). `Shortcuts` maps activators to intents (typed by
  `TypeId`) and invokes the nearest `Actions` action from the primary
  focus; `DefaultKeyboardActions` installs Flutter's `WidgetsApp` defaults
  and `DefaultTextEditingShortcuts` the editing shortcuts for the
  `TargetPlatform`.

### Scrolling

The `ScrollPosition` from `molt_scroll` is a plain field of a
`Scrollable`'s `ScrollableState`. Nothing else owns it: `ScrollController`
and `ScrollableHandle` are copyable ids the owner resolves to the attached
states (a controller with several attached reads the first and moves all).
Each frame:

1. Input (drags, wheel, keys, semantics actions, controllers) changes the
   position directly, without rebuilding. A ballistic or driven motion
   starts the state's ticker, and `on_tick` calls `ScrollPosition::tick`.
2. At the start of each layout round the pixels are copied to the
   viewport's offset with `update_with`.
3. After layout, a correction the viewport applied is fed back with
   `correct_by`, then the viewport and content extents are applied. If the
   physics move the position, the new pixels go back to the viewport and
   the frame runs another round.
4. Queued `ScrollNotification`s bubble up the element tree as data after
   every input event, the frame's ticks and layout.

Lazy lists (`SliverList`, `SliverFixedExtentList`, `SliverGrid` with a
`SliverChildDelegate`) answer the render tree's `SliverChildRequests` in
the pump loop. Children are keyed by their own key or their index.
`AutomaticKeepAlive`, which the delegates put around every child by
default, sets the sliver's `keep_alive` flag while any state below wants
it (`State::wants_keep_alive` or `cx.update_keep_alive`).

### Semantics

Semantics widgets build the render tree's annotating objects. Flutter's
`Semantics` takes callbacks that the semantics node calls; here a node
only names its source render object. Widgets register their action
callbacks with the owner per element, and
`BuildOwner::perform_semantics_action(&mut SemanticsOwner, node, action,
args)` maps the dispatch to the render object, then to its element, then to
the callback. `GestureDetector` registers tap and long press, `Text`
labels itself, editable text exposes its value and selection, and scroll
actions on a viewport node go to the enclosing `Scrollable` (80% of the
viewport per step).

### Overlays and navigation

- `Overlay` keeps its entries in its `OverlayState`; code edits them
  through an `OverlayHandle` from `Overlay::of(cx)`, in builds and in
  event callbacks. As in Flutter's `_Theater` (`RenderTheater`), entries
  from the topmost opaque one up are onstage; entries below are built only
  when they maintain state, and then laid out but not painted, hit tested
  or seen by semantics. `OverlayPortal` shows a child in the nearest
  overlay while its `OverlayPortalController` says so.
- `Navigator` is Flutter's Navigator 1.0 on a `NavigatorHandle`
  (`Navigator::of(cx)`): `push`, `push_named`, `push_replacement`,
  `push_and_remove_until`, `pop`, `pop_until`, `remove_route`, with named
  routes through `RouteFactory`, `NavigatorObserver`s, and `PopScope`.
  Every route is a modal route: a `ModalBarrier` entry and a page entry
  (transitions, an `Actions` that pops on `DismissIntent` when dismissible,
  a `FocusScope`) in the navigator's overlay. The navigator owns the
  routes' animation controllers and drives them from its ticker. Instead
  of a `Future`, a push takes an optional callback that gets the
  `RouteResult` when the route is popped. `PageRoute` takes a
  `PageTransition` (fade upwards or Cupertino-style values),
  `show_general_dialog` pushes a `RawDialogRoute`, and `PopupMenuLayout`
  positions popup menus. `Hero` flights run through a `HeroController`
  (`NavigatorObserver`, installed on a navigator or via
  `HeroControllerScope`), flying a shuttle in the navigator's overlay
  between matching hero tags using rects measured after layout. Not
  ported: the declarative `pages` API, `Router`, restoration and a
  built-in swipe-back gesture (and hero flights end immediately on a new
  push/pop instead of diverting mid-air, and do not look into nested
  navigators).

### Text editing and platform services

- `TextEditingController` is a copyable handle; the value and its undo
  history live in an owner service. A controller made with
  `cx.create_text_editing_controller()` belongs to the element that made
  it. Fields showing it rebuild when it changes through the handle; other
  listeners get callbacks.
- `EditableText` shows the controller's value in a `RenderEditable`. While
  focused it attaches to the `TextInput` service, blinks its caret with a
  ticker, types the text of key presses and input method commits, runs the
  editing shortcuts through its actions, and scrolls its caret into view.
  Every edit goes through one path: the `TextEditor` operation, the input
  formatters and max length, read-only refusal, the undo history, the
  rebuild, then `on_changed` and `on_selection_changed`. Pointer selection
  (tap, double tap word, triple tap line, drag) uses the gesture clock.
- `TextInput` is the link to the platform's input method, Flutter's
  `TextInput` and `TextInputConnection`, headless. A shell reads
  `BuildOwner::text_input_state()` after each frame (whether a field takes
  text, the caret rect in window coordinates, the input type) and sends
  input method events with `handle_text_input_event`. A key press with
  text inserts it unless something is composing or a control or meta
  modifier is held; an insertion that echoes the previous one from the
  other source is dropped, so a shell sends every event and never
  deduplicates.
- `ClipboardService` wraps a `Clipboard` implementation as an owner
  service. Without one, first use installs a `MemoryClipboard`.
- `MediaQuery` and `MediaQueryData` (size, device pixel ratio, padding,
  view insets, text scale factor, platform brightness). Nothing installs one on its
  own; a shell or app wraps its root (`MediaQueryData::from_view`).

## molt_material

A port of the core of Flutter's Material library, Material 3 only, on top
of `molt_widgets`:

- Theme: `ColorScheme` (including `from_seed`, through an HCT port of
  `material_color_utilities` in `hct`), `TextTheme`, `ThemeData` with
  component themes, `Theme`, `AnimatedTheme`, `IconTheme`, and
  `WidgetState`/`WidgetStateProperty` for state-dependent values.
- Surfaces and ink: `Material` (elevation shadow through `draw_shadow` on
  the shape's path in `paint_shape_shadow`, surface tint, `MaterialShape`,
  `MaterialInkController` via `Material::of`/`maybe_of`/`of_element`, and
  `InkFeature`/`InkFeaturePainter`) and `InkWell` with state layers and
  ripples. An `InkWell` registers an `InkFeature` on the nearest ancestor
  `Material` so highlights and ripples paint on that `Material`'s canvas
  beneath its children, clipped to its shape and transformed from the
  `InkWell`'s `reference_box` (falling back to painting behind its own
  child only when there is no `Material` ancestor).
- App shell, navigation and bars: `MaterialApp` (theme, text defaults,
  direction, keyboard wiring, `ScaffoldMessenger`, and a `Navigator` with
  named routes, `initial_route`, `on_generate_route`, `on_unknown_route`,
  `MaterialPageRoute` and `PageTransitionsTheme`), `Scaffold`, `AppBar`,
  `SliverAppBar`/`FlexibleSpaceBar`, `BottomAppBar`,
  `Drawer`/`NavigationDrawer`, `NavigationBar`, `NavigationRail`,
  `MaterialBanner`, and tabs (`TabController`, `DefaultTabController`,
  `Tab`, `TabBar`, `TabBarView`).
- Controls, inputs and forms: the buttons (`ElevatedButton`,
  `FilledButton`, `OutlinedButton`, `TextButton`, `IconButton`,
  `FloatingActionButton`, `SegmentedButton`) on a shared `ButtonStyle`,
  `Checkbox`, `Radio`, `Switch`,
  `CheckboxListTile`/`RadioListTile`/`SwitchListTile`, `Slider`,
  `RangeSlider`, `Card`, `Chip`, `Badge`, `Divider`/`VerticalDivider`,
  `ListTile`, `ExpansionTile`, `CircularProgressIndicator`,
  `LinearProgressIndicator`, `InputDecoration`/`InputDecorator`
  (`RenderInputDecorator`), `TextField` (with selection handles and
  floating/desktop selection toolbars), `Form`/`FormField`/`TextFormField`,
  `DropdownMenu`/`DropdownButton`/`DropdownButtonFormField`,
  `Autocomplete`, and `Icon` with a small built-in set of vector icons (no
  icon font; the set does not reproduce the Material Icons glyphs).
- Overlays and pickers: `Dialog`/`AlertDialog`/`SimpleDialog`/`show_dialog`,
  `PopupMenuButton`/`PopupMenuItem`/`CheckedPopupMenuItem`/`show_menu`,
  `Tooltip`, `SnackBar`/`ScaffoldMessenger`,
  `BottomSheet`/`show_modal_bottom_sheet`, and date/time pickers (`Date`,
  `TimeOfDay`, `CalendarDatePicker`, `DatePickerDialog`/`show_date_picker`,
  `TimePicker`/`TimePickerDialog`/`show_time_picker`).

Known divergences: `ColorScheme::from_seed` skips Flutter's `DynamicScheme`
contrast adjustments, the HCT solver is the older search one (not
bit-identical), `ThemeData` has no visual density, platform adaptation or
Cupertino override, `MaterialApp` treats `ThemeMode::System` as light and
does not install a default `HeroControllerScope`, and `BottomAppBar` omits
the docked-FAB notch.

## molt_shell

`AppRunner` is the platform-free core: it owns the `BuildOwner`, turns
`AppEvent`s into widget callbacks and draws frames into a reusable
`vello::Scene`. `HeadlessApp` adds an `OffscreenRenderer` and renders frames
to RGBA8. `run_app` (feature `winit`, on by default) opens a window and
presents on a wgpu surface through vello's surface blitter, and
`run_or_screenshot` writes one frame to a PNG instead when given
`--screenshot <path>` or `MOLT_SCREENSHOT` (feature `screenshot`).

- Input: platform pointer reports become `PointerEvent`s with a fresh
  pointer id per contact (hover, added and removed for the mouse), wheel
  and trackpad pan, pinch and rotation included; key events go to
  `handle_key_event`, window focus to `set_app_focused`, and the cursor
  follows `mouse_cursor()`.
- Clock: the runner keeps the app clock (`set_time`, on a monotonic clock
  in the window): gesture timers fire from it, tickers and scheduled frame
  callbacks get it as the frame timestamp, and the window sleeps until
  `next_wakeup` (the next gesture timer deadline). `needs_frame` is true
  only when the runner has pending changes or `BuildOwner::needs_frame()`
  is true (dirty elements, active tickers, or scheduled transient/post-frame
  callbacks), so input that changes nothing draws nothing.
- Fonts: a `FontCollection` with the bundled test fonts is installed at
  startup. With feature `system-fonts` the window also loads the
  platform's UI font (`SystemFonts`: a pure Rust scan of the standard font
  directories for well-known sans-serif families, by file name) and makes
  it the default family.
- Accessibility: semantics are off until `set_semantics_enabled`.
  `semantics_update()` flushes them and `perform_semantics_action` routes
  actions back. With feature `accesskit` the window turns semantics on when
  a screen reader connects and mirrors them through `accesskit_winit`.
  The conversion (`accessibility::AccessKitTree`, `semantics_action`) has
  no window types and is tested headless: a synthetic window root carries
  the scale factor, semantics node `n` is AccessKit node `n + 1`, and roles,
  states, names and actions are mapped from flags and configuration.
- Services and view wrapper: `ClipboardService` and `TextInput` are defined
  in `molt_widgets` (where `EditableText` uses them) and re-exported here;
  the shell provides the platform half (`SystemClipboard` through `arboard`
  in a window with feature `clipboard`, turning IME on/off and placing the
  candidate window from `TextInputState`, and delivering `AppEvent::Ime`
  events), plus `WindowHandle` (title, fullscreen and close requests, scale
  factor, size, `AppLifecycleState`), all reachable from callbacks through
  `cx.owner_mut().service_mut::<T>()` or the helpers `clipboard`,
  `text_input` and `window_handle`. `run_app`, `AppRunner::new_in_view` and
  `HeadlessApp::new_in_view` wrap the root in a `MediaQuery` built from the
  window and a `DefaultTargetPlatform` of the host (`ViewConfig`).
- `AppRunner::frame_stats()` times build, layout, paint, encode, render and
  semantics per frame (`FrameStats`), for a future performance overlay.

One window per app; multiple windows are not supported yet.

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
RUSTFLAGS="-D warnings" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```
