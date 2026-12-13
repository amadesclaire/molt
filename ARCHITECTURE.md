# molt architecture

molt is a ground-up Rust port of Flutter's UI architecture. This file is the
contract between crates. Change it in the same commit as any change to a
crate boundary or a core protocol.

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
molt_core      geometry, Color, BoxConstraints, Affine, Tree<K, T>
   ^
molt_paint     backend-neutral display list: Paint, Path, Canvas, DisplayList
   ^
molt_render    RenderTree, layout protocol, paint protocol, hit testing, render objects
   ^
molt_vello     DisplayList -> vello::Scene            (depends on core + paint only)

molt_harness   headless wgpu + vello renderer, PNG goldens (dev-dependency of the others)
```

Dependencies only point up this list. `molt_render` must never depend on
`vello` or `wgpu`. This matches Flutter, where `rendering` depends on
`painting` and render objects paint themselves through a canvas.

Planned later crates, in order: `molt_text` (parley), `molt_widgets`
(widget/element/state layer), `molt_scheduler` + `molt_animation`,
`molt_gestures`, `molt_shell` (winit window and event loop), `molt_material`.

## molt_core

- `Offset`, `Size`, `Rect`, `Radius`, `RRect`, `EdgeInsets`, `Axis`.
- `BoxConstraints` with Flutter's full helper set.
- `Color`: straight-alpha sRGB, `f32` components.
- `Affine`: 2D affine transform, `[a, b, c, d, e, f]` mapping
  `(x, y) -> (a*x + c*y + e, b*x + d*y + f)`. Flutter uses a 4x4 matrix. molt
  is 2D-only for now, so perspective transforms are out of scope.
- `tree::Tree<K, T>`: arena forest with an intrusive child list. `append_child`,
  `insert_child_after`, `detach`, `reparent`, `move_child_after`, `remove`,
  `remove_subtree`. Every mutation validates first, so a refused call changes
  nothing. Cycles and double parents are refused with `TreeError`.

## molt_paint

A recorded list of drawing commands. Pure data: `Debug + Clone + PartialEq`,
so paint output can be asserted in plain unit tests with no GPU.

- `Paint { color, style: PaintStyle::{Fill, Stroke}, stroke_width, anti_alias }`.
- `Path`: `move_to`, `line_to`, `quad_to`, `cubic_to`, `close`, plus
  `add_rect`, `add_rrect`, `add_oval`. Stored as `Vec<PathEl>`.
- `DrawOp` enum: `Save`, `Restore`, `Transform(Affine)`, `ClipRect`,
  `ClipRRect`, `ClipPath`, `SaveLayer { bounds, opacity }`, `DrawRect`,
  `DrawRRect`, `DrawOval`, `DrawLine`, `DrawPath`, `DrawDisplayList`.
- `Canvas`: the recorder. Methods mirror Flutter's `Canvas` (`save`,
  `restore`, `translate`, `scale`, `rotate`, `transform`, `clip_rect`,
  `draw_rect`, ...). `restore` with nothing saved is ignored, as in Flutter.
  `finish()` closes any open saves and returns a `DisplayList`.
- `DisplayList { ops }` with `ops()` and a conservative `bounds()`.

Text and images are added to `DrawOp` when `molt_text` lands.

## molt_render

### Storage

```rust
slotmap::new_key_type! { pub struct RenderId; }

pub struct RenderTree {
    tree: Tree<RenderId, RenderNode>,
    // dirty lists, root
}

struct RenderNode {
    object: Option<Box<dyn RenderObject>>, // None only while this node is running layout or paint
    size: Size,
    offset: Offset,                        // position in the parent's coordinates, written by the parent
    constraints: Option<BoxConstraints>,   // constraints of the last layout
    needs_layout: bool,
    relayout_boundary: Option<RenderId>,
    // later: parent_data: Option<Box<dyn Any>>, needs_paint, layer handles
}
```

Heterogeneous render objects are `Box<dyn RenderObject>`. The trait is open,
so users can write their own. Typed access goes through
`tree.object::<T>(id)` and `tree.update::<T>(id, |obj| ...)`, using trait
upcasting to `dyn Any`. `update` marks the node as needing layout, which is
what Flutter's property setters do.

Geometry (`size`, `offset`) lives in the node, not in the object, so the tree
can read it without downcasting. Flutter keeps the child offset in
`BoxParentData`. Here it is the `offset` field. Extra per-child data that a
parent needs (flex factor, stack positioning) goes in `parent_data`.

### Layout protocol

Constraints go down, sizes come up, and the parent sets the child's position.

```rust
pub trait RenderObject: Any + Debug {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size;
}
```

`LayoutCtx` holds `&mut RenderTree` and the id of the node being laid out:

- `child()`, `first_child()`, `next_sibling(c)`, `child_count()`, `children() -> Vec<RenderId>`
- `layout_child(child, constraints) -> Size`. The parent depends on the size.
- `layout_child_ignoring_size(child, constraints)`. The parent does not
  depend on the size, which makes the child a relayout boundary.
- `position_child(child, offset)`, `child_size(child)`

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

Incremental layout, as in Flutter:

- `layout_child` returns the cached size when the child is clean and the
  constraints are unchanged.
- A node is a relayout boundary when it has no parent, its constraints are
  tight, or its parent ignores its size.
- `mark_needs_layout(id)` walks up to the nearest relayout boundary and puts
  it on the dirty list. Tree mutations call it for the affected parents.
- `flush_layout()` lays out dirty boundaries, shallowest first.

### Parent data

`RenderNode.parent_data: Option<Box<dyn Any>>` holds what a parent needs to
know about one child, such as a flex factor or stack positioning. It belongs
to the child slot: it is cleared when the child leaves its parent and kept
when the child is only reordered.

- `tree.set_parent_data(child, data)` stores it and marks the parent dirty.
- `tree.parent_data::<T>(child)` and `ctx.child_parent_data::<T>(child)` read it.

### Paint protocol

```rust
fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) { ctx.paint_children(offset) }
```

`offset` is this node's origin in the canvas's current coordinate space, the
same convention as Flutter's `paint(context, offset)`. A parent paints a
child with `ctx.paint_child(child, offset + child_offset)`.

`PaintCtx` holds `&RenderTree`, `&mut Canvas` and the current id. Paint takes
`&self` and a shared tree borrow, so nothing is taken out of the arena.
It offers `canvas()`, `size()`, `children()`, `child_offset(c)`,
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
until the shell exists.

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

### Intrinsic sizes, dry layout and baselines

`min/max_intrinsic_width(height)` and `min/max_intrinsic_height(width)` plus
`dry_layout(constraints)`. Objects answer through `&self` and an
`IntrinsicCtx`. The tree entry points take `&mut RenderTree` so they can cache
answers per node and lend services out for the pass.

## molt_vello

One public function plus helpers: `fn encode(list: &DisplayList, scene: &mut vello::Scene, transform: Affine)`.
Uses `vello::kurbo` and `vello::peniko` re-exports. Never add `wgpu`,
`kurbo` or `peniko` as direct dependencies, so versions cannot drift from
the ones vello pins.

Encoding rules: keep a stack of `(transform, open layer count)` frames. `Save`
pushes a frame. `Transform` multiplies the top transform. Each clip pushes a
vello clip layer and bumps the top frame's count. `SaveLayer` pushes a frame
and an alpha layer. `Restore` pops the layers its frame opened, then the
frame. `DrawDisplayList` recurses with the current transform.

## molt_text (M5)

Depends on `molt_core`, `molt_paint` and `parley`. `molt_paint` owns the
plain-data glyph types (`FontBlob { data: Arc<[u8]>, index }`, `GlyphRun`,
`DrawOp::DrawGlyphRun`) so the display list stays independent of the shaping
library. `molt_text` owns `TextStyle`, `TextSpan`, `FontCollection` and
`Paragraph` (layout to a max width, metrics, line boxes, hit position to
text offset and back, `paint(canvas, offset)`). `RenderParagraph` lives in
`molt_render` behind a small `TextLayout` trait object, so `molt_render` does
not depend on parley. A bundled open-licensed font keeps goldens stable.

## molt_widgets (M6)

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

Users implement one of four traits, never `AnyWidget` directly:

```rust
trait StatelessWidget: 'static { fn build(&self, cx: &mut BuildCx<'_>) -> Widget; }

trait StatefulWidget: 'static {
    type State: State<Self>;
    fn create_state(&self) -> Self::State;
}
trait State<W>: 'static {
    fn init_state(&mut self, _w: &W, _cx: &mut BuildCx<'_>) {}
    fn did_update_widget(&mut self, _old: &W, _new: &W) {}
    fn did_change_dependencies(&mut self, _cx: &mut BuildCx<'_>) {}
    fn build(&mut self, w: &W, cx: &mut BuildCx<'_>) -> Widget;
    fn dispose(&mut self) {}
}

trait InheritedWidget: 'static {
    fn child(&self) -> &Widget;
    fn update_should_notify(&self, old: &Self) -> bool;
}

trait RenderObjectWidget: 'static {
    type Render: RenderObject;
    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> Self::Render;
    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut Self::Render);
    fn children(&self) -> Children<'_>;          // None, One(&Widget), Many(&[Widget])
    fn parent_data(&self) -> Option<..> { None } // for Expanded, Positioned
}
```

Conversion to the `Widget` handle is `IntoWidget<Marker>` with one blanket
impl per trait and a distinct marker type each, so a type that implements
exactly one of the four traits converts with `.into_widget()` and child
parameters can take `impl IntoWidget<M>`. Keys are an optional
`Key` (`ValueKey`, `UniqueKey`, later `GlobalKey`) on the handle.
`can_update(old, new)` is "same concrete type and equal key".

### Elements

```rust
slotmap::new_key_type! { pub struct ElementId; }

struct ElementNode {
    widget: Widget,
    kind: ElementKind,          // Stateless | Stateful { state: Option<Box<dyn AnyState>> }
                                // | Inherited { dependents } | Render { render: RenderId }
    dirty: bool,
    depth: usize,
    inherited: Option<Rc<InheritedMap>>,  // TypeId -> ElementId, shared down the tree
    dependencies: SmallSet<ElementId>,
}

pub struct BuildOwner {
    elements: Tree<ElementId, ElementNode>,
    render: RenderTree,
    dirty: Vec<ElementId>,
    root: Option<ElementId>,
}
```

State lives in the element node. `build` takes the state box out of the node
for the duration of the call, the same trick layout uses.

### setState without shared mutable cells

A `State` gets a typed, copyable `StateHandle<S> { element: ElementId }`
from `cx.handle()`. Callbacks are `Rc<dyn Fn(&mut EventCx<'_>)>`. Inside one:

```rust
let handle = cx.handle();
Button::new("+", move |ecx| handle.set_state(ecx, |s| s.count += 1))
```

`set_state` looks the element up in the arena, downcasts the state, runs the
closure and marks the element dirty. A handle to an unmounted element is a
no-op that returns false. No `Rc<RefCell<State>>` anywhere.

### Reconciliation

`BuildOwner::build_scope` rebuilds dirty elements in depth order. Child
reconciliation follows Flutter's `updateChild` and the keyed
`updateChildren` list diff: same type and key updates in place, otherwise
unmount and inflate. Render-object elements attach their render object under
the nearest render-object ancestor with `insert_child_after(parent, child,
previous_sibling_render)`, which is exactly Flutter's slot model.

`InheritedWidget`: `cx.depend_on::<T>() -> Option<Rc<T>>` records a
dependency. When an inherited widget updates and `update_should_notify`
is true, its dependents are marked dirty.

### Frame pipeline

`build_scope` -> `flush_layout` -> `flush_paint` -> encode to a scene.
`molt_widgets` has a headless test harness (`WidgetTester`: pump a widget,
find by type or key, tap at a position, read render sizes) that needs no GPU.

## molt_harness

`molt_harness` depends only on `vello`. Crates that want visual tests take it
as a dev-dependency.

- `GpuContext::new()` picks an adapter, falling back to a software adapter
  (lavapipe). No adapter is a hard error, not a skipped test.
- `render_scene_to_rgba(scene, width, height) -> Vec<u8>` renders to an
  offscreen `Rgba8Unorm` texture and reads it back, with row padding removed.
- `assert_matches_golden(name, rgba, width, height)` and the
  `assert_golden!` macro. `UPDATE_GOLDENS=1` rewrites goldens. On mismatch it
  writes `{name}.actual.png` and `{name}.diff.png` beside the golden.
- Goldens are generated on lavapipe. CI must use lavapipe too
  (`apt-get install -y mesa-vulkan-drivers`), so pixels are reproducible.

## Verification

```
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```
