//! Buttons: sizes, padding, colors in the display list, disabled colors,
//! taps, keyboard activation and state layers.

#![allow(clippy::unwrap_used, reason = "tests")]

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, app, app_with, drawn, same_color, text_width, with_color};
use molt_core::{Offset, Rect, Size};
use molt_material::{
    ButtonStyleButton, ColorScheme, ElevatedButton, FabSize, FilledButton, FloatingActionButton, Icon,
    IconButton, Icons, InkWell, MaterialTapTargetSize, OutlinedButton, TextButton, TextTheme, ThemeData,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{LogicalKey, Text};

const LABEL: &str = "OK";

fn label_width() -> f64 {
    text_width(TextTheme::material_2021().label_large, LABEL)
}

fn counter() -> (
    Rc<Cell<u32>>,
    impl Fn(&mut molt_widgets::EventCx<'_>) + Clone + 'static,
) {
    let count = Rc::new(Cell::new(0));
    let c = Rc::clone(&count);
    (count, move |_: &mut molt_widgets::EventCx<'_>| c.set(c.get() + 1))
}

/// The rect of the visual button: the Material inside the touch target.
fn button_rect(t: &WidgetTester) -> Rect {
    let e = t.find_by_type::<molt_material::Material>()[0];
    t.rect(e).unwrap()
}

fn outer_rect(t: &WidgetTester) -> Rect {
    let e = t.find_by_type::<ButtonStyleButton>()[0];
    t.rect(e).unwrap()
}

#[test]
fn elevated_button_default_size_and_padding() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(ElevatedButton::new(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let w = label_width();
    let expected_width = (w + 48.0).max(64.0);
    // Visual button: 40 high, label plus 24 on each side; touch target 48.
    assert_eq!(button_rect(&t), Rect::from_ltwh(0.0, 4.0, expected_width, 40.0));
    assert_eq!(outer_rect(&t), Rect::from_ltwh(0.0, 0.0, expected_width, 48.0));
    // The label is centered: 24 from the left edge when wider than 64.
    let label = t.find_by_type::<molt_widgets::RichText>()[0];
    let r = t.rect(label).unwrap();
    assert_eq!(r.left, ((expected_width - w) / 2.0));
    assert_eq!(r.height(), 20.0);
    assert_eq!(r.top, 4.0 + 10.0);
}

#[test]
fn shrink_wrapped_button_is_its_visual_size() {
    let mut theme = ThemeData::light();
    theme.material_tap_target_size = MaterialTapTargetSize::ShrinkWrap;
    let mut t = WidgetTester::new();
    t.pump_widget(app_with(
        theme,
        FilledButton::new(Text::new("A")).on_pressed(|_| {}),
    ))
    .unwrap();
    // "A" is narrow: the 64 x 40 minimum wins.
    assert!(text_width(TextTheme::material_2021().label_large, "A") + 48.0 < 64.0);
    assert_eq!(outer_rect(&t), Rect::from_ltwh(0.0, 0.0, 64.0, 40.0));
}

#[test]
fn text_button_padding_is_12() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(TextButton::new(Text::new("Cancel")).on_pressed(|_| {})))
        .unwrap();
    let w = text_width(TextTheme::material_2021().label_large, "Cancel");
    assert_eq!(button_rect(&t).size(), Size::new((w + 24.0).max(64.0), 40.0));
}

#[test]
fn elevated_button_colors_from_scheme() {
    let scheme = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(ElevatedButton::new(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let ops = drawn(&t);
    let rect = button_rect(&t);
    // Background: a stadium in surface_container_low.
    let bg: Vec<_> = with_color(&ops, scheme.surface_container_low);
    assert_eq!(bg.len(), 1, "{ops:#?}");
    match &bg[0] {
        Drawn::RRect(shape, paint) => {
            assert_eq!(shape.rect, rect);
            assert_eq!(shape.top_left.x, 20.0);
            assert_eq!(paint.style, molt_paint::PaintStyle::Fill);
        }
        other => panic!("{other:?}"),
    }
    // Elevation 1 shadow in the shadow color.
    assert!(ops.iter().any(|d| matches!(d, Drawn::Shadow(r, c, e) if *r == rect && same_color(*c, scheme.shadow.scale_alpha(molt_paint::AMBIENT_ALPHA)) && *e == 1.0)));
    // Label glyphs in primary.
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, scheme.primary)))
    );
}

#[test]
fn filled_and_tonal_and_outlined_colors() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(FilledButton::new(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, s.primary)))
    );
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, s.on_primary)))
    );
    assert!(
        !ops.iter().any(|d| matches!(d, Drawn::Shadow(..))),
        "filled buttons rest at elevation 0"
    );

    t.pump_widget(app(FilledButton::tonal(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, s.secondary_container)))
    );
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, s.on_secondary_container)))
    );

    t.pump_widget(app(OutlinedButton::new(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let ops = drawn(&t);
    let rect = button_rect(&t);
    let outline: Vec<_> = ops
        .iter()
        .filter(|d| matches!(d, Drawn::RRect(_, p) if p.style == molt_paint::PaintStyle::Stroke))
        .collect();
    assert_eq!(outline.len(), 1);
    match outline[0] {
        Drawn::RRect(shape, paint) => {
            assert!(same_color(paint.color, s.outline));
            assert_eq!(paint.stroke_width, 1.0);
            assert_eq!(shape.rect, rect.deflate(0.5));
        }
        _ => unreachable!(),
    }
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, s.primary)))
    );
}

#[test]
fn disabled_colors() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(ElevatedButton::new(Text::new(LABEL)))).unwrap();
    let ops = drawn(&t);
    let disabled_background = s.on_surface.scale_alpha(0.12);
    let disabled_foreground = s.on_surface.scale_alpha(0.38);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, disabled_background)))
    );
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, disabled_foreground)))
    );
    assert!(
        !ops.iter().any(|d| matches!(d, Drawn::Shadow(..))),
        "disabled elevation is 0"
    );

    t.pump_widget(app(TextButton::new(Text::new(LABEL)))).unwrap();
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, disabled_foreground)))
    );
}

#[test]
fn tap_calls_on_pressed_and_disabled_does_not() {
    let (count, inc) = counter();
    let mut t = WidgetTester::new();
    t.pump_widget(app(ElevatedButton::new(Text::new(LABEL)).on_pressed(inc.clone())))
        .unwrap();
    let center = button_rect(&t).center();
    t.tap_at(center);
    t.pump().unwrap();
    assert_eq!(count.get(), 1);
    // A tap in the touch target padding (above the 40 px visual) counts too.
    t.tap_at(Offset::new(center.dx, 1.0));
    t.pump().unwrap();
    assert_eq!(count.get(), 2);

    let (count, _) = counter();
    t.pump_widget(app(OutlinedButton::new(Text::new(LABEL)))).unwrap();
    t.tap_at(center);
    t.pump().unwrap();
    assert_eq!(count.get(), 0);
}

#[test]
fn every_button_kind_taps() {
    type Build = Box<dyn Fn(Rc<Cell<u32>>) -> molt_widgets::Widget>;
    let builders: Vec<Build> = vec![
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                ElevatedButton::new(Text::new(LABEL)).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                FilledButton::new(Text::new(LABEL)).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                FilledButton::tonal(Text::new(LABEL)).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                OutlinedButton::new(Text::new(LABEL)).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                TextButton::new(Text::new(LABEL)).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                IconButton::new(Icon::new(Icons::add())).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
        Box::new(|c| {
            molt_widgets::IntoWidget::into_widget(
                FloatingActionButton::new(Icon::new(Icons::add())).on_pressed(move |_| c.set(c.get() + 1)),
            )
        }),
    ];
    for build in builders {
        let count = Rc::new(Cell::new(0));
        let mut t = WidgetTester::new();
        t.pump_widget(app(build(Rc::clone(&count)))).unwrap();
        t.tap_at(button_rect(&t).center());
        t.pump().unwrap();
        assert_eq!(count.get(), 1);
    }
}

fn focused_button_test(key: LogicalKey) {
    let (count, inc) = counter();
    let mut t = WidgetTester::new();
    t.pump_widget(app(FilledButton::new(Text::new(LABEL))
        .on_pressed(inc)
        .autofocus(true)))
        .unwrap();
    t.pump().unwrap();
    let ink = t.find_by_type::<InkWell>()[0];
    assert!(
        t.state(ink, |s: &molt_material::InkWellState| s.states().is_focused())
            .unwrap()
    );
    assert!(t.send_key_down_up(key));
    t.pump().unwrap();
    assert_eq!(count.get(), 1);
    // Activation plays a ripple from the center.
    assert_eq!(t.state(ink, molt_material::InkWellState::ripple_count), Some(1));
    t.pump_and_settle().unwrap();
    assert_eq!(t.state(ink, molt_material::InkWellState::ripple_count), Some(0));
}

#[test]
fn enter_activates_focused_button() {
    focused_button_test(LogicalKey::Enter);
}

#[test]
fn space_activates_focused_button() {
    focused_button_test(LogicalKey::Space);
}

#[test]
fn focus_shows_focus_state_layer() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(TextButton::new(Text::new(LABEL))
        .on_pressed(|_| {})
        .autofocus(true)))
        .unwrap();
    t.pump_and_settle().unwrap();
    let layer = s.primary.scale_alpha(0.1);
    let ops = drawn(&t);
    assert!(
        ops.iter().any(
            |d| matches!(d, Drawn::RRect(r, p) if same_color(p.color, layer) && r.rect == button_rect(&t))
        ),
        "{ops:#?}"
    );
}

#[test]
fn hover_state_layer_and_elevation() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(ElevatedButton::new(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let rect = button_rect(&t);
    t.hover_at(rect.center());
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    let hover = s.primary.scale_alpha(0.08);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::RRect(r, p) if same_color(p.color, hover) && r.rect == rect))
    );
    // Hovered elevated buttons rise to 3.
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Shadow(_, _, e) if *e == 3.0))
    );
    // Leaving removes the layer.
    t.mouse_exit();
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(
        !ops.iter()
            .any(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, hover)))
    );
}

#[test]
fn pressed_state_layer_appears_while_down() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(FilledButton::new(Text::new(LABEL)).on_pressed(|_| {})))
        .unwrap();
    let rect = button_rect(&t);
    let mut gesture = t.start_gesture(rect.center());
    // Like Flutter: the first frame starts the ticker, the next one advances it.
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let pressed = s.on_primary.scale_alpha(0.1);
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::RRect(r, p) if same_color(p.color, pressed) && r.rect == rect))
    );
    // The ripple: a circle in the same color, clipped to the button.
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Oval(_, p) if same_color(p.color, pressed)))
    );
    gesture.up(&mut t);
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(
        !ops.iter()
            .any(|d| d.paint().is_some_and(|p| same_color(p.color, pressed)))
    );
}

#[test]
fn ripple_grows_then_finishes() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(TextButton::new(Text::new("Ripple")).on_pressed(|_| {})))
        .unwrap();
    let rect = button_rect(&t);
    let start = Offset::new(rect.left + 10.0, rect.center().dy);
    t.tap_at(start);
    let mut radii = Vec::new();
    for _ in 0..8 {
        t.pump_duration(Duration::from_millis(16)).unwrap();
        let ops = drawn(&t);
        if let Some(Drawn::Oval(r, _)) = ops.iter().find(|d| matches!(d, Drawn::Oval(..))) {
            radii.push(r.width() / 2.0);
        }
    }
    assert!(radii.len() >= 6, "{radii:?}");
    assert!(radii.windows(2).all(|w| w[1] >= w[0]), "{radii:?}");
    assert!(radii.last().unwrap() > radii.first().unwrap());
    assert!(t.owner().has_active_tickers());
    let frames = t.pump_and_settle().unwrap();
    assert!(frames > 5 && frames < 60, "{frames}");
    assert!(!t.owner().has_active_tickers());
    assert!(!drawn(&t).iter().any(|d| matches!(d, Drawn::Oval(..))));
}

#[test]
fn icon_button_metrics_and_colors() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(IconButton::new(Icon::new(Icons::menu())).on_pressed(|_| {})))
        .unwrap();
    assert_eq!(outer_rect(&t), Rect::from_ltwh(0.0, 0.0, 48.0, 48.0));
    assert_eq!(button_rect(&t), Rect::from_ltwh(4.0, 4.0, 40.0, 40.0));
    let icon = t.find_by_type::<Icon>()[0];
    assert_eq!(t.rect(icon).unwrap(), Rect::from_ltwh(12.0, 12.0, 24.0, 24.0));
    let ops = drawn(&t);
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Path(_, _, p) if same_color(p.color, s.on_surface_variant)))
    );

    t.pump_widget(app(
        IconButton::filled(Icon::new(Icons::menu())).on_pressed(|_| {})
    ))
    .unwrap();
    let ops = drawn(&t);
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p) if same_color(p.color, s.primary) && r.rect == Rect::from_ltwh(4.0, 4.0, 40.0, 40.0))));
    assert!(
        ops.iter()
            .any(|d| matches!(d, Drawn::Path(_, _, p) if same_color(p.color, s.on_primary)))
    );
}

#[test]
fn fab_sizes() {
    let s = ColorScheme::light();
    let cases = [
        (FabSize::Small, 40.0, 12.0, 48.0),
        (FabSize::Regular, 56.0, 16.0, 56.0),
        (FabSize::Large, 96.0, 28.0, 96.0),
    ];
    for (size, side, radius, outer) in cases {
        let fab = match size {
            FabSize::Small => FloatingActionButton::small(Icon::new(Icons::add())),
            FabSize::Large => FloatingActionButton::large(Icon::new(Icons::add())),
            _ => FloatingActionButton::new(Icon::new(Icons::add())),
        }
        .on_pressed(|_| {});
        let mut t = WidgetTester::new();
        t.pump_widget(app(fab)).unwrap();
        assert_eq!(button_rect(&t).size(), Size::new(side, side), "{size:?}");
        assert_eq!(outer_rect(&t).size(), Size::new(outer, outer), "{size:?}");
        let ops = drawn(&t);
        let fill = ops
            .iter()
            .find(|d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, s.primary_container)))
            .unwrap();
        match fill {
            Drawn::RRect(r, _) => assert_eq!(r.top_left.x, radius),
            _ => unreachable!(),
        }
        assert!(
            ops.iter()
                .any(|d| matches!(d, Drawn::Shadow(_, _, e) if *e == 6.0))
        );
        assert!(
            ops.iter()
                .any(|d| matches!(d, Drawn::Path(_, _, p) if same_color(p.color, s.on_primary_container)))
        );
    }
}

#[test]
fn extended_fab_is_56_high_and_padded() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(FloatingActionButton::extended(
        Some(molt_widgets::IntoWidget::into_widget(Icon::new(Icons::edit()))),
        Text::new("Compose"),
    )
    .on_pressed(|_| {})))
        .unwrap();
    let w = text_width(TextTheme::material_2021().label_large, "Compose");
    assert_eq!(
        button_rect(&t).size(),
        Size::new(16.0 + 24.0 + 8.0 + w + 20.0, 56.0)
    );
}
