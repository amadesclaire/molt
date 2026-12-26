//! Golden images verifying that `InkWell` paints highlights and ripples onto
//! the nearest `Material` ancestor: clipped to the `Material`'s circular and
//! rounded shapes, layered beneath opaque children, expanding when
//! uncontained, and accurately transformed when offset or scaled inside
//! `Material`. Run with `UPDATE_GOLDENS=1` to regenerate them.

#![allow(clippy::unwrap_used, reason = "tests")]

use std::time::Duration;

use molt_core::{
    Affine, Alignment, BorderRadius, Clip, Color, CrossAxisAlignment, EdgeInsets, MainAxisSize, Offset, Size,
};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_material::{InkWell, Material, MaterialApp, MaterialType, Scaffold, ThemeData};
use molt_paint::{Border, BorderSide, BoxDecoration};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Align, ColoredBox, Column, DecoratedBox, IntoWidget, Padding, Row, SizedBox, Stack, Text, Transform,
    Widget,
};

const WIDTH: u32 = 440;
const HEIGHT: u32 = 260;

struct ShowcasePalette {
    card_bg: Color,
    surface: Color,
    secondary_tint: Color,
    splash: Color,
    highlight: Color,
    outline: Border,
}

impl ShowcasePalette {
    fn from_theme(theme: &ThemeData) -> Self {
        let scheme = theme.color_scheme;
        Self {
            card_bg: scheme.surface_container_high,
            surface: scheme.surface,
            secondary_tint: scheme.secondary.scale_alpha(0.12),
            splash: scheme.primary.scale_alpha(0.32),
            highlight: scheme.primary.scale_alpha(0.18),
            outline: Border::all(BorderSide::new(scheme.outline_variant, 1.0)),
        }
    }
}

/// Circular `Material` (`Clip::None`) with a rectangular `InkWell` inside:
/// ink is clipped to the circular `Material` surface.
fn circular_material_card(p: &ShowcasePalette) -> Widget {
    Material::of_type(MaterialType::Circle)
        .color(p.card_bg)
        .elevation(2.0)
        .clip_behavior(Clip::None)
        .child(
            SizedBox::new(100.0, 100.0).child(
                InkWell::new()
                    .splash_color(p.splash)
                    .highlight_color(p.highlight)
                    .on_tap(|_| {})
                    .child(Align::new(Alignment::CENTER).child(Text::new("Circle"))),
            ),
        )
        .into_widget()
}

/// Rounded `Material` with an offset `InkWell` containing a translucent tint
/// and an opaque centered badge: ink paints on `Material` underneath the
/// opaque badge and shows through the translucent area.
fn layered_material_card(p: &ShowcasePalette) -> Widget {
    Material::new()
        .color(p.card_bg)
        .elevation(2.0)
        .border_radius(BorderRadius::circular(20.0))
        .clip_behavior(Clip::None)
        .child(
            SizedBox::new(190.0, 100.0).child(
                Padding::new(EdgeInsets::ltrb(14.0, 12.0, 14.0, 12.0)).child(
                    InkWell::new()
                        .border_radius(BorderRadius::circular(12.0))
                        .splash_color(p.splash)
                        .highlight_color(p.highlight)
                        .on_tap(|_| {})
                        .child(Stack::new([
                            ColoredBox::new(p.secondary_tint)
                                .child(SizedBox::expand())
                                .into_widget(),
                            Align::new(Alignment::CENTER)
                                .child(
                                    DecoratedBox::new(
                                        BoxDecoration::new()
                                            .with_color(p.surface)
                                            .with_border(p.outline)
                                            .with_border_radius(BorderRadius::circular(8.0)),
                                    )
                                    .child(
                                        Padding::new(EdgeInsets::symmetric(12.0, 6.0))
                                            .child(Text::new("Opaque")),
                                    ),
                                )
                                .into_widget(),
                        ])),
                ),
            ),
        )
        .into_widget()
}

/// Uncontained circular `InkWell` inside a rounded `Material`: ripple expands
/// beyond the 32x32 `InkWell` box onto the `Material`, clipped to the
/// `Material`'s rounded corners.
fn uncontained_material_card(p: &ShowcasePalette) -> Widget {
    Material::new()
        .color(p.card_bg)
        .elevation(2.0)
        .border_radius(BorderRadius::circular(20.0))
        .clip_behavior(Clip::None)
        .child(
            SizedBox::new(140.0, 100.0).child(
                Align::new(Alignment::CENTER).child(
                    SizedBox::new(32.0, 32.0).child(
                        InkWell::circle()
                            .contained_ink_well(false)
                            .radius(64.0)
                            .splash_color(p.splash)
                            .highlight_color(p.highlight)
                            .on_tap(|_| {})
                            .child(
                                DecoratedBox::new(
                                    BoxDecoration::new()
                                        .with_border(p.outline)
                                        .with_border_radius(BorderRadius::circular(16.0)),
                                )
                                .child(SizedBox::expand()),
                            ),
                    ),
                ),
            ),
        )
        .into_widget()
}

/// Transformed (translated + scaled) `InkWell` inside `Material`: ink
/// transforms accurately from `InkWell` into `Material`'s coordinates.
fn transformed_material_card(p: &ShowcasePalette) -> Widget {
    Material::new()
        .color(p.card_bg)
        .elevation(2.0)
        .border_radius(BorderRadius::circular(16.0))
        .clip_behavior(Clip::None)
        .child(
            SizedBox::new(190.0, 100.0).child(
                Align::new(Alignment::TOP_LEFT).child(
                    Transform::new(Affine::translate(Offset::new(24.0, 18.0)) * Affine::scale(1.25, 1.25))
                        .child(
                            SizedBox::new(112.0, 50.0).child(
                                InkWell::new()
                                    .border_radius(BorderRadius::circular(10.0))
                                    .splash_color(p.splash)
                                    .highlight_color(p.highlight)
                                    .on_tap(|_| {})
                                    .child(
                                        DecoratedBox::new(
                                            BoxDecoration::new()
                                                .with_border(p.outline)
                                                .with_border_radius(BorderRadius::circular(10.0)),
                                        )
                                        .child(Align::new(Alignment::CENTER).child(Text::new("Scaled"))),
                                    ),
                            ),
                        ),
                ),
            ),
        )
        .into_widget()
}

fn ink_showcase(theme: &ThemeData) -> Widget {
    let p = ShowcasePalette::from_theme(theme);
    let top_row = Row::new([circular_material_card(&p), layered_material_card(&p)])
        .spacing(16.0)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .into_widget();
    let bottom_row = Row::new([uncontained_material_card(&p), transformed_material_card(&p)])
        .spacing(16.0)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .into_widget();

    Scaffold::new()
        .body(
            Padding::new(EdgeInsets::all(20.0)).child(
                Column::new([top_row, bottom_row])
                    .spacing(16.0)
                    .cross_axis_alignment(CrossAxisAlignment::Start),
            ),
        )
        .into_widget()
}

fn render_ink_showcase(theme: ThemeData) -> Vec<u8> {
    let home = ink_showcase(&theme);
    let mut t = WidgetTester::with_size(Size::new(f64::from(WIDTH), f64::from(HEIGHT)));
    t.pump_widget(MaterialApp::new(home).theme(theme)).unwrap();
    t.pump_and_settle().unwrap();

    // Press all four InkWells concurrently with separate pointers (slightly
    // off-center on contained wells to show ripple origin + clipping).
    let inks = t.find_by_type::<InkWell>();
    assert_eq!(inks.len(), 4);
    let rects: Vec<_> = inks.iter().map(|&e| t.global_rect(e).unwrap()).collect();

    let _g0 = t.start_gesture(Offset::new(rects[0].left + 28.0, rects[0].top + 32.0));
    let _g1 = t.start_gesture(Offset::new(rects[1].left + 26.0, rects[1].center().dy));
    let _g2 = t.start_gesture(rects[2].center());
    let _g3 = t.start_gesture(Offset::new(rects[3].left + 24.0, rects[3].center().dy));

    // Advance deterministically so highlights and growing ripples are clearly visible.
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(160)).unwrap();

    let list = t.display_list().unwrap();
    let mut scene = vello::Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, WIDTH, HEIGHT)
}

#[test]
fn material_ink_on_surface_light() {
    let rgba = render_ink_showcase(ThemeData::light());
    assert_golden!("material/ink_on_material_light", rgba, WIDTH, HEIGHT);
}

#[test]
fn material_ink_on_surface_dark() {
    let rgba = render_ink_showcase(ThemeData::dark());
    assert_golden!("material/ink_on_material_dark", rgba, WIDTH, HEIGHT);
}
