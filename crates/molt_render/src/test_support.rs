//! Render objects and helpers used only by the unit tests.

use std::cell::Cell;
use std::rc::Rc;

use molt_core::{BoxConstraints, Color, Offset, Rect, Size};
use molt_paint::{DisplayList, DrawOp, Paint};

use crate::{LayoutCtx, PaintCtx, RenderId, RenderObject, RenderTree};

/// Shared count of `perform_layout` calls.
pub(crate) type Counter = Rc<Cell<usize>>;

/// A fresh counter at zero.
pub(crate) fn counter() -> Counter {
    Rc::new(Cell::new(0))
}

fn bump(counter: &Counter) {
    counter.set(counter.get() + 1);
}

/// A leaf that wants `preferred` and takes the closest allowed size.
#[derive(Debug)]
pub(crate) struct Fixed {
    pub(crate) preferred: Size,
    pub(crate) calls: Counter,
}

impl Fixed {
    pub(crate) fn new(preferred: Size, calls: Counter) -> Self {
        Self { preferred, calls }
    }
}

impl RenderObject for Fixed {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        bump(&self.calls);
        constraints.constrain(self.preferred)
    }
}

/// How a [`Wrapper`] derives its child's constraints.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ChildConstraints {
    /// The incoming constraints, unchanged.
    PassThrough,
    /// The incoming constraints with the minimums dropped.
    Loosen,
    /// Always exactly this size.
    Tight(Size),
}

/// A single-child parent that counts its layouts.
///
/// With `uses_size` it sizes itself to its child. Without, it lays the child
/// out with `layout_child_ignoring_size` and sizes itself to `fallback`.
#[derive(Debug)]
pub(crate) struct Wrapper {
    pub(crate) mode: ChildConstraints,
    pub(crate) uses_size: bool,
    pub(crate) offset: Offset,
    pub(crate) fallback: Size,
    pub(crate) calls: Counter,
}

impl Wrapper {
    fn with(mode: ChildConstraints, calls: Counter) -> Self {
        Self {
            mode,
            uses_size: true,
            offset: Offset::ZERO,
            fallback: Size::ZERO,
            calls,
        }
    }

    pub(crate) fn pass_through(calls: Counter) -> Self {
        Self::with(ChildConstraints::PassThrough, calls)
    }

    pub(crate) fn loosen(calls: Counter) -> Self {
        Self::with(ChildConstraints::Loosen, calls)
    }

    pub(crate) fn tight(size: Size, calls: Counter) -> Self {
        Self::with(ChildConstraints::Tight(size), calls)
    }

    pub(crate) fn ignoring_size(mut self, fallback: Size) -> Self {
        self.uses_size = false;
        self.fallback = fallback;
        self
    }
}

impl RenderObject for Wrapper {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        bump(&self.calls);
        let Some(child) = ctx.child() else {
            return constraints.constrain(self.fallback);
        };
        let child_constraints = match self.mode {
            ChildConstraints::PassThrough => constraints,
            ChildConstraints::Loosen => constraints.loosen(),
            ChildConstraints::Tight(size) => BoxConstraints::tight(size),
        };
        ctx.position_child(child, self.offset);
        if self.uses_size {
            let size = ctx.layout_child(child, child_constraints);
            assert_eq!(ctx.child_size(child), size);
            assert_eq!(ctx.child_offset(child), self.offset);
            constraints.constrain(size)
        } else {
            ctx.layout_child_ignoring_size(child, child_constraints);
            constraints.constrain(self.fallback)
        }
    }
}

/// Stacks its children vertically, each with unbounded height and the
/// incoming maximum width. With `reverse`, walks the children from the last
/// one, so the last child ends up on top.
#[derive(Debug)]
pub(crate) struct Column {
    pub(crate) reverse: bool,
    pub(crate) calls: Counter,
}

impl Column {
    pub(crate) fn new(calls: Counter) -> Self {
        Self {
            reverse: false,
            calls,
        }
    }
}

impl RenderObject for Column {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        bump(&self.calls);
        let child_constraints = BoxConstraints::new(0.0, constraints.max_width, 0.0, f64::INFINITY);
        let mut next = if self.reverse {
            ctx.last_child()
        } else {
            ctx.first_child()
        };
        let mut y = 0.0;
        let mut width: f64 = 0.0;
        while let Some(child) = next {
            let size = ctx.layout_child(child, child_constraints);
            ctx.position_child(child, Offset::new(0.0, y));
            y += size.height;
            width = width.max(size.width);
            next = if self.reverse {
                ctx.prev_sibling(child)
            } else {
                ctx.next_sibling(child)
            };
        }
        constraints.constrain(Size::new(width, y))
    }
}

/// Returns `size` whatever the constraints say.
#[derive(Debug)]
pub(crate) struct BadSize {
    pub(crate) size: Size,
}

impl RenderObject for BadSize {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, _constraints: BoxConstraints) -> Size {
        self.size
    }
}

/// Lays out (and positions, and reads) `target` with `child_constraints`,
/// whether or not it is a child, then lays out its real children normally.
#[derive(Debug)]
pub(crate) struct Rogue {
    pub(crate) target: RenderId,
    pub(crate) child_constraints: BoxConstraints,
}

impl RenderObject for Rogue {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        ctx.layout_child(self.target, self.child_constraints);
        for child in ctx.children() {
            if child != self.target {
                ctx.layout_child(child, constraints.loosen());
            }
        }
        constraints.smallest()
    }
}

/// A configurable box for paint and hit testing tests.
///
/// With a child it passes the constraints through and takes the child's
/// size, without one it takes the allowed size closest to `preferred`.
/// Paints a `color` rect over its area (when not empty), then its children,
/// counting `paint` calls. `boundary` makes it a repaint boundary, `opaque`
/// makes `hit_test_self` true.
#[derive(Debug)]
pub(crate) struct Probe {
    pub(crate) preferred: Size,
    pub(crate) color: Color,
    pub(crate) boundary: bool,
    pub(crate) opaque: bool,
    pub(crate) paints: Counter,
}

impl Probe {
    pub(crate) fn new(preferred: Size, color: Color, paints: Counter) -> Self {
        Self {
            preferred,
            color,
            boundary: false,
            opaque: true,
            paints,
        }
    }

    pub(crate) fn boundary(mut self) -> Self {
        self.boundary = true;
        self
    }

    pub(crate) fn transparent(mut self) -> Self {
        self.opaque = false;
        self
    }
}

impl RenderObject for Probe {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        match ctx.child() {
            Some(child) => {
                let size = ctx.layout_child(child, constraints);
                ctx.position_child(child, Offset::ZERO);
                size
            }
            None => constraints.constrain(self.preferred),
        }
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        bump(&self.paints);
        let size = ctx.size();
        if !size.is_empty() {
            ctx.canvas()
                .draw_rect(Rect::from_origin_size(offset, size), &Paint::fill(self.color));
        }
        ctx.paint_children(offset);
    }

    fn is_repaint_boundary(&self) -> bool {
        self.boundary
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        self.opaque
    }
}

/// Lays every child out with loosened constraints at offset zero, so they
/// overlap, and sizes itself to the largest one.
#[derive(Debug, Default)]
pub(crate) struct Stack;

impl RenderObject for Stack {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let mut size = Size::ZERO;
        for child in ctx.children() {
            let s = ctx.layout_child(child, constraints.loosen());
            ctx.position_child(child, Offset::ZERO);
            size = Size::new(size.width.max(s.width), size.height.max(s.height));
        }
        constraints.constrain(size)
    }
}

/// A fixed-size node that paints `target` with `paint_child`, whether or not
/// it is a child, then its real children (which it never lays out).
#[derive(Debug)]
pub(crate) struct PaintRogue {
    pub(crate) target: RenderId,
}

impl RenderObject for PaintRogue {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.constrain(Size::new(10.0, 10.0))
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        ctx.paint_child(self.target, offset);
        ctx.paint_children(offset);
    }
}

/// A fill rect op, for building expected display lists.
pub(crate) fn fill(rect: Rect, color: Color) -> DrawOp {
    DrawOp::DrawRect {
        rect,
        paint: Paint::fill(color),
    }
}

/// Inlines every nested display list, applying the translations in effect,
/// and returns only the drawing ops, in absolute coordinates. Panics on
/// anything but translations and rects, which is all these tests produce.
pub(crate) fn flatten(list: &DisplayList) -> Vec<DrawOp> {
    fn walk(list: &DisplayList, base: Offset, out: &mut Vec<DrawOp>) {
        let mut current = base;
        let mut saved = Vec::new();
        for op in list.ops() {
            match op {
                DrawOp::Save => saved.push(current),
                DrawOp::Restore => current = saved.pop().expect("unbalanced restore"),
                DrawOp::Transform(t) => {
                    current += t.is_translation().expect("only translations are expected");
                }
                DrawOp::DrawRect { rect, paint } => out.push(DrawOp::DrawRect {
                    rect: rect.shift(current),
                    paint: *paint,
                }),
                DrawOp::DrawDisplayList(inner) => walk(inner, current, out),
                other => panic!("unexpected op {other:?}"),
            }
        }
        assert!(saved.is_empty(), "unbalanced save");
    }
    let mut out = Vec::new();
    walk(list, Offset::ZERO, &mut out);
    out
}

/// Checks every link invariant of the arena, plus that every child's
/// recorded boundary is consistent with its parent's.
pub(crate) fn assert_consistent(t: &RenderTree) {
    for (key, _) in t.tree.iter() {
        let forward: Vec<RenderId> = t.children(key).collect();
        let mut backward: Vec<RenderId> = t.children(key).rev().collect();
        backward.reverse();
        assert_eq!(forward, backward, "forward and backward child lists disagree");
        assert_eq!(forward.len(), t.child_count(key));
        assert_eq!(t.first_child(key), forward.first().copied());
        assert_eq!(t.last_child(key), forward.last().copied());
        for (i, child) in forward.iter().enumerate() {
            assert_eq!(t.parent(*child), Some(key));
            assert_eq!(t.prev_sibling(*child), i.checked_sub(1).map(|j| forward[j]));
            assert_eq!(t.next_sibling(*child), forward.get(i + 1).copied());
        }
        if t.parent(key).is_none() {
            assert_eq!(t.prev_sibling(key), None);
            assert_eq!(t.next_sibling(key), None);
        }
        // A clean node that is not its own boundary shares its parent's.
        if let Some(parent) = t.parent(key)
            && !t.needs_layout(key)
            && !t.needs_layout(parent)
            && !t.is_relayout_boundary(key)
            && t.relayout_boundary(key).is_some()
        {
            assert_eq!(t.relayout_boundary(key), t.relayout_boundary(parent));
        }
        assert!(t.tree.get(key).is_some_and(|n| n.object.is_some()));
    }
    let reachable: usize = t.tree.roots().map(|r| t.tree.descendants(r).count()).sum();
    assert_eq!(reachable, t.len(), "every node belongs to exactly one tree");
}
