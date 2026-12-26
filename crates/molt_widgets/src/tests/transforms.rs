//! Pointer and gesture transforms come from the render tree's general hooks
//! ([`molt_render::HitTestResult::transform`] and
//! [`molt_render::RenderTree::transform_to_ancestor`]), so `Transform`,
//! `RotatedBox`, `FittedBox`, `FractionalTranslation`,
//! `CompositedTransformFollower`, viewports, and custom transforming render
//! objects all map local positions and deltas accurately for `GestureDetector`,
//! `Listener`, and `MouseRegion`.

use std::f64::consts::FRAC_PI_2;

use molt_core::{Affine, Alignment, BoxConstraints, BoxFit, Color, Offset, Rect, Size};
use molt_render::{HitTestCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, TransformCtx};

use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{
    Align, BuildCx, Children, ColoredBox, CompositedTransformFollower, CompositedTransformTarget, FittedBox,
    FractionalTranslation, GestureDetector, HitTestBehavior, IntoWidget, Key, LayerLink, ListView, Listener,
    MouseRegion, Positioned, RenderMut, RenderObjectWidget, RotatedBox, ScrollController,
    SingleChildScrollView, SizedBox, Stack, Transform, Widget,
};

fn assert_offset_near(actual: Offset, expected: Offset, label: &str) {
    assert!(
        (actual - expected).distance() < 1e-6,
        "{label}: expected {expected:?}, got {actual:?}"
    );
}

/// Paints and hit tests its child scaled by `factor`. Neither `molt_widgets`
/// nor `molt_render` knows this type.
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

/// Custom render object that applies an arbitrary affine transform (such as
/// translation + rotation + scale) to its child without being known to
/// `molt_widgets` or `molt_render`.
#[derive(Debug)]
struct RenderCustomAffine {
    transform: Affine,
}

impl RenderObject for RenderCustomAffine {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let Some(child) = ctx.child() else {
            return constraints.smallest();
        };
        let size = ctx.layout_child(child, constraints.loosen());
        ctx.position_child(child, Offset::ZERO);
        constraints.constrain(size)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(child) = ctx.child() else {
            return;
        };
        let canvas = ctx.canvas();
        canvas.save();
        canvas.translate(offset.dx, offset.dy);
        canvas.transform(self.transform);
        ctx.paint_child(child, Offset::ZERO);
        ctx.canvas().restore();
    }

    fn child_paint_transform(&self, ctx: &TransformCtx<'_>, child: RenderId) -> Affine {
        self.transform * Affine::translate(ctx.child_offset(child))
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        let hit = ctx.hit_test_children_with_paint_transform(self.transform, position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }
}

struct CustomAffine {
    transform: Affine,
    child: Widget,
}

impl RenderObjectWidget for CustomAffine {
    type Render = RenderCustomAffine;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderCustomAffine {
        RenderCustomAffine {
            transform: self.transform,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderCustomAffine>) {
        render.paint_if(
            |r| r.transform != self.transform,
            |r| r.transform = self.transform,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}

fn recorder(log: &Log) -> Listener {
    let down = log.clone();
    let moved = log.clone();
    Listener::new()
        .behavior(HitTestBehavior::Opaque)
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

#[derive(Clone, Default)]
struct PanCapture {
    start_local: std::rc::Rc<std::cell::RefCell<Option<Offset>>>,
    updates: std::rc::Rc<std::cell::RefCell<Vec<(Offset, Offset)>>>,
    tap_local: std::rc::Rc<std::cell::RefCell<Option<Offset>>>,
}

impl PanCapture {
    fn pan_detector(&self, size: Size) -> GestureDetector {
        let start = self.start_local.clone();
        let updates = self.updates.clone();
        GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_pan_start(move |_, d| *start.borrow_mut() = Some(d.local_position))
            .on_pan_update(move |_, d| updates.borrow_mut().push((d.local_position, d.delta)))
            .child(SizedBox::from_size(size).child(ColoredBox::new(Color::RED)))
    }

    fn tap_detector(&self, size: Size) -> GestureDetector {
        let tap = self.tap_local.clone();
        GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_tap_down(move |_, d| *tap.borrow_mut() = Some(d.local_position))
            .child(SizedBox::from_size(size).child(ColoredBox::new(Color::RED)))
    }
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
    assert_eq!(rect, Rect::from_ltwh(10.0, 90.0, 80.0, 80.0));
}

#[test]
fn gesture_detector_under_transform_rotation_scale_and_pivot() {
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(400.0, 400.0));
    // Box is 100x60 positioned at (50, 40). Transform rotates 90 deg CW and
    // scales by 2x about Alignment::CENTER (local (50, 30), global (100, 70)).
    // Local point (x, y) maps to:
    //   dx = x - 50, dy = y - 30
    //   rotated CW: (-dy, dx)
    //   scaled 2x: (-2*dy, 2*dx)
    //   global: (100 - 2*(y - 30), 70 + 2*(x - 50))
    // So local (60, 20) -> global (100 - 2*(-10), 70 + 2*(10)) = (120, 90).
    // Moving global by (+20, +40) moves local by (+20, -10) -> local (80, 10).
    let transform = Affine::scale(2.0, 2.0) * Affine::rotate(FRAC_PI_2);
    t.pump_widget(Stack::new([Positioned::new(
        Transform::new(transform)
            .alignment(Alignment::CENTER)
            .child(cap.pan_detector(Size::new(100.0, 60.0))),
    )
    .left(50.0)
    .top(40.0)
    .into_widget()]))
        .unwrap();

    let mut g = t.start_gesture(Offset::new(120.0, 90.0));
    g.move_by(&mut t, Offset::new(20.0, 40.0));
    g.up(&mut t);

    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(60.0, 20.0),
        "pan start local",
    );
    let updates = cap.updates.borrow();
    assert_eq!(updates.len(), 1);
    assert_offset_near(updates[0].0, Offset::new(80.0, 10.0), "pan update local pos");
    assert_offset_near(updates[0].1, Offset::new(20.0, -10.0), "pan update local delta");
}

#[test]
fn gesture_detector_under_transform_with_transform_hit_tests_false() {
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(300.0, 300.0));
    let mut transform = Transform::new(Affine::translate(Offset::new(100.0, 0.0)))
        .child(cap.tap_detector(Size::new(50.0, 50.0)));
    transform.transform_hit_tests = false;
    t.pump_widget(Align::new(Alignment::TOP_LEFT).child(transform))
        .unwrap();

    // The shifted visual area does not hit when transform_hit_tests is false.
    t.tap_at(Offset::new(120.0, 20.0));
    assert_eq!(*cap.tap_local.borrow(), None);

    // The untransformed layout area hits with untransformed local coordinates.
    t.tap_at(Offset::new(20.0, 25.0));
    assert_eq!(*cap.tap_local.borrow(), Some(Offset::new(20.0, 25.0)));
}

#[test]
fn gesture_detector_under_rotated_box_rotates_positions_and_drag_axes() {
    // 1 quarter turn CW: a 100x40 child is laid out as 40x100.
    // Child's +x axis points globally downward (+y); child's +y axis points globally left (-x).
    // Child's top-left (0, 0) is at box's top-right (40, 0).
    // Global (30, 20) -> local (20, 10).
    let log = new_log();
    let (h_log, v_log) = (log.clone(), log.clone());
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(300.0, 300.0));
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            RotatedBox::new(1).child(
                GestureDetector::new()
                    .behavior(HitTestBehavior::Opaque)
                    .on_horizontal_drag_update(move |_, u| {
                        push(
                            &h_log,
                            format!(
                                "h {:.1} ({:.1},{:.1})",
                                u.primary_delta.unwrap_or(0.0),
                                u.local_position.dx,
                                u.local_position.dy
                            ),
                        );
                    })
                    .on_vertical_drag_update(move |_, _| push(&v_log, "v"))
                    .child(SizedBox::new(100.0, 40.0).child(ColoredBox::new(Color::BLUE))),
            ),
        ),
    )
    .unwrap();

    // Dragging globally downward moves along the rotated child's local +x axis,
    // so horizontal drag wins!
    let mut g = t.start_gesture(Offset::new(30.0, 20.0));
    g.move_by(&mut t, Offset::new(0.0, 30.0));
    g.move_by(&mut t, Offset::new(0.0, 10.0));
    g.up(&mut t);
    let entries = take(&log);
    assert!(!entries.is_empty(), "expected horizontal drag updates");
    assert!(
        entries.iter().all(|e| e.starts_with("h ")),
        "global vertical drag under 90 deg RotatedBox must trigger local horizontal drag: {entries:?}"
    );

    // Verify pan local positions and deltas for 2 quarter turns (180 deg) as well.
    // Box is 100x40 at (0, 0); local (x, y) -> global (100 - x, 40 - y).
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT)
            .child(RotatedBox::new(2).child(cap.pan_detector(Size::new(100.0, 40.0)))),
    )
    .unwrap();
    let mut g = t.start_gesture(Offset::new(80.0, 30.0));
    g.move_by(&mut t, Offset::new(-10.0, -5.0));
    g.up(&mut t);
    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(20.0, 10.0),
        "180 deg start",
    );
    let updates = cap.updates.borrow();
    assert_eq!(updates.len(), 1);
    assert_offset_near(updates[0].0, Offset::new(30.0, 15.0), "180 deg pos");
    assert_offset_near(updates[0].1, Offset::new(10.0, 5.0), "180 deg delta");
}

#[test]
fn gesture_detector_under_fitted_box_scales_anisotropically_and_with_alignment() {
    // BoxFit::Fill scales a 40x20 child into 100x100 (scaleX = 2.5, scaleY = 5.0).
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(200.0, 200.0));
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            SizedBox::new(100.0, 100.0)
                .child(FittedBox::new(BoxFit::Fill).child(cap.pan_detector(Size::new(40.0, 20.0)))),
        ),
    )
    .unwrap();

    let mut g = t.start_gesture(Offset::new(25.0, 50.0));
    g.move_by(&mut t, Offset::new(25.0, 25.0));
    g.up(&mut t);

    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(10.0, 10.0),
        "Fill start",
    );
    let updates = cap.updates.borrow();
    assert_eq!(updates.len(), 1);
    assert_offset_near(updates[0].0, Offset::new(20.0, 15.0), "Fill pos");
    assert_offset_near(updates[0].1, Offset::new(10.0, 5.0), "Fill delta");

    // BoxFit::Contain with Alignment::BOTTOM_RIGHT: 40x20 child in 100x100 box
    // is scaled 2.5x to 100x50 and placed at y in [50, 100].
    let cap2 = PanCapture::default();
    let mut fitted = FittedBox::new(BoxFit::Contain).child(cap2.tap_detector(Size::new(40.0, 20.0)));
    fitted.alignment = Alignment::BOTTOM_RIGHT;
    t.pump_widget(Align::new(Alignment::TOP_LEFT).child(SizedBox::new(100.0, 100.0).child(fitted)))
        .unwrap();
    // Letterbox above child does not hit.
    t.tap_at(Offset::new(50.0, 20.0));
    assert_eq!(*cap2.tap_local.borrow(), None);
    // Inside fitted child: global (50, 75) -> local (20, 10).
    t.tap_at(Offset::new(50.0, 75.0));
    assert_offset_near(
        cap2.tap_local.borrow().unwrap(),
        Offset::new(20.0, 10.0),
        "Contain aligned tap",
    );
}

#[test]
fn gesture_detector_under_fractional_translation() {
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(300.0, 300.0));
    // Child is 80x40; translation (0.5, 0.25) shifts it by (40, 10).
    t.pump_widget(Align::new(Alignment::TOP_LEFT).child(
        FractionalTranslation::new(Offset::new(0.5, 0.25)).child(cap.pan_detector(Size::new(80.0, 40.0))),
    ))
    .unwrap();

    // Unshifted region (10, 5) does not hit.
    let mut miss = t.start_gesture(Offset::new(10.0, 5.0));
    miss.up(&mut t);
    assert_eq!(*cap.start_local.borrow(), None);

    // Shifted region: global (50, 20) -> local (10, 10).
    let mut g = t.start_gesture(Offset::new(50.0, 20.0));
    g.move_by(&mut t, Offset::new(15.0, 5.0));
    g.up(&mut t);
    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(10.0, 10.0),
        "FractionalTranslation start",
    );
    let updates = cap.updates.borrow();
    assert_eq!(updates.len(), 1);
    assert_offset_near(updates[0].0, Offset::new(25.0, 15.0), "FractionalTranslation pos");
    assert_offset_near(
        updates[0].1,
        Offset::new(15.0, 5.0),
        "FractionalTranslation delta",
    );
}

#[test]
fn gesture_detector_and_mouse_region_under_composited_transform_follower() {
    let cap = PanCapture::default();
    let hover_local = std::rc::Rc::new(std::cell::RefCell::new(None));
    let hover_slot = hover_local.clone();
    let link = LayerLink::new();
    let mut t = WidgetTester::with_size(Size::new(600.0, 600.0));

    // Target is 20x10 inside Positioned(200, 100) + Transform(scale 2x, rotate 90 deg CW).
    // Target local (x, y) -> global (200 - 2*y, 100 + 2*x).
    // Follower has size 40x20, target_anchor = BOTTOM_RIGHT (20, 10),
    // follower_anchor = TOP_LEFT (0, 0), offset = (5, 0) in target coords.
    // Anchored translation in target coords = (20 - 0 + 5, 10 - 0 + 0) = (25, 10).
    // Follower local (fx, fy) -> target coords (25 + fx, 10 + fy)
    //   -> global (200 - 2*(10 + fy), 100 + 2*(25 + fx))
    //           = (180 - 2*fy, 150 + 2*fx).
    //
    // Furthermore, wrap the follower itself in a DIFFERENT Transform (scale 0.5x)
    // to prove the follower's ancestor transform cancels out cleanly!
    let target_transform = Affine::scale(2.0, 2.0) * Affine::rotate(FRAC_PI_2);
    let follower_child = MouseRegion::new()
        .on_hover(move |_, e| *hover_slot.borrow_mut() = Some(e.local_position))
        .child(cap.pan_detector(Size::new(40.0, 20.0)))
        .with_key(Key::value("follower_target"));

    t.pump_widget(Stack::new([
        Positioned::new(
            Transform::new(target_transform)
                .child(CompositedTransformTarget::new(link).child(SizedBox::new(20.0, 10.0))),
        )
        .left(200.0)
        .top(100.0)
        .into_widget(),
        Positioned::fill(
            Transform::new(Affine::scale(0.5, 0.5)).child(
                Align::new(Alignment::TOP_LEFT).child(
                    CompositedTransformFollower::new(link)
                        .anchors(Alignment::BOTTOM_RIGHT, Alignment::TOP_LEFT)
                        .offset(Offset::new(5.0, 0.0))
                        .child(follower_child),
                ),
            ),
        )
        .into_widget(),
    ]))
    .unwrap();

    // Follower local (10, 5) -> global (180 - 10, 150 + 20) = (170, 170).
    // Moving global by (-10, +20):
    //   delta_fy = -(-10)/2 = +5, delta_fx = (+20)/2 = +10 -> local delta (10, 5), local pos (20, 10).
    t.hover_at(Offset::new(170.0, 170.0));
    assert_offset_near(
        hover_local.borrow().unwrap(),
        Offset::new(10.0, 5.0),
        "follower MouseRegion hover local",
    );

    let mut g = t.start_gesture(Offset::new(170.0, 170.0));
    g.move_by(&mut t, Offset::new(-10.0, 20.0));
    g.up(&mut t);

    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(10.0, 5.0),
        "follower pan start local",
    );
    let updates = cap.updates.borrow();
    assert_eq!(updates.len(), 1);
    assert_offset_near(
        updates[0].0,
        Offset::new(20.0, 10.0),
        "follower pan update local pos",
    );
    assert_offset_near(
        updates[0].1,
        Offset::new(10.0, 5.0),
        "follower pan update local delta",
    );
}

#[test]
fn gesture_detector_under_custom_transforming_render_object_and_single_child_scroll_view() {
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(400.0, 400.0));

    // SingleChildScrollView scrolled down by 40 px, containing a custom render
    // object that translates by (100, 100), rotates 90 deg CW, and scales 2x.
    // Child local (x, y) -> before scroll: (100 - 2*y, 100 + 2*x)
    //                    -> after scroll (-40 in y): (100 - 2*y, 60 + 2*x).
    // Local (10, 5) -> global (90, 80).
    // Global move (-12, +16) -> local delta (+8, +6), local pos (18, 11).
    let custom_matrix =
        Affine::translate(Offset::new(100.0, 100.0)) * Affine::scale(2.0, 2.0) * Affine::rotate(FRAC_PI_2);
    t.pump_widget(
        SingleChildScrollView::new(
            SizedBox::new(400.0, 800.0).child(Align::new(Alignment::TOP_LEFT).child(CustomAffine {
                transform: custom_matrix,
                child: cap.pan_detector(Size::new(50.0, 30.0)).into_widget(),
            })),
        )
        .controller(ScrollController::with_initial_offset(40.0)),
    )
    .unwrap();

    // First move (-40, 0) globally is (0, +20) locally: crosses the 18 px touch
    // slop in local coordinates while keeping vertical global movement at 0 so
    // SingleChildScrollView's vertical drag does not compete for it.
    // Second move (-12, +16) globally is (+8, +6) locally -> local pos (18, 31).
    let mut g = t.start_gesture(Offset::new(90.0, 80.0));
    g.move_by(&mut t, Offset::new(-40.0, 0.0));
    g.move_by(&mut t, Offset::new(-12.0, 16.0));
    g.up(&mut t);

    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(10.0, 25.0),
        "custom affine pan start local",
    );
    let updates = cap.updates.borrow();
    assert_eq!(updates.len(), 1);
    assert_offset_near(updates[0].0, Offset::new(18.0, 31.0), "custom affine local pos");
    assert_offset_near(updates[0].1, Offset::new(8.0, 6.0), "custom affine local delta");
}

#[test]
fn fitted_box_cover_and_rotated_box_three_turns_and_unlinked_follower() {
    // BoxFit::Cover of 40x20 child into 100x100 centered scales 5x (200x100)
    // and translates x by -50 globally (source left = 10 in child coords).
    // Global (0, 50) -> local (10, 10); global delta (+25, +10) -> local delta (+5, +2).
    let cap = PanCapture::default();
    let mut t = WidgetTester::with_size(Size::new(200.0, 200.0));
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            SizedBox::new(100.0, 100.0)
                .child(FittedBox::new(BoxFit::Cover).child(cap.pan_detector(Size::new(40.0, 20.0)))),
        ),
    )
    .unwrap();
    let mut g = t.start_gesture(Offset::new(0.0, 50.0));
    g.move_by(&mut t, Offset::new(25.0, 10.0));
    g.up(&mut t);
    assert_offset_near(
        cap.start_local.borrow().unwrap(),
        Offset::new(10.0, 10.0),
        "Cover start",
    );
    assert_offset_near(cap.updates.borrow()[0].1, Offset::new(5.0, 2.0), "Cover delta");

    // RotatedBox(3) (270 deg CW / 90 deg CCW): 100x40 child is laid out as 40x100.
    // Child top-left (0, 0) is at box bottom-left (0, 100).
    // Global (10, 80) -> local (20, 10); global move (+5, -15) -> local delta (+15, +5).
    let cap3 = PanCapture::default();
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT)
            .child(RotatedBox::new(3).child(cap3.pan_detector(Size::new(100.0, 40.0)))),
    )
    .unwrap();
    let mut g = t.start_gesture(Offset::new(10.0, 80.0));
    g.move_by(&mut t, Offset::new(5.0, -15.0));
    g.up(&mut t);
    assert_offset_near(
        cap3.start_local.borrow().unwrap(),
        Offset::new(20.0, 10.0),
        "270 deg start",
    );
    assert_offset_near(
        cap3.updates.borrow()[0].1,
        Offset::new(15.0, 5.0),
        "270 deg delta",
    );

    // Unlinked CompositedTransformFollower: hits at offset when show_when_unlinked=true,
    // misses everywhere when show_when_unlinked=false.
    let unlinked = LayerLink::new();
    let cap_shown = PanCapture::default();
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            CompositedTransformFollower::new(unlinked)
                .offset(Offset::new(30.0, 20.0))
                .show_when_unlinked(true)
                .child(cap_shown.tap_detector(Size::new(40.0, 40.0))),
        ),
    )
    .unwrap();
    t.tap_at(Offset::new(45.0, 35.0));
    assert_offset_near(
        cap_shown.tap_local.borrow().unwrap(),
        Offset::new(15.0, 15.0),
        "unlinked shown tap",
    );

    let cap_hidden = PanCapture::default();
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            CompositedTransformFollower::new(unlinked)
                .offset(Offset::new(30.0, 20.0))
                .show_when_unlinked(false)
                .child(cap_hidden.tap_detector(Size::new(40.0, 40.0))),
        ),
    )
    .unwrap();
    t.tap_at(Offset::new(45.0, 35.0));
    assert_eq!(*cap_hidden.tap_local.borrow(), None);
}
