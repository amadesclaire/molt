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
   ^
molt_harness   headless wgpu + vello renderer, PNG goldens (dev/test tool, depends on all)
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

### Paint protocol (next milestone)

`fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset)`, where `PaintCtx`
wraps a `molt_paint::Canvas` and offers `paint_child(child, offset)`.
`RenderTree::paint(root) -> DisplayList`. Repaint boundaries and a retained
layer tree come after the first visual milestone.

### Hit testing (next milestone)

`fn hit_test(&self, ctx: &HitTestCtx<'_>, result: &mut HitTestResult, position: Offset) -> bool`,
children tested front to back (last child first), positions in local
coordinates.

## molt_vello

One public function plus helpers: `fn encode(list: &DisplayList, scene: &mut vello::Scene, transform: Affine)`.
Uses `vello::kurbo` and `vello::peniko` re-exports. Never add `wgpu`,
`kurbo` or `peniko` as direct dependencies, so versions cannot drift from
the ones vello pins.

## molt_harness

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
