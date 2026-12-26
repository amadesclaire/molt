//! Pointer transforms come from the render tree's general hooks, so a
//! render object this crate has never heard of that scales its child still
//! gets local positions and deltas right, under a `Transform` and a scroll
//! offset.

use molt_core::{Affine, BoxConstraints, Offset, Size};
use molt_render::{HitTestCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, TransformCtx};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    BuildCx, Children, IntoWidget, ListView, Listener, RenderMut, RenderObjectWidget, ScrollController,
    SizedBox, Transform, Widget,
};

/// Paints and hit tests its child scaled by `factor`. Neither the old
/// hard-coded list in `geometry.rs` nor anything else in this crate knows
/// this type.
#[derive(Debug)]
struct RenderZoom {
    factor: f64,
}

impl RenderZoom {
    fn paint_transform(&self, offset: Offset) -> Affine {
        Affine::scale(self.factor, self.factor) * Affine::translate(offset)
    }
}

impl RenderObject for RenderZoom {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let size = ctx.layout_child(child, constraints.loosen());
        ctx.position_child(child, Offset::ZERO);
        constraints.constrain(Size::new(size.width * self.factor, size.height * self.factor))
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(child) = ctx.child() else {
            return;
        };
        let canvas = ctx.canvas();
        canvas.save();
        canvas.translate(offset.dx, offset.dy);
        canvas.scale(self.factor, self.factor);
        ctx.paint_child(child, Offset::ZERO);
        ctx.canvas().restore();
    }

    fn child_paint_transform(&self, ctx: &TransformCtx<'_>, child: RenderId) -> Affine {
        self.paint_transform(ctx.child_offset(child))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !ctx.size().contains(position) {
            return false;
        }
        let Some(child) = ctx.children().next() else {
            return false;
        };
        let transform = self.paint_transform(ctx.child_offset(child));
        let hit = ctx.hit_test_child_with_paint_transform(child, transform, position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}

struct Zoom {
    factor: f64,
    child: Widget,
}

impl RenderObjectWidget for Zoom {
    type Render = RenderZoom;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderZoom {
        RenderZoom { factor: self.factor }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderZoom>) {
        render.layout_if(|r| r.factor != self.factor, |r| r.factor = self.factor);
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}

fn recorder(log: &Log) -> Listener {
    let down = log.clone();
    let moved = log.clone();
    Listener::new()
        .behavior(crate::HitTestBehavior::Opaque)
        .on_pointer_down(move |cx, e| {
            assert!(cx.element().is_some(), "listener callbacks know their element");
            push(
                &down,
                format!("down {:.1} {:.1}", e.local_position.dx, e.local_position.dy),
            );
        })
        .on_pointer_move(move |_cx, e| {
            push(
                &moved,
                format!(
                    "move {:.1} {:.1} delta {:.1} {:.1}",
                    e.local_position.dx, e.local_position.dy, e.local_delta.dx, e.local_delta.dy
                ),
            );
        })
        .child(SizedBox::new(40.0, 40.0))
}

#[test]
fn a_custom_scaling_object_under_a_transform_and_a_scroll_offset_maps_pointers() {
    let log = new_log();
    let mut t = WidgetTester::with_size(Size::new(400.0, 300.0));
    t.pump_widget(
        Transform::new(Affine::translate(Offset::new(10.0, 20.0))).child(
            ListView::new(vec![
                SizedBox::from_options(None, Some(100.0)).into_widget(),
                Zoom {
                    factor: 2.0,
                    child: recorder(&log).into_widget(),
                }
                .into_widget(),
                SizedBox::from_options(None, Some(400.0)).into_widget(),
            ])
            .controller(ScrollController::with_initial_offset(30.0)),
        ),
    )
    .unwrap();
    // The zoom's origin is at (10, 20 + 100 - 30) = (10, 90) globally, and
    // it doubles everything below it.
    let mut gesture = t.start_gesture(Offset::new(20.0, 102.0));
    gesture.move_by(&mut t, Offset::new(10.0, 4.0));
    gesture.up(&mut t);
    assert_eq!(
        take(&log),
        ["down 5.0 6.0", "move 10.0 8.0 delta 5.0 2.0"],
        "the old code solved only the translation and reported global-sized deltas"
    );
}

#[test]
fn global_rects_go_through_custom_paint_transforms() {
    let mut t = WidgetTester::with_size(Size::new(400.0, 300.0));
    t.pump_widget(
        Transform::new(Affine::translate(Offset::new(10.0, 20.0))).child(
            ListView::new(vec![
                SizedBox::from_options(None, Some(100.0)).into_widget(),
                Zoom {
                    factor: 2.0,
                    child: SizedBox::new(40.0, 40.0).into_widget(),
                }
                .into_widget(),
                SizedBox::from_options(None, Some(400.0)).into_widget(),
            ])
            .controller(ScrollController::with_initial_offset(30.0)),
        ),
    )
    .unwrap();
    let leaf = t
        .find_by_type::<SizedBox>()
        .into_iter()
        .find(|&e| t.size(e) == Some(Size::new(40.0, 40.0)))
        .unwrap();
    let rect = t.global_rect(leaf).unwrap();
    assert_eq!(rect, molt_core::Rect::from_ltwh(10.0, 90.0, 80.0, 80.0));
}
