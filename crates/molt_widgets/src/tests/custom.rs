//! Widgets with their own render objects in this crate (`CustomPaint`,
//! `Baseline`, `UnconstrainedBox`, custom layouts, `PhysicalModel`),
//! `Visibility`, and the wrappers over `molt_render` objects that had no
//! test yet.

use molt_core::{
    Affine, Alignment, Axis, BoxConstraints, BoxFit, Clip, Color, CrossAxisAlignment, EdgeInsets, Offset,
    Rect, Size,
};
use molt_paint::{BoxShape, Canvas, DisplayList, DrawOp, Paint};
use molt_render::{RenderFittedBox, RenderOpacity, TextBaseline};

use super::{assert_consistent, find_one};
use crate::testing::WidgetTester;
use crate::{
    AbsorbPointer, Align, Baseline, Center, ColoredBox, Column, CustomMultiChildLayout, CustomPaint,
    CustomPainter, CustomSingleChildLayout, FittedBox, FractionalTranslation, GestureDetector,
    HitTestBehavior, IgnorePointer, IntoWidget, IntrinsicHeight, IntrinsicWidth, LayoutId,
    MultiChildLayoutCx, MultiChildLayoutDelegate, Offstage, Opacity, OverflowBox, Padding, PhysicalModel,
    RenderCustomPaint, Row, SingleChildLayoutDelegate, SizedBox, Text, UnconstrainedBox, Visibility,
};

fn ops(list: &DisplayList) -> Vec<DrawOp> {
    let mut out = Vec::new();
    for op in list.ops() {
        match op {
            DrawOp::DrawDisplayList(inner) => out.extend(ops(inner)),
            other => out.push(other.clone()),
        }
    }
    out
}

fn frame_ops(t: &WidgetTester) -> Vec<DrawOp> {
    ops(&t.display_list().unwrap())
}

fn rect_at(t: &WidgetTester, element: crate::ElementId) -> (f64, f64, f64, f64) {
    let r = t.rect(element).unwrap();
    (r.left, r.top, r.width(), r.height())
}

// ---------------------------------------------------------------------------
// CustomPaint.

#[derive(Debug)]
struct Swatch {
    color: Color,
    version: u32,
}

impl CustomPainter for Swatch {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        canvas.draw_rect(
            Rect::from_origin_size(Offset::ZERO, size),
            &Paint::fill(self.color),
        );
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.color != old.color
    }

    fn hit_test(&self, position: Offset) -> Option<bool> {
        Some(position.dx < 15.0)
    }
}

fn swatch(color: Color, version: u32) -> Padding {
    Padding::new(EdgeInsets::all(10.0))
        .child(CustomPaint::new(Swatch { color, version }).size(Size::new(30.0, 20.0)))
}

#[test]
fn custom_paint_paints_translated_and_repaints_only_when_asked() {
    let mut t = WidgetTester::with_constraints(BoxConstraints::loose(Size::new(200.0, 100.0)));
    t.pump_widget(swatch(Color::WHITE, 1)).unwrap();
    let paint = find_one::<CustomPaint<Swatch>>(&t);
    assert_eq!(rect_at(&t, paint), (10.0, 10.0, 30.0, 20.0));
    let ops = frame_ops(&t);
    let at = ops
        .iter()
        .position(|op| *op == DrawOp::Transform(Affine::translate(Offset::new(10.0, 10.0))))
        .expect("the painter's canvas is moved to the box");
    assert_eq!(
        ops[at + 1],
        DrawOp::DrawRect {
            rect: Rect::from_ltwh(0.0, 0.0, 30.0, 20.0),
            paint: Paint::fill(Color::WHITE),
        }
    );

    let id = t.render_id(paint).unwrap();
    let version = |t: &WidgetTester| {
        t.owner()
            .render_tree()
            .object::<RenderCustomPaint<Swatch>>(id)
            .and_then(|r| r.painter.as_ref().map(|p| p.version))
    };
    t.owner_mut().set_root(swatch(Color::WHITE, 2)).unwrap();
    assert!(!t.owner().render_tree().needs_paint(id), "should_repaint said no");
    assert_eq!(version(&t), Some(1), "the current painter is kept");
    t.owner_mut().set_root(swatch(Color::BLACK, 3)).unwrap();
    assert!(t.owner().render_tree().needs_paint(id));
    assert!(!t.owner().render_tree().needs_layout(id));
    assert_eq!(version(&t), Some(3));
    t.pump().unwrap();

    // The painter's hit test decides.
    assert!(t.owner().hit_test(Offset::new(12.0, 15.0)).contains(id));
    assert!(!t.owner().hit_test(Offset::new(35.0, 15.0)).contains(id));
}

// ---------------------------------------------------------------------------
// Baseline and UnconstrainedBox.

#[test]
fn baseline_puts_the_child_baseline_at_the_given_distance() {
    let mut t = WidgetTester::new();
    t.pump_widget(
        Align::new(Alignment::TOP_LEFT)
            .child(Baseline::new(30.0, TextBaseline::Alphabetic).child(Text::new("Hello"))),
    )
    .unwrap();
    let text = find_one::<Text>(&t);
    let baseline = find_one::<Baseline>(&t);
    let tree = t.owner().render_tree();
    let text_baseline = tree
        .distance_to_baseline(t.render_id(text).unwrap(), TextBaseline::Alphabetic)
        .unwrap();
    // Noto Sans at 14 px: the baseline is 14.966 below the top.
    assert!((text_baseline - 14.966).abs() < 1e-4, "{text_baseline}");
    let (_, top, w, h) = rect_at(&t, text);
    assert_eq!(top, 30.0 - text_baseline);
    let (_, _, bw, bh) = rect_at(&t, baseline);
    assert_eq!((bw, bh), (w, top + h));
    assert_eq!(
        tree.distance_to_baseline(t.render_id(baseline).unwrap(), TextBaseline::Alphabetic),
        Some(30.0)
    );
}

#[test]
fn unconstrained_box_lets_the_child_overflow() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    t.pump_widget(Center::new().child(UnconstrainedBox::new().child(SizedBox::new(300.0, 50.0))))
        .unwrap();
    let unconstrained = find_one::<UnconstrainedBox>(&t);
    let sized = find_one::<SizedBox>(&t);
    assert_eq!(rect_at(&t, unconstrained), (0.0, 25.0, 200.0, 50.0));
    assert_eq!(rect_at(&t, sized), (-50.0, 25.0, 300.0, 50.0));
    assert!(!frame_ops(&t).iter().any(|op| matches!(op, DrawOp::ClipRect(_))));

    let mut clipped = UnconstrainedBox::new().constrained_axis(Axis::Vertical);
    clipped.clip_behavior = Clip::HardEdge;
    t.pump_widget(Center::new().child(clipped.child(SizedBox::new(300.0, 500.0))))
        .unwrap();
    // Heights stay constrained, widths do not.
    assert_eq!(rect_at(&t, sized), (-50.0, 0.0, 300.0, 100.0));
    assert!(
        frame_ops(&t).contains(&DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 200.0, 100.0))),
        "overflow is clipped"
    );
}

// ---------------------------------------------------------------------------
// Custom layouts.

#[derive(Debug, PartialEq)]
struct CenterIn(Size);

impl SingleChildLayoutDelegate for CenterIn {
    fn get_size(&self, _constraints: BoxConstraints) -> Size {
        self.0
    }

    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        constraints.loosen()
    }

    fn get_position_for_child(&self, size: Size, child: Size) -> Offset {
        Offset::new(
            (size.width - child.width) / 2.0,
            (size.height - child.height) / 2.0,
        )
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

#[test]
fn custom_single_child_layout_uses_its_delegate() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let app = |w: f64| {
        Align::new(Alignment::TOP_LEFT).child(
            CustomSingleChildLayout::new(CenterIn(Size::new(w, 60.0))).child(SizedBox::new(20.0, 20.0)),
        )
    };
    t.pump_widget(app(100.0)).unwrap();
    let layout = find_one::<CustomSingleChildLayout<CenterIn>>(&t);
    assert_eq!(rect_at(&t, layout), (0.0, 0.0, 100.0, 60.0));
    assert_eq!(rect_at(&t, find_one::<SizedBox>(&t)), (40.0, 20.0, 20.0, 20.0));

    let id = t.render_id(layout).unwrap();
    t.owner_mut().set_root(app(100.0)).unwrap();
    assert!(!t.owner().render_tree().needs_layout(id), "an equal delegate");
    t.pump_widget(app(60.0)).unwrap();
    assert_eq!(rect_at(&t, find_one::<SizedBox>(&t)), (20.0, 20.0, 20.0, 20.0));
}

#[derive(Debug)]
struct SideBySide {
    gap: f64,
}

impl MultiChildLayoutDelegate for SideBySide {
    fn perform_layout(&self, cx: &mut MultiChildLayoutCx<'_, '_>, size: Size) {
        let loose = BoxConstraints::loose(size);
        let a = cx.layout_child("a", loose);
        cx.position_child("a", Offset::ZERO);
        if cx.has_child("b") {
            cx.layout_child("b", loose);
            cx.position_child("b", Offset::new(a.width + self.gap, 0.0));
        }
        assert!(!cx.has_child("c"));
        assert_eq!(cx.layout_child("c", loose), Size::ZERO);
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self.gap != old.gap
    }
}

#[test]
fn custom_multi_child_layout_places_children_by_id() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let app = |gap: f64| {
        CustomMultiChildLayout::new(
            SideBySide { gap },
            [
                LayoutId::new("b", SizedBox::new(10.0, 10.0).with_key(crate::Key::value("b"))).into_widget(),
                LayoutId::new("a", SizedBox::new(30.0, 20.0).with_key(crate::Key::value("a"))).into_widget(),
            ],
        )
    };
    t.pump_widget(app(5.0)).unwrap();
    let layout = find_one::<CustomMultiChildLayout<SideBySide>>(&t);
    assert_eq!(t.size(layout), Some(Size::new(200.0, 100.0)));
    let a = t.find_by_key(&crate::Key::value("a"))[0];
    let b = t.find_by_key(&crate::Key::value("b"))[0];
    assert_eq!(rect_at(&t, a), (0.0, 0.0, 30.0, 20.0));
    assert_eq!(rect_at(&t, b), (35.0, 0.0, 10.0, 10.0));
    t.pump_widget(app(15.0)).unwrap();
    assert_eq!(rect_at(&t, b), (45.0, 0.0, 10.0, 10.0));
    assert_consistent(&t);
}

// ---------------------------------------------------------------------------
// PhysicalModel and Visibility.

#[test]
fn physical_model_paints_shadow_shape_and_clip() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let red = Color::from_rgba8(255, 0, 0, 255);
    let app = |elevation: f64| {
        Align::new(Alignment::TOP_LEFT).child(
            PhysicalModel::new(red)
                .shape(BoxShape::Circle)
                .elevation(elevation)
                .clip_behavior(Clip::AntiAlias)
                .child(SizedBox::new(40.0, 40.0)),
        )
    };
    t.pump_widget(app(4.0)).unwrap();
    let ops = frame_ops(&t);
    let shadow = ops.iter().position(|op| {
        matches!(op, DrawOp::DrawShadow { elevation, transparent_occluder: false, color, .. }
            if *elevation == 4.0 && *color == Color::BLACK)
    });
    let fill = ops
        .iter()
        .position(|op| matches!(op, DrawOp::DrawPath { paint, .. } if paint.color == red));
    let clip = ops.iter().position(|op| matches!(op, DrawOp::ClipPath(_)));
    assert!(shadow.is_some() && fill.is_some() && clip.is_some(), "{ops:?}");
    assert!(
        shadow < fill && fill < clip,
        "shadow, then shape, then clipped child"
    );

    let model = find_one::<PhysicalModel>(&t);
    let id = t.render_id(model).unwrap();
    assert!(t.owner().hit_test(Offset::new(20.0, 20.0)).contains(id));
    assert!(
        !t.owner().hit_test(Offset::new(2.0, 2.0)).contains(id),
        "the corner is outside the circle"
    );
    t.owner_mut().set_root(app(8.0)).unwrap();
    assert!(
        !t.owner().render_tree().needs_layout(id),
        "elevation only repaints"
    );
    assert!(t.owner().render_tree().needs_paint(id));
}

#[test]
fn visibility_modes() {
    let mut t = WidgetTester::with_constraints(BoxConstraints::loose(Size::new(200.0, 100.0)));
    let child = || ColoredBox::new(Color::WHITE).child(SizedBox::new(30.0, 30.0));

    t.pump_widget(Visibility::new(false, child())).unwrap();
    assert!(t.find_by_type::<ColoredBox>().is_empty(), "replaced");
    assert_eq!(t.size(find_one::<Visibility>(&t)), Some(Size::ZERO));
    t.pump_widget(Visibility::new(true, child())).unwrap();
    assert_eq!(t.size(find_one::<Visibility>(&t)), Some(Size::new(30.0, 30.0)));

    t.pump_widget(Visibility::new(false, child()).maintain_state(true))
        .unwrap();
    assert_eq!(t.find_by_type::<ColoredBox>().len(), 1, "kept offstage");
    assert_eq!(t.find_by_type::<Offstage>().len(), 1);
    assert_eq!(t.size(find_one::<Visibility>(&t)), Some(Size::ZERO));

    t.pump_widget(Visibility::new(false, child()).maintain_size(true))
        .unwrap();
    assert_eq!(t.size(find_one::<Visibility>(&t)), Some(Size::new(30.0, 30.0)));
    let opacity = t.render_id(find_one::<Opacity>(&t)).unwrap();
    assert_eq!(
        t.owner()
            .render_tree()
            .object::<RenderOpacity>(opacity)
            .map(|o| o.opacity),
        Some(0.0)
    );
    assert!(
        t.owner().hit_test(Offset::new(10.0, 10.0)).is_empty(),
        "ignores pointers"
    );
    assert!(
        !frame_ops(&t)
            .iter()
            .any(|op| matches!(op, DrawOp::DrawRect { .. })),
        "nothing painted"
    );
}

// ---------------------------------------------------------------------------
// Wrappers over molt_render objects that had no test.

#[test]
fn fitted_box_scales_its_child() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    t.pump_widget(FittedBox::new(BoxFit::Contain).child(SizedBox::new(50.0, 25.0)))
        .unwrap();
    let fitted = find_one::<FittedBox>(&t);
    assert_eq!(t.size(fitted), Some(Size::new(200.0, 100.0)));
    assert_eq!(t.size(find_one::<SizedBox>(&t)), Some(Size::new(50.0, 25.0)));
    let id = t.render_id(fitted).unwrap();
    assert_eq!(
        t.owner()
            .render_tree()
            .object::<RenderFittedBox>(id)
            .and_then(RenderFittedBox::paint_transform),
        Some(Affine::scale(4.0, 4.0))
    );
}

#[test]
fn intrinsic_width_and_height_size_to_the_widest_and_tallest_child() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    t.pump_widget(
        Center::new().child(
            IntrinsicWidth::new().child(
                Column::new([
                    SizedBox::new(30.0, 10.0).into_widget(),
                    SizedBox::from_options(None, Some(10.0)).into_widget(),
                    SizedBox::new(50.0, 10.0).into_widget(),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
            ),
        ),
    )
    .unwrap();
    let boxes = t.find_by_type::<SizedBox>();
    assert_eq!(t.size(boxes[1]), Some(Size::new(50.0, 10.0)), "stretched to 50");
    assert_eq!(
        t.size(find_one::<IntrinsicWidth>(&t)).map(|s| s.width),
        Some(50.0)
    );

    t.pump_widget(
        Center::new().child(
            IntrinsicHeight::new().child(
                Row::new([
                    SizedBox::new(10.0, 30.0).into_widget(),
                    SizedBox::from_options(Some(10.0), None).into_widget(),
                    SizedBox::new(10.0, 50.0).into_widget(),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
            ),
        ),
    )
    .unwrap();
    let boxes = t.find_by_type::<SizedBox>();
    assert_eq!(t.size(boxes[1]), Some(Size::new(10.0, 50.0)));
    assert_eq!(
        t.size(find_one::<IntrinsicHeight>(&t)).map(|s| s.height),
        Some(50.0)
    );
}

#[test]
fn ignore_and_absorb_pointer_block_taps() {
    let mut t = WidgetTester::with_size(Size::new(100.0, 100.0));
    let detector = || {
        GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_tap(|_| {})
    };
    t.pump_widget(detector()).unwrap();
    assert_eq!(t.tap_at(Offset::new(50.0, 50.0)), 1);
    t.pump_widget(IgnorePointer::new().child(detector())).unwrap();
    assert_eq!(t.tap_at(Offset::new(50.0, 50.0)), 0);
    assert!(t.owner().hit_test(Offset::new(50.0, 50.0)).is_empty());
    t.pump_widget(AbsorbPointer::new().child(detector())).unwrap();
    assert_eq!(t.tap_at(Offset::new(50.0, 50.0)), 0);
    let absorb = t.render_id(find_one::<AbsorbPointer>(&t)).unwrap();
    assert!(
        t.owner().hit_test(Offset::new(50.0, 50.0)).contains(absorb),
        "absorbed, not ignored"
    );
}

#[test]
fn overflow_box_and_fractional_translation() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let mut overflow = OverflowBox::new();
    overflow.max_width = Some(100.0);
    overflow.max_height = Some(100.0);
    t.pump_widget(
        Center::new().child(SizedBox::new(50.0, 50.0).child(overflow.child(SizedBox::new(80.0, 80.0)))),
    )
    .unwrap();
    let boxes = t.find_by_type::<SizedBox>();
    assert_eq!(t.size(find_one::<OverflowBox>(&t)), Some(Size::new(50.0, 50.0)));
    assert_eq!(rect_at(&t, boxes[1]), (60.0, 10.0, 80.0, 80.0));

    t.pump_widget(
        Align::new(Alignment::TOP_LEFT).child(
            FractionalTranslation::new(Offset::new(0.5, 0.25))
                .child(ColoredBox::new(Color::WHITE).child(SizedBox::new(20.0, 20.0))),
        ),
    )
    .unwrap();
    assert!(frame_ops(&t).contains(&DrawOp::DrawRect {
        rect: Rect::from_ltwh(10.0, 5.0, 20.0, 20.0),
        paint: Paint::fill(Color::WHITE),
    }));
}
