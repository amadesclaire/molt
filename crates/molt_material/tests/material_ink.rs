//! Tests for `InkWell` painting ink onto the nearest `Material` ancestor
//! via `MaterialInkController` and `InkFeature`.

#![allow(clippy::unwrap_used, reason = "tests")]

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, app, drawn, same_color};
use molt_core::{
    Affine, Alignment, BorderRadius, Clip, Color, EdgeInsets, Offset, Rect, Size, TextDirection,
};
use molt_material::{
    InkFeature, InkFeatureId, InkFeaturePainter, InkWell, InkWellState, Material, MaterialShape,
    MaterialType, RenderMaterialShape, Theme, ThemeData,
};
use molt_paint::{Canvas, DrawOp, Paint};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Align, ColoredBox, Directionality, GestureDetector, GlobalKey, IntoWidget, Padding, Row, SizedBox, Stack,
    StatefulBuilder, Text, Transform,
};

/// Collects every clip op in a display list (recursing into nested lists).
fn clip_ops(list: &molt_paint::DisplayList) -> Vec<DrawOp> {
    let mut out = Vec::new();
    for op in list.ops() {
        match op {
            DrawOp::ClipRect(_) | DrawOp::ClipRRect(_) | DrawOp::ClipPath(_) => {
                out.push(op.clone());
            }
            DrawOp::DrawDisplayList(inner) => out.extend(clip_ops(inner)),
            _ => {}
        }
    }
    out
}

#[test]
fn ink_paints_on_nearest_material_beneath_intermediate_and_child_widgets() {
    let bg = Color::new(0.95, 0.95, 0.98, 1.0);
    let splash = Color::new(0.2, 0.4, 0.9, 0.4);
    let hover = Color::new(0.1, 0.7, 0.3, 0.35);
    let intermediate_color = Color::new(0.85, 0.25, 0.25, 1.0);

    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new()
        .color(bg)
        .border_radius(BorderRadius::circular(16.0))
        .child(
            SizedBox::new(160.0, 80.0).child(
                Padding::new(EdgeInsets::all(12.0)).child(
                    // An intermediate opaque box between Material and InkWell:
                    // because InkWell paints on Material, the ink must appear
                    // AFTER Material's fill and BEFORE this intermediate box
                    // and BEFORE the child text.
                    ColoredBox::new(intermediate_color).child(
                        InkWell::new()
                            .hover_color(hover)
                            .splash_color(splash)
                            .on_tap(|_| {})
                            .child(Align::new(Alignment::CENTER).child(Text::new("Tap"))),
                    ),
                ),
            ),
        )))
    .unwrap();

    let mat = t.find_by_type::<Material>()[0];
    let ink = t.find_by_type::<InkWell>()[0];
    let ctrl = Material::of_element(t.owner(), ink).unwrap();
    assert_eq!(ctrl.element(), mat);
    assert_eq!(t.state(ink, InkWellState::material), Some(Some(ctrl)));
    // No fallback CustomPaint is mounted when under a Material ancestor.
    assert_eq!(
        t.find_by_type::<molt_widgets::CustomPaint<molt_material::InkPainter>>(),
        Vec::new(),
    );

    // Hover inside the InkWell.
    let ink_rect = t.rect(ink).unwrap();
    t.hover_at(ink_rect.center());
    t.pump_and_settle().unwrap();
    assert_eq!(ctrl.active_feature_count(t.owner()), 1);

    let ops = drawn(&t);
    let bg_idx = ops
        .iter()
        .position(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, bg)))
        .expect("material background fill");
    let hover_idx = ops
        .iter()
        .position(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, hover)))
        .expect("ink hover highlight");
    let intermediate_idx = ops
        .iter()
        .position(|d| matches!(d, Drawn::Rect(_, p) if same_color(p.color, intermediate_color)))
        .expect("intermediate ColoredBox");
    let text_idx = ops
        .iter()
        .position(|d| matches!(d, Drawn::Glyphs(..)))
        .expect("child text glyphs");

    assert!(
        bg_idx < hover_idx && hover_idx < intermediate_idx && intermediate_idx < text_idx,
        "expected Material bg ({bg_idx}) < ink ({hover_idx}) < intermediate ({intermediate_idx}) < text ({text_idx}); ops: {ops:#?}"
    );
}

#[test]
fn ink_clips_to_ancestor_material_circle_and_rounded_shape_with_clip_none() {
    // 1. Circular Material with Clip::None and rectangular InkWell inside it.
    let hover = Color::new(0.9, 0.1, 0.2, 0.4);
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::of_type(MaterialType::Circle)
        .color(Color::WHITE)
        .clip_behavior(Clip::None)
        .child(
            SizedBox::new(100.0, 100.0).child(
                InkWell::new()
                    .hover_color(hover)
                    .on_tap(|_| {})
                    .child(SizedBox::expand()),
            ),
        )))
    .unwrap();

    // Idle: no clips emitted when Clip::None and no active ink.
    assert_eq!(clip_ops(&t.display_list().unwrap()), Vec::new());

    t.hover_at(Offset::new(50.0, 50.0));
    t.pump_and_settle().unwrap();

    let clips = clip_ops(&t.display_list().unwrap());
    assert!(
        clips.iter().any(|op| matches!(op, DrawOp::ClipPath(_))),
        "expected Material's circular ClipPath around ink; clips: {clips:#?}"
    );

    // 2. Rounded Material with Clip::None and rectangular InkWell inside it.
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new()
        .color(Color::WHITE)
        .border_radius(BorderRadius::circular(24.0))
        .clip_behavior(Clip::None)
        .child(
            SizedBox::new(120.0, 80.0).child(
                InkWell::new()
                    .hover_color(hover)
                    .on_tap(|_| {})
                    .child(SizedBox::expand()),
            ),
        )))
    .unwrap();

    t.hover_at(Offset::new(60.0, 40.0));
    t.pump_and_settle().unwrap();

    let clips = clip_ops(&t.display_list().unwrap());
    assert!(
        clips
            .iter()
            .any(|op| matches!(op, DrawOp::ClipRRect(rrect) if rrect.top_left.x == 24.0)),
        "expected Material's rounded ClipRRect (r=24) around ink; clips: {clips:#?}"
    );
}

#[test]
fn ink_positioned_accurately_when_offset_and_transformed_inside_material() {
    let hover = Color::new(0.1, 0.3, 0.9, 0.3);
    let splash = Color::new(0.9, 0.2, 0.1, 0.3);

    // 1. Offset via Padding inside a larger Material.
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new().color(Color::WHITE).child(
        SizedBox::new(200.0, 120.0).child(
            Padding::new(EdgeInsets::ltrb(40.0, 25.0, 0.0, 0.0)).child(
                Align::new(Alignment::TOP_LEFT).child(
                    SizedBox::new(80.0, 50.0).child(
                        InkWell::new()
                            .hover_color(hover)
                            .splash_color(splash)
                            .on_tap(|_| {})
                            .child(SizedBox::expand()),
                    ),
                ),
            ),
        ),
    )))
    .unwrap();

    let ink = t.find_by_type::<InkWell>()[0];
    let expected = Rect::from_ltwh(40.0, 25.0, 80.0, 50.0);
    assert_eq!(t.rect(ink), Some(expected));

    t.hover_at(expected.center());
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::RRect(r, p) if same_color(p.color, hover) && r.rect == expected)),
        "expected hover highlight at {expected:?}; ops: {ops:#?}"
    );

    // Tap near the top-left of the offset InkWell and verify the ripple circle
    // is positioned inside the InkWell's global bounds (not at Material's origin).
    let tap_point = Offset::new(expected.left + 10.0, expected.top + 10.0);
    let mut g = t.start_gesture(tap_point);
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(80)).unwrap();
    let ops = drawn(&t);
    let oval = ops
        .iter()
        .find_map(|d| match d {
            Drawn::Oval(r, p) if p.color.a > 0.0 => Some(*r),
            _ => None,
        })
        .expect("ripple oval painted on Material");
    let center = oval.center();
    assert!(
        center.dx >= expected.left && center.dx <= expected.center().dx + 1.0,
        "ripple x should be between tap and InkWell center: {center:?}"
    );
    assert!(
        center.dy >= expected.top && center.dy <= expected.center().dy + 1.0,
        "ripple y should be between tap and InkWell center: {center:?}"
    );
    g.up(&mut t);
    t.pump_and_settle().unwrap();

    // 2. Transformed via Transform (translate + scale) inside Material.
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new().color(Color::WHITE).child(
        SizedBox::new(240.0, 160.0).child(
            Align::new(Alignment::TOP_LEFT).child(
                Transform::new(Affine::translate(Offset::new(30.0, 20.0)) * Affine::scale(2.0, 2.0)).child(
                    SizedBox::new(50.0, 30.0).child(
                        InkWell::new()
                            .hover_color(hover)
                            .on_tap(|_| {})
                            .child(SizedBox::expand()),
                    ),
                ),
            ),
        ),
    )))
    .unwrap();

    let ink = t.find_by_type::<InkWell>()[0];
    let transformed_rect = Rect::from_ltwh(30.0, 20.0, 100.0, 60.0);
    assert_eq!(t.global_rect(ink), Some(transformed_rect));

    t.hover_at(transformed_rect.center());
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(
        ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, hover) && r.rect == transformed_rect)),
        "expected transformed highlight at {transformed_rect:?}; ops: {ops:#?}"
    );
}

#[test]
fn ink_contained_border_radius_and_uncontained_expansion() {
    let hover = Color::new(0.2, 0.5, 0.8, 0.3);

    // 1. Contained InkWell with custom border_radius clips and highlights to that radius.
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new().color(Color::WHITE).child(
        SizedBox::new(140.0, 70.0).child(
            InkWell::new()
                .border_radius(BorderRadius::circular(14.0))
                .hover_color(hover)
                .on_tap(|_| {})
                .child(SizedBox::expand()),
        ),
    )))
    .unwrap();

    t.hover_at(Offset::new(70.0, 35.0));
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(
        ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, hover) && r.top_left.x == 14.0)),
        "expected highlight RRect with radius 14; ops: {ops:#?}"
    );
    let clips = clip_ops(&t.display_list().unwrap());
    assert!(
        clips
            .iter()
            .any(|op| matches!(op, DrawOp::ClipRRect(rrect) if rrect.top_left.x == 14.0)),
        "expected inner ClipRRect with radius 14 for contained InkWell; clips: {clips:#?}"
    );

    // 2. Uncontained circular InkWell with radius=60 inside a 30x30 box on a 200x200 Material.
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new()
        .color(Color::WHITE)
        .border_radius(BorderRadius::circular(20.0))
        .child(
            SizedBox::new(200.0, 200.0).child(
                Align::new(Alignment::CENTER).child(
                    SizedBox::new(30.0, 30.0).child(
                        InkWell::circle()
                            .contained_ink_well(false)
                            .radius(60.0)
                            .hover_color(hover)
                            .on_tap(|_| {})
                            .child(SizedBox::expand()),
                    ),
                ),
            ),
        )))
    .unwrap();

    t.hover_at(Offset::new(100.0, 100.0));
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    // Uncontained highlight expands to diameter 120 (radius 60), centered at (100, 100).
    let expected_oval = Rect::from_center(Offset::new(100.0, 100.0), 120.0, 120.0);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Oval(r, p) if same_color(p.color, hover) && *r == expected_oval)),
        "expected uncontained circular highlight at {expected_oval:?}; ops: {ops:#?}"
    );
    // Only the Material's ClipRRect (r=20) should be present, not an inner ClipPath.
    let clips = clip_ops(&t.display_list().unwrap());
    assert_eq!(clips.len(), 1, "expected only Material's clip: {clips:#?}");
    assert!(matches!(clips[0], DrawOp::ClipRRect(rrect) if rrect.top_left.x == 20.0));
}

#[test]
fn ink_registers_on_nearest_nested_material() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new().color(Color::WHITE).child(
        Padding::new(EdgeInsets::all(20.0)).child(
            Material::new()
                .color(Color::new(0.9, 0.9, 0.9, 1.0))
                .border_radius(BorderRadius::circular(12.0))
                .child(
                    SizedBox::new(100.0, 60.0).child(
                        InkWell::new()
                            .autofocus(true)
                            .on_tap(|_| {})
                            .child(SizedBox::expand()),
                    ),
                ),
        ),
    )))
    .unwrap();
    t.pump_and_settle().unwrap();

    let materials = t.find_by_type::<Material>();
    assert_eq!(materials.len(), 2);
    let outer = Material::of_element(t.owner(), materials[0]).unwrap();
    let inner = Material::of_element(t.owner(), materials[1]).unwrap();
    let ink = t.find_by_type::<InkWell>()[0];

    assert_eq!(t.state(ink, InkWellState::material), Some(Some(inner)));
    assert_eq!(outer.active_feature_count(t.owner()), 0);
    assert_eq!(inner.active_feature_count(t.owner()), 1);
}

#[test]
fn transparent_material_hosts_ink_without_absorbing_hits() {
    let bg_taps = Rc::new(Cell::new(0));
    let ink_taps = Rc::new(Cell::new(0));
    let bg_c = Rc::clone(&bg_taps);
    let ink_c = Rc::clone(&ink_taps);
    let hover = Color::new(0.2, 0.6, 0.2, 0.3);

    let mut t = WidgetTester::new();
    t.pump_widget(app(SizedBox::new(200.0, 100.0).child(Stack::new([
        GestureDetector::new()
            .behavior(molt_widgets::HitTestBehavior::Opaque)
            .on_tap(move |_| bg_c.set(bg_c.get() + 1))
            .child(SizedBox::expand())
            .into_widget(),
        Material::of_type(MaterialType::Transparency)
            .child(
                Align::new(Alignment::TOP_LEFT).child(
                    SizedBox::new(80.0, 50.0).child(
                        InkWell::new()
                            .hover_color(hover)
                            .on_tap(move |_| ink_c.set(ink_c.get() + 1))
                            .child(SizedBox::expand()),
                    ),
                ),
            )
            .into_widget(),
    ]))))
    .unwrap();

    // Tapping outside the InkWell passes through the transparent Material to the GestureDetector behind it.
    t.tap_at(Offset::new(150.0, 75.0));
    t.pump().unwrap();
    assert_eq!(bg_taps.get(), 1);
    assert_eq!(ink_taps.get(), 0);

    // Tapping/hovering inside the InkWell hits the InkWell and registers ink on the transparent Material.
    let ink = t.find_by_type::<InkWell>()[0];
    let mat = t.find_by_type::<Material>()[0];
    let ctrl = Material::of_element(t.owner(), mat).unwrap();
    assert_eq!(t.state(ink, InkWellState::material), Some(Some(ctrl)));

    t.hover_at(Offset::new(40.0, 25.0));
    t.pump_and_settle().unwrap();
    assert_eq!(ctrl.active_feature_count(t.owner()), 1);
    let ops = drawn(&t);
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, hover) && r.rect == Rect::from_ltwh(0.0, 0.0, 80.0, 50.0))));
}

#[test]
fn ripple_ticks_repaint_material_without_rebuilding_widgets() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new().color(Color::WHITE).child(
        SizedBox::new(120.0, 60.0).child(
            InkWell::new()
                .splash_color(Color::new(0.1, 0.2, 0.8, 0.3))
                .on_tap(|_| {})
                .child(Text::new("Ripple")),
        ),
    )))
    .unwrap();

    let mat = t.find_by_type::<Material>()[0];
    let ctrl = Material::of_element(t.owner(), mat).unwrap();

    t.tap_at(Offset::new(20.0, 30.0));
    // First pump processes the tap state change.
    t.pump().unwrap();
    let builds_before_ticks = t.owner().build_count();

    let mut radii = Vec::new();
    for _ in 0..8 {
        t.pump_duration(Duration::from_millis(16)).unwrap();
        let ops = drawn(&t);
        if let Some(Drawn::Oval(r, _)) = ops.iter().find(|d| matches!(d, Drawn::Oval(..))) {
            radii.push(r.width() / 2.0);
        }
    }
    assert!(
        radii.len() >= 6,
        "expected ripple to grow across frames: {radii:?}"
    );
    assert!(radii.last().unwrap() > radii.first().unwrap());
    // Neither Material nor InkWell needed to rebuild during the tick animation!
    assert_eq!(
        t.owner().build_count(),
        builds_before_ticks,
        "ink animation ticks should repaint Material without rebuilding widgets"
    );

    t.pump_and_settle().unwrap();
    assert_eq!(ctrl.active_feature_count(t.owner()), 0);
    let render_id = ctrl.render_id(t.owner()).unwrap();
    assert!(
        t.owner()
            .render_tree()
            .object::<RenderMaterialShape>(render_id)
            .unwrap()
            .ink_features()
            .is_empty(),
        "settled ink feature should be removed from RenderMaterialShape"
    );
}

#[test]
fn ink_feature_cleaned_up_when_ink_well_unmounts() {
    let hover = Color::new(0.2, 0.7, 0.4, 0.35);
    let toggle_handle = Rc::new(Cell::new(None));
    let toggle_slot = Rc::clone(&toggle_handle);

    let mut t = WidgetTester::new();
    t.pump_widget(app(StatefulBuilder::new(true, move |_cx, show, handle| {
        toggle_slot.set(Some(handle));
        let child = if *show {
            SizedBox::new(100.0, 50.0)
                .child(
                    InkWell::new()
                        .hover_color(hover)
                        .on_tap(|_| {})
                        .child(Text::new("Alive")),
                )
                .into_widget()
        } else {
            SizedBox::new(100.0, 50.0).into_widget()
        };
        Material::new().color(Color::WHITE).child(child).into_widget()
    })))
    .unwrap();

    let mat = t.find_by_type::<Material>()[0];
    let ctrl = Material::of_element(t.owner(), mat).unwrap();

    t.hover_at(Offset::new(50.0, 25.0));
    t.pump_and_settle().unwrap();
    assert_eq!(ctrl.active_feature_count(t.owner()), 1);
    assert!(
        drawn(&t)
            .iter()
            .any(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, hover)))
    );

    // Unmount the InkWell while its hover highlight is active.
    let handle = toggle_handle.get().unwrap();
    handle.set_state(t.owner_mut(), |s| s.value = false);
    t.pump().unwrap();

    assert_eq!(t.find_by_type::<InkWell>(), Vec::new());
    assert_eq!(ctrl.active_feature_count(t.owner()), 0);
    assert!(
        !drawn(&t)
            .iter()
            .any(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, hover))),
        "unmounted InkWell must not leave stale ink painted on Material"
    );
    let render_id = ctrl.render_id(t.owner()).unwrap();
    assert!(
        t.owner()
            .render_tree()
            .object::<RenderMaterialShape>(render_id)
            .unwrap()
            .ink_features()
            .is_empty(),
        "dead ink feature should be pruned from RenderMaterialShape"
    );
}

#[test]
fn ink_feature_moves_cleanly_when_material_ancestor_changes_via_global_key() {
    let focus_color = Color::new(0.8, 0.2, 0.6, 0.35);
    let ink_key = GlobalKey::new();
    let side_handle = Rc::new(Cell::new(None));
    let side_slot = Rc::clone(&side_handle);

    let mut t = WidgetTester::new();
    t.pump_widget(app(StatefulBuilder::new(false, move |_cx, on_right, handle| {
        side_slot.set(Some(handle));
        let ink = InkWell::new()
            .focus_color(focus_color)
            .autofocus(true)
            .on_tap(|_| {})
            .child(SizedBox::new(80.0, 50.0))
            .into_widget()
            .with_key(ink_key);
        let empty = SizedBox::new(80.0, 50.0).into_widget();
        let (left_child, right_child) = if *on_right { (empty, ink) } else { (ink, empty) };
        Row::new([
            Material::new()
                .color(Color::WHITE)
                .child(left_child)
                .into_widget(),
            Material::new()
                .color(Color::new(0.95, 0.95, 0.95, 1.0))
                .child(right_child)
                .into_widget(),
        ])
        .into_widget()
    })))
    .unwrap();
    t.pump_and_settle().unwrap();

    let materials = t.find_by_type::<Material>();
    assert_eq!(materials.len(), 2);
    let left_ctrl = Material::of_element(t.owner(), materials[0]).unwrap();
    let right_ctrl = Material::of_element(t.owner(), materials[1]).unwrap();
    let ink = t.find_by_type::<InkWell>()[0];

    assert_eq!(t.state(ink, InkWellState::material), Some(Some(left_ctrl)));
    assert_eq!(left_ctrl.active_feature_count(t.owner()), 1);
    assert_eq!(right_ctrl.active_feature_count(t.owner()), 0);
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, focus_color) && r.rect == Rect::from_ltwh(0.0, 0.0, 80.0, 50.0))));

    // Move the same GlobalKey InkWell from the left Material to the right Material.
    let handle = side_handle.get().unwrap();
    handle.set_state(t.owner_mut(), |s| s.value = true);
    t.pump().unwrap();

    let ink_after = t.find_by_type::<InkWell>()[0];
    assert_eq!(ink_after, ink, "GlobalKey should reuse the same InkWell element");
    assert_eq!(t.state(ink_after, InkWellState::material), Some(Some(right_ctrl)));
    assert_eq!(left_ctrl.active_feature_count(t.owner()), 0);
    assert_eq!(right_ctrl.active_feature_count(t.owner()), 1);

    let left_render = left_ctrl.render_id(t.owner()).unwrap();
    assert!(
        t.owner()
            .render_tree()
            .object::<RenderMaterialShape>(left_render)
            .unwrap()
            .ink_features()
            .is_empty(),
        "old Material should have removed the moved InkWell's feature"
    );

    let ops = drawn(&t);
    assert!(
        !ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, focus_color) && r.rect == Rect::from_ltwh(0.0, 0.0, 80.0, 50.0))),
        "old Material must not draw the moved ink"
    );
    assert!(
        ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, focus_color) && r.rect == Rect::from_ltwh(80.0, 0.0, 80.0, 50.0))),
        "new Material must draw the moved ink at the new position; ops: {ops:#?}"
    );
}

#[test]
fn ink_well_without_material_ancestor_falls_back_gracefully() {
    let taps = Rc::new(Cell::new(0));
    let c = Rc::clone(&taps);
    let hover = Color::new(0.2, 0.5, 0.9, 0.3);
    let splash = Color::new(0.9, 0.3, 0.2, 0.3);

    let mut t = WidgetTester::new();
    t.pump_widget(Directionality::new(
        TextDirection::Ltr,
        Theme::new(
            ThemeData::light(),
            Align::new(Alignment::TOP_LEFT).child(
                SizedBox::new(100.0, 50.0).child(
                    InkWell::new()
                        .hover_color(hover)
                        .splash_color(splash)
                        .on_tap(move |_| c.set(c.get() + 1))
                        .child(Text::new("No Material")),
                ),
            ),
        ),
    ))
    .unwrap();

    let ink = t.find_by_type::<InkWell>()[0];
    assert_eq!(t.state(ink, InkWellState::material), Some(None));

    t.hover_at(Offset::new(50.0, 25.0));
    t.pump_and_settle().unwrap();
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::RRect(r, p)
            if same_color(p.color, hover) && r.rect == Rect::from_ltwh(0.0, 0.0, 100.0, 50.0))));

    t.tap_at(Offset::new(50.0, 25.0));
    t.pump().unwrap();
    assert_eq!(taps.get(), 1);
    t.pump_duration(Duration::from_millis(60)).unwrap();
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::Oval(..))));
    t.pump_and_settle().unwrap();
    assert_eq!(t.state(ink, InkWellState::ripple_count), Some(0));
}

#[derive(Debug)]
struct SolidInk(Color);

impl InkFeaturePainter for SolidInk {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        canvas.draw_rect(Rect::from_origin_size(Offset::ZERO, size), &Paint::fill(self.0));
    }
}

#[test]
fn material_ink_controller_custom_feature_api_and_non_descendant_guard() {
    let surface = Color::new(0.9, 0.9, 0.95, 1.0);
    let custom = Color::new(0.3, 0.1, 0.9, 0.5);

    let first_key = molt_widgets::ValueKey("first");
    let second_key = molt_widgets::ValueKey("second");
    let mut t = WidgetTester::new();
    t.pump_widget(app(Row::new([
        Material::new()
            .color(surface)
            .shape(MaterialShape::rounded(8.0))
            .child(SizedBox::new(60.0, 40.0).into_widget().with_key(first_key))
            .into_widget(),
        Material::new()
            .color(Color::WHITE)
            .child(SizedBox::new(60.0, 40.0).into_widget().with_key(second_key))
            .into_widget(),
    ])))
    .unwrap();

    let materials = t.find_by_type::<Material>();
    let first = Material::of_element(t.owner(), materials[0]).unwrap();
    let second = Material::of_element(t.owner(), materials[1]).unwrap();
    assert_eq!(first.color(t.owner()), Some(surface));

    let first_child = t
        .owner()
        .render_object_of(t.find_by_key(&molt_widgets::Key::from(first_key))[0])
        .unwrap();
    let second_child = t
        .owner()
        .render_object_of(t.find_by_key(&molt_widgets::Key::from(second_key))[0])
        .unwrap();

    // Registering a non-descendant reference_box is rejected safely.
    let bad_id = InkFeatureId::new();
    assert!(!first.set_feature(
        t.owner_mut(),
        InkFeature::new(bad_id, second_child, Rc::new(SolidInk(custom)))
    ));
    assert_eq!(first.active_feature_count(t.owner()), 0);

    // Registering a descendant reference_box succeeds and paints on first Material.
    let id = InkFeatureId::new();
    assert!(first.set_feature(
        t.owner_mut(),
        InkFeature::new(id, first_child, Rc::new(SolidInk(custom)))
    ));
    assert_eq!(first.active_feature_count(t.owner()), 1);
    assert_eq!(second.active_feature_count(t.owner()), 0);
    t.pump().unwrap();
    assert!(drawn(&t).iter().any(|d| matches!(d, Drawn::Rect(r, p)
            if same_color(p.color, custom) && *r == Rect::from_ltwh(0.0, 0.0, 60.0, 40.0))));

    // Removing the feature repaints cleanly without it.
    assert!(first.remove_feature(t.owner_mut(), id));
    assert!(!first.remove_feature(t.owner_mut(), id));
    assert_eq!(first.active_feature_count(t.owner()), 0);
    t.pump().unwrap();
    assert!(
        !drawn(&t)
            .iter()
            .any(|d| matches!(d, Drawn::Rect(_, p) if same_color(p.color, custom)))
    );
}
