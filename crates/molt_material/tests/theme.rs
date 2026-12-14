//! Theme lookup and nesting, `MaterialApp` theme modes, `AnimatedTheme`,
//! `Material` painting and `Icon`.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, app, drawn, same_color};
use molt_core::{Color, Rect};
use molt_material::{
    Brightness, ColorScheme, Icon, IconTheme, IconThemeData, Icons, Material, MaterialApp, MaterialShape,
    Theme, ThemeData, ThemeMode, apply_surface_tint, surface_tint_opacity,
};
use molt_paint::PaintStyle;
use molt_widgets::testing::WidgetTester;
use molt_widgets::{Builder, DefaultTextStyle, IntoWidget, SizedBox, Widget};

/// A widget that records the theme it sees.
fn probe(seen: Rc<RefCell<Vec<Rc<ThemeData>>>>) -> Widget {
    Builder::new(move |cx| {
        seen.borrow_mut().push(Theme::of(cx));
        SizedBox::shrink().into_widget()
    })
    .into_widget()
}

#[test]
fn theme_of_falls_back_to_light() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut t = WidgetTester::new();
    t.pump_widget(probe(Rc::clone(&seen))).unwrap();
    let theme = seen.borrow().last().cloned().unwrap();
    assert_eq!(theme.brightness, Brightness::Light);
    assert_eq!(theme.color_scheme, ColorScheme::light());
}

#[test]
fn nested_theme_overrides_and_rebuilds_dependents() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut t = WidgetTester::new();
    let custom = ThemeData::from_seed(Color::from_argb32(0xFF00_6E1C), Brightness::Light);
    let tree = |inner: ThemeData| Theme {
        data: Rc::new(ThemeData::dark()),
        child: Theme {
            data: Rc::new(inner),
            child: probe(Rc::clone(&seen)),
        }
        .into_widget(),
    };
    t.pump_widget(tree(custom.clone())).unwrap();
    assert_eq!(seen.borrow().last().unwrap().color_scheme, custom.color_scheme);
    let before = seen.borrow().len();
    t.pump_widget(tree(ThemeData::light())).unwrap();
    assert!(seen.borrow().len() > before);
    assert_eq!(seen.borrow().last().unwrap().color_scheme, ColorScheme::light());
}

#[test]
fn theme_sets_icon_theme() {
    let seen = Rc::new(RefCell::new(None));
    let s = Rc::clone(&seen);
    let mut t = WidgetTester::new();
    t.pump_widget(Theme {
        data: Rc::new(ThemeData::dark()),
        child: Builder::new(move |cx| {
            *s.borrow_mut() = Some(IconTheme::of(cx));
            SizedBox::shrink().into_widget()
        })
        .into_widget(),
    })
    .unwrap();
    let icon = seen.borrow().unwrap();
    assert_eq!(icon.color, Some(ColorScheme::dark().on_surface_variant));
    assert_eq!(icon.size, Some(24.0));
}

#[test]
fn material_app_theme_modes_and_text_style() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let style = Rc::new(RefCell::new(None));
    let st = Rc::clone(&style);
    let s = Rc::clone(&seen);
    let mut t = WidgetTester::new();
    let make = |mode: ThemeMode| {
        let s = Rc::clone(&s);
        let st = Rc::clone(&st);
        MaterialApp::new(Builder::new(move |cx| {
            s.borrow_mut().push(Theme::of(cx));
            *st.borrow_mut() = Some(DefaultTextStyle::of(cx).style);
            SizedBox::shrink().into_widget()
        }))
        .theme(ThemeData::light())
        .dark_theme(ThemeData::dark())
        .theme_mode(mode)
    };
    t.pump_widget(make(ThemeMode::Light)).unwrap();
    assert_eq!(seen.borrow().last().unwrap().brightness, Brightness::Light);
    let body = style.borrow().clone().unwrap();
    assert_eq!(body.font_size, Some(14.0));
    assert_eq!(body.color, Some(ColorScheme::light().on_surface));

    // Switching to dark animates over 200 ms.
    t.pump_widget(make(ThemeMode::Dark)).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let mid = seen.borrow().last().unwrap().color_scheme.surface;
    assert!(
        mid != ColorScheme::light().surface && mid != ColorScheme::dark().surface,
        "{mid:?}"
    );
    t.pump_and_settle().unwrap();
    assert_eq!(seen.borrow().last().unwrap().brightness, Brightness::Dark);
}

#[test]
fn material_paints_shadow_tint_shape_and_border() {
    let s = ColorScheme::light();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new()
        .color(s.surface)
        .surface_tint_color(s.primary)
        .elevation(3.0)
        .shape(MaterialShape::rounded(8.0))
        .side(molt_paint::BorderSide::new(s.outline, 2.0))
        .child(SizedBox::new(100.0, 40.0))))
        .unwrap();
    let ops = drawn(&t);
    let tinted = apply_surface_tint(s.surface, Some(s.primary), 3.0);
    assert_eq!(surface_tint_opacity(3.0), 0.08);
    assert!(ops.iter().any(
        |d| matches!(d, Drawn::Shadow(b, _, e) if *e == 3.0 && *b == Rect::from_ltwh(0.0, 0.0, 100.0, 40.0))
    ));
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 0.0, 100.0, 40.0) && r.top_left.x == 8.0 && same_color(p.color, tinted))));
    // The border is stroked inside the shape.
    assert!(ops.iter().any(|d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(1.0, 1.0, 98.0, 38.0) && r.top_left.x == 7.0
            && p.style == PaintStyle::Stroke && same_color(p.color, s.outline))));
    // Shadow first, then fill, then border.
    let order: Vec<usize> = [
        ops.iter().position(|d| matches!(d, Drawn::Shadow(..))),
        ops.iter().position(|d| same_color(d.color(), tinted)),
        ops.iter().position(|d| same_color(d.color(), s.outline)),
    ]
    .into_iter()
    .map(Option::unwrap)
    .collect();
    assert!(order[0] < order[1] && order[1] < order[2], "{order:?}");
}

#[test]
fn circle_material_paints_an_oval() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(Material::new()
        .color(Color::from_argb32(0xFF11_2233))
        .shape(MaterialShape::Circle)
        .child(SizedBox::new(40.0, 40.0))))
        .unwrap();
    assert!(
        drawn(&t)
            .iter()
            .any(|d| matches!(d, Drawn::Oval(r, _) if *r == Rect::from_ltwh(0.0, 0.0, 40.0, 40.0)))
    );
}

#[test]
fn icon_uses_icon_theme_size_and_color() {
    let red = Color::from_argb32(0xFFFF_0000);
    let mut t = WidgetTester::new();
    t.pump_widget(app(IconTheme::merge(
        IconThemeData::new().with_color(red).with_size(48.0),
        Icon::new(Icons::star()),
    )))
    .unwrap();
    let e = t.find_by_type::<Icon>()[0];
    assert_eq!(t.rect(e).unwrap(), Rect::from_ltwh(0.0, 0.0, 48.0, 48.0));
    let paths: Vec<_> = drawn(&t)
        .into_iter()
        .filter_map(|d| match d {
            Drawn::Path(b, _, p) => Some((b, p.color)),
            _ => None,
        })
        .collect();
    assert!(!paths.is_empty());
    for (b, c) in &paths {
        assert!(same_color(*c, red));
        assert!(
            b.left >= 0.0 && b.top >= 0.0 && b.right <= 48.0 && b.bottom <= 48.0,
            "{b:?}"
        );
        // Scaled by 2 from the 24 box: the star spans most of the icon.
        assert!(b.width() > 30.0, "{b:?}");
    }

    // An explicit size and color win.
    t.pump_widget(app(Icon::new(Icons::star()).size(18.0).color(Color::BLACK)))
        .unwrap();
    let e = t.find_by_type::<Icon>()[0];
    assert_eq!(t.rect(e).unwrap().size(), molt_core::Size::new(18.0, 18.0));
    assert!(
        drawn(&t)
            .iter()
            .any(|d| matches!(d, Drawn::Path(_, _, p) if same_color(p.color, Color::BLACK)))
    );
}

#[test]
fn arrow_icons_mirror_in_rtl() {
    let mut ltr = WidgetTester::new();
    ltr.pump_widget(app(Icon::new(Icons::arrow_back()))).unwrap();
    let mut rtl = WidgetTester::new();
    rtl.pump_widget(
        MaterialApp::new(
            molt_widgets::Align::new(molt_core::Alignment::TOP_LEFT).child(Icon::new(Icons::arrow_back())),
        )
        .text_direction(molt_core::TextDirection::Rtl),
    )
    .unwrap();
    let bounds = |t: &WidgetTester| {
        drawn(t)
            .into_iter()
            .find_map(|d| match d {
                Drawn::Path(b, p, _) => Some((b, p)),
                _ => None,
            })
            .unwrap()
    };
    let ((a, pa), (b, pb)) = (bounds(&ltr), bounds(&rtl));
    assert_eq!(
        rtl.rect(rtl.find_by_type::<Icon>()[0]).unwrap(),
        Rect::from_ltwh(0.0, 0.0, 24.0, 24.0)
    );
    // Mirrored about the icon's vertical center line.
    assert!(
        (b.left - (24.0 - a.right)).abs() < 1e-9 && (b.right - (24.0 - a.left)).abs() < 1e-9,
        "{a:?} {b:?}"
    );
    // The arrow is symmetric in its bounds, so compare the paths: the
    // mirrored one is different.
    assert_ne!(pa, pb);
}

#[test]
fn theme_data_lerp_endpoints() {
    let a = ThemeData::light();
    let b = ThemeData::dark();
    assert_eq!(ThemeData::lerp(&a, &b, 0.0).color_scheme, a.color_scheme);
    assert_eq!(ThemeData::lerp(&a, &b, 1.0).color_scheme, b.color_scheme);
}
