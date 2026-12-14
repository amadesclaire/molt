//! `Scaffold`, `AppBar`, `Card`, `Divider`, `ListTile`, `Chip`, `Badge` and
//! `NavigationBar`: layout rects, colors and callbacks.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, app, drawn, same_color, text_width};
use molt_core::{Offset, Rect, Size};
use molt_material::{
    AppBar, Badge, Card, Chip, ColorScheme, Divider, FloatingActionButton, FloatingActionButtonLocation,
    Icon, IconButton, Icons, ListTile, MaterialApp, NavigationBar, NavigationBarState, NavigationDestination,
    Scaffold, TextTheme, VerticalDivider,
};
use molt_paint::PaintStyle;
use molt_widgets::testing::WidgetTester;
use molt_widgets::{Column, IntoWidget, RichText, SizedBox, Text, Widget};

fn scheme() -> ColorScheme {
    ColorScheme::light()
}

fn has(ops: &[Drawn], f: impl Fn(&Drawn) -> bool) -> bool {
    ops.iter().any(f)
}

fn rect_of<W: 'static>(t: &WidgetTester, index: usize) -> Rect {
    t.rect(t.find_by_type::<W>()[index]).unwrap()
}

fn destinations() -> Vec<NavigationDestination> {
    vec![
        NavigationDestination::new(Icon::new(Icons::home()), "Home"),
        NavigationDestination::new(Icon::new(Icons::search()), "Search"),
        NavigationDestination::new(Icon::new(Icons::settings()), "Settings"),
    ]
}

fn full_scaffold(location: FloatingActionButtonLocation) -> Widget {
    MaterialApp::new(
        Scaffold::new()
            .app_bar(AppBar::new().title(Text::new("Title")))
            .body(SizedBox::expand())
            .floating_action_button(FloatingActionButton::new(Icon::new(Icons::add())).on_pressed(|_| {}))
            .floating_action_button_location(location)
            .bottom_navigation_bar(NavigationBar::new(destinations())),
    )
    .into_widget()
}

#[test]
fn scaffold_places_its_parts() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(full_scaffold(FloatingActionButtonLocation::EndFloat))
        .unwrap();
    assert_eq!(rect_of::<AppBar>(&t, 0), Rect::from_ltwh(0.0, 0.0, 800.0, 64.0));
    assert_eq!(
        rect_of::<NavigationBar>(&t, 0),
        Rect::from_ltwh(0.0, 520.0, 800.0, 80.0)
    );
    // SizedBox 0 is the route's modal barrier.
    assert_eq!(
        rect_of::<SizedBox>(&t, 1),
        Rect::from_ltwh(0.0, 64.0, 800.0, 456.0)
    );
    // The 56 x 56 button floats 16 from the end and from the bar.
    assert_eq!(
        rect_of::<FloatingActionButton>(&t, 0),
        Rect::from_ltwh(800.0 - 16.0 - 56.0, 520.0 - 16.0 - 56.0, 56.0, 56.0)
    );
    let ops = drawn(&t);
    // Background, app bar and navigation bar colors.
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 0.0, 800.0, 600.0) && same_color(p.color, s.surface))));
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 520.0, 800.0, 80.0) && same_color(p.color, s.surface_container))));
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(728.0, 448.0, 56.0, 56.0) && same_color(p.color, s.primary_container)
            && r.top_left.x == 16.0)));
}

#[test]
fn scaffold_fab_locations() {
    let mut t = WidgetTester::new();
    t.pump_widget(full_scaffold(FloatingActionButtonLocation::CenterFloat))
        .unwrap();
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).left, 372.0);
    t.pump_widget(full_scaffold(FloatingActionButtonLocation::StartFloat))
        .unwrap();
    assert_eq!(rect_of::<FloatingActionButton>(&t, 0).left, 16.0);
}

#[test]
fn scaffold_without_bars_gives_body_everything() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(Scaffold::new().body(SizedBox::expand())))
        .unwrap();
    assert_eq!(
        rect_of::<SizedBox>(&t, 0),
        Rect::from_ltwh(0.0, 0.0, 800.0, 600.0)
    );
}

#[test]
fn app_bar_title_leading_and_actions() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new().app_bar(AppBar::new().title(Text::new("Title"))),
    ))
    .unwrap();
    // Title: 16 from the start, centered in 64 (title large is 28 high).
    let title = rect_of::<RichText>(&t, 0);
    assert_eq!((title.left, title.top, title.height()), (16.0, 18.0, 28.0));
    let glyph = drawn(&t)
        .into_iter()
        .find(|d| matches!(d, Drawn::Glyphs(..)))
        .unwrap();
    assert!(same_color(glyph.color(), s.on_surface));

    t.pump_widget(MaterialApp::new(
        Scaffold::new().app_bar(
            AppBar::new()
                .leading(IconButton::new(Icon::new(Icons::menu())).on_pressed(|_| {}))
                .title(Text::new("Title"))
                .actions([
                    IconButton::new(Icon::new(Icons::search()))
                        .on_pressed(|_| {})
                        .into_widget(),
                    IconButton::new(Icon::new(Icons::more_vert()))
                        .on_pressed(|_| {})
                        .into_widget(),
                ]),
        ),
    ))
    .unwrap();
    // Leading: a 48 button centered in the 56 slot.
    assert_eq!(
        rect_of::<IconButton>(&t, 0),
        Rect::from_ltwh(4.0, 8.0, 48.0, 48.0)
    );
    assert_eq!(rect_of::<RichText>(&t, 0).left, 56.0 + 16.0);
    assert_eq!(
        rect_of::<IconButton>(&t, 1),
        Rect::from_ltwh(800.0 - 96.0, 8.0, 48.0, 48.0)
    );
    assert_eq!(
        rect_of::<IconButton>(&t, 2),
        Rect::from_ltwh(800.0 - 48.0, 8.0, 48.0, 48.0)
    );
    // Leading icon in on-surface, actions in on-surface-variant.
    let paths: Vec<_> = drawn(&t)
        .into_iter()
        .filter_map(|d| match d {
            Drawn::Path(b, _, p) => Some((b, p.color)),
            _ => None,
        })
        .collect();
    assert!(
        paths
            .iter()
            .any(|(b, c)| b.left < 56.0 && same_color(*c, s.on_surface))
    );
    assert!(
        paths
            .iter()
            .any(|(b, c)| b.left > 700.0 && same_color(*c, s.on_surface_variant))
    );
}

#[test]
fn centered_app_bar_title() {
    let mut t = WidgetTester::new();
    t.pump_widget(MaterialApp::new(
        Scaffold::new().app_bar(AppBar::new().title(Text::new("Title")).center_title(true)),
    ))
    .unwrap();
    let w = text_width(TextTheme::material_2021().title_large, "Title");
    assert_eq!(rect_of::<RichText>(&t, 0).left, (800.0 - w) / 2.0);
}

#[test]
fn card_variants() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Card::new(SizedBox::new(100.0, 50.0)))).unwrap();
    assert_eq!(rect_of::<Card>(&t, 0), Rect::from_ltwh(0.0, 0.0, 108.0, 58.0));
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(4.0, 4.0, 100.0, 50.0) && r.top_left.x == 12.0
            && same_color(p.color, s.surface_container_low))));
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::Shadow(b, _, e) if *e == 1.0 && *b == Rect::from_ltwh(4.0, 4.0, 100.0, 50.0))
    ));

    t.pump_widget(app(Card::filled(SizedBox::new(100.0, 50.0))))
        .unwrap();
    let ops = drawn(&t);
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, s.surface_container_highest))
    ));
    assert!(!has(&ops, |d| matches!(d, Drawn::Shadow(..))));

    t.pump_widget(app(Card::outlined(SizedBox::new(100.0, 50.0))))
        .unwrap();
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(4.5, 4.5, 99.0, 49.0) && p.style == PaintStyle::Stroke
            && p.stroke_width == 1.0 && same_color(p.color, s.outline_variant))));
}

#[test]
fn dividers() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        SizedBox::new(200.0, 100.0).child(Column::new([Divider::new().into_widget()]))
    ))
    .unwrap();
    assert_eq!(rect_of::<Divider>(&t, 0), Rect::from_ltwh(0.0, 0.0, 200.0, 16.0));
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::Rect(r, p)
        if *r == Rect::from_ltwh(0.0, 7.5, 200.0, 1.0) && same_color(p.color, s.outline_variant))));

    t.pump_widget(app(SizedBox::new(200.0, 100.0).child(Column::new([
        Divider::new()
            .indent(10.0)
            .end_indent(20.0)
            .thickness(2.0)
            .into_widget(),
    ]))))
    .unwrap();
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::Rect(r, _) if *r == Rect::from_ltwh(10.0, 7.0, 170.0, 2.0))
    ));

    t.pump_widget(app(
        SizedBox::new(100.0, 100.0).child(molt_widgets::Row::new([VerticalDivider::new().into_widget()]))
    ))
    .unwrap();
    assert_eq!(
        rect_of::<VerticalDivider>(&t, 0),
        Rect::from_ltwh(0.0, 0.0, 16.0, 100.0)
    );
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::Rect(r, _) if *r == Rect::from_ltwh(7.5, 0.0, 1.0, 100.0))
    ));
}

fn tiles(children: Vec<Widget>) -> Widget {
    app(SizedBox::new(400.0, 600.0).child(Column::new(children)))
}

#[test]
fn list_tile_heights() {
    let mut t = WidgetTester::new();
    t.pump_widget(tiles(vec![
        ListTile::new().title(Text::new("One")).into_widget(),
        ListTile::new()
            .title(Text::new("Two"))
            .subtitle(Text::new("Sub"))
            .into_widget(),
        ListTile::new()
            .title(Text::new("Three"))
            .subtitle(Text::new("Sub"))
            .three_line(true)
            .into_widget(),
        ListTile::new()
            .title(Text::new("Dense"))
            .dense(true)
            .into_widget(),
        ListTile::new()
            .title(Text::new("Dense two"))
            .subtitle(Text::new("Sub"))
            .dense(true)
            .into_widget(),
    ]))
    .unwrap();
    let heights: Vec<f64> = (0..5).map(|i| rect_of::<ListTile>(&t, i).height()).collect();
    assert_eq!(heights, vec![56.0, 72.0, 88.0, 48.0, 64.0]);
    assert_eq!(rect_of::<ListTile>(&t, 0).width(), 400.0);
}

#[test]
fn list_tile_layout_and_colors() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(tiles(vec![
        ListTile::new()
            .leading(Icon::new(Icons::person()))
            .title(Text::new("Name"))
            .trailing(Icon::new(Icons::chevron_right()))
            .into_widget(),
    ]))
    .unwrap();
    assert_eq!(rect_of::<Icon>(&t, 0), Rect::from_ltwh(16.0, 16.0, 24.0, 24.0));
    assert_eq!(
        rect_of::<Icon>(&t, 1),
        Rect::from_ltwh(400.0 - 24.0 - 24.0, 16.0, 24.0, 24.0)
    );
    let title = rect_of::<RichText>(&t, 0);
    assert_eq!(title.left, 16.0 + 24.0 + 16.0);
    // Body large: 24 high, centered in 56.
    assert_eq!(title.top, 16.0);
    let ops = drawn(&t);
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, s.on_surface))
    ));
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::Path(_, _, p) if same_color(p.color, s.on_surface_variant))
    ));

    t.pump_widget(tiles(vec![
        ListTile::new()
            .leading(Icon::new(Icons::person()))
            .title(Text::new("Name"))
            .selected(true)
            .into_widget(),
    ]))
    .unwrap();
    let ops = drawn(&t);
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, s.primary))
    ));
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::Path(_, _, p) if same_color(p.color, s.primary))
    ));
}

#[test]
fn list_tile_tap_and_hover() {
    let s = scheme();
    let taps = Rc::new(Cell::new(0));
    let c = Rc::clone(&taps);
    let mut t = WidgetTester::new();
    t.pump_widget(tiles(vec![
        ListTile::new()
            .title(Text::new("Tap"))
            .on_tap(move |_| c.set(c.get() + 1))
            .into_widget(),
    ]))
    .unwrap();
    t.tap_at(Offset::new(200.0, 28.0));
    assert_eq!(taps.get(), 1);
    t.hover_at(Offset::new(200.0, 28.0));
    t.pump_and_settle().unwrap();
    let hover = s.on_surface.scale_alpha(0.08);
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(0.0, 0.0, 400.0, 56.0) && same_color(p.color, hover))));
}

#[test]
fn disabled_list_tile_is_grey_and_ignores_taps() {
    let s = scheme();
    let taps = Rc::new(Cell::new(0));
    let c = Rc::clone(&taps);
    let mut t = WidgetTester::new();
    t.pump_widget(tiles(vec![
        ListTile::new()
            .title(Text::new("Off"))
            .enabled(false)
            .on_tap(move |_| c.set(c.get() + 1))
            .into_widget(),
    ]))
    .unwrap();
    t.tap_at(Offset::new(200.0, 28.0));
    assert_eq!(taps.get(), 0);
    let grey = s.on_surface.scale_alpha(0.38);
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, grey))
    ));
}

#[test]
fn chip_geometry() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Chip::new(Text::new("Chip")))).unwrap();
    let w = text_width(TextTheme::material_2021().label_large, "Chip");
    assert_eq!(rect_of::<Chip>(&t, 0), Rect::from_ltwh(0.0, 0.0, w + 32.0, 48.0));
    let visual = rect_of::<molt_material::Material>(&t, 0);
    assert_eq!(visual, Rect::from_ltwh(0.0, 8.0, w + 32.0, 32.0));
    assert_eq!(rect_of::<RichText>(&t, 0).left, 16.0);
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == visual.deflate(0.5) && r.top_left.x == 7.5 && p.style == PaintStyle::Stroke
            && same_color(p.color, s.outline_variant))));

    t.pump_widget(app(Chip::new(Text::new("Chip"))
        .avatar(Icon::new(Icons::star()))
        .on_deleted(|_| {})))
        .unwrap();
    assert_eq!(
        rect_of::<Chip>(&t, 0).width(),
        8.0 + 18.0 + 8.0 + w + 8.0 + 18.0 + 8.0
    );
    assert_eq!(rect_of::<Icon>(&t, 0), Rect::from_ltwh(8.0, 15.0, 18.0, 18.0));
}

#[test]
fn chip_delete_and_press() {
    let deleted = Rc::new(Cell::new(0));
    let pressed = Rc::new(Cell::new(0));
    let (d, p) = (Rc::clone(&deleted), Rc::clone(&pressed));
    let mut t = WidgetTester::new();
    t.pump_widget(app(Chip::new(Text::new("Chip"))
        .on_deleted(move |_| d.set(d.get() + 1))
        .on_pressed(move |_| p.set(p.get() + 1))))
        .unwrap();
    let chip = rect_of::<Chip>(&t, 0);
    t.tap_at(Offset::new(chip.right - 8.0 - 9.0, 24.0));
    assert_eq!((deleted.get(), pressed.get()), (1, 0));
    t.tap_at(Offset::new(20.0, 24.0));
    assert_eq!((deleted.get(), pressed.get()), (1, 1));
}

#[test]
fn badges() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Badge::new(SizedBox::new(24.0, 24.0)))).unwrap();
    assert_eq!(rect_of::<Badge>(&t, 0), Rect::from_ltwh(0.0, 0.0, 24.0, 24.0));
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(18.0, 0.0, 6.0, 6.0) && same_color(p.color, s.error))));

    t.pump_widget(app(Badge::count(3, SizedBox::new(24.0, 24.0))))
        .unwrap();
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(12.0, -4.0, 16.0, 16.0) && same_color(p.color, s.error))));
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::Glyphs(_, c) if same_color(*c, s.on_error))
    ));

    t.pump_widget(app(Badge::count(1234, SizedBox::new(24.0, 24.0))))
        .unwrap();
    let w = text_width(TextTheme::material_2021().label_small, "999+");
    let badge = drawn(&t)
        .into_iter()
        .find(|d| same_color(d.color(), s.error))
        .unwrap()
        .bounds();
    assert_eq!(badge, Rect::from_ltwh(12.0, -4.0, w + 8.0, 16.0));

    t.pump_widget(app(Badge::count(3, SizedBox::new(24.0, 24.0)).visible(false)))
        .unwrap();
    assert!(!has(&drawn(&t), |d| same_color(d.color(), s.error)));
}

fn nav_app(selected: usize, log: Rc<Cell<Option<usize>>>) -> Widget {
    MaterialApp::new(
        Scaffold::new().bottom_navigation_bar(
            NavigationBar::new(destinations())
                .selected_index(selected)
                .on_destination_selected(move |_, i| log.set(Some(i))),
        ),
    )
    .into_widget()
}

fn indicator_rects(t: &WidgetTester, color: molt_core::Color) -> Vec<Rect> {
    drawn(t)
        .into_iter()
        .filter_map(|d| match d {
            Drawn::RRect(r, p) if same_color(p.color, color) => Some(r.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn navigation_bar_layout_and_indicator() {
    let s = scheme();
    let log = Rc::new(Cell::new(None));
    let mut t = WidgetTester::new();
    t.pump_widget(nav_app(0, Rc::clone(&log))).unwrap();
    let cell = 800.0 / 3.0;
    // Indicator 64 x 32 centered in the first cell; content (32 + 4 + 16)
    // centered in 80.
    let rects = indicator_rects(&t, s.secondary_container);
    assert_eq!(rects.len(), 1);
    let r = rects[0];
    assert!((r.center().dx - cell / 2.0).abs() < 1e-9, "{r:?}");
    assert_eq!((r.width(), r.height(), r.top), (64.0, 32.0, 520.0 + 14.0));
    // Labels: selected on-surface, others on-surface-variant.
    let glyphs: Vec<_> = drawn(&t)
        .into_iter()
        .filter_map(|d| match d {
            Drawn::Glyphs(o, c) => Some((o, c)),
            _ => None,
        })
        .collect();
    assert!(
        glyphs
            .iter()
            .any(|(o, c)| o.dx < cell && same_color(*c, s.on_surface))
    );
    assert!(
        glyphs
            .iter()
            .any(|(o, c)| o.dx > cell && same_color(*c, s.on_surface_variant))
    );
    // Selected icon on-secondary-container.
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::Path(b, _, p)
        if b.left < cell && same_color(p.color, s.on_secondary_container))));
}

#[test]
fn navigation_bar_tap_selects_and_indicator_grows() {
    let s = scheme();
    let log = Rc::new(Cell::new(None));
    let mut t = WidgetTester::new();
    t.pump_widget(nav_app(0, Rc::clone(&log))).unwrap();
    t.tap_at(Offset::new(400.0, 560.0));
    assert_eq!(log.get(), Some(1));
    t.pump_widget(nav_app(1, Rc::clone(&log))).unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let rects = indicator_rects(&t, s.secondary_container.scale_alpha(0.6));
    let any = drawn(&t)
        .into_iter()
        .filter_map(|d| match d {
            Drawn::RRect(r, p) if p.color.r == s.secondary_container.r && r.rect.height() == 32.0 => {
                Some(r.rect)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let _ = rects;
    assert_eq!(any.len(), 1, "{any:?}");
    let mid = any[0];
    assert!(mid.width() > 25.0 && mid.width() < 64.0, "{mid:?}");
    assert!((mid.center().dx - 400.0).abs() < 1e-9);
    t.pump_and_settle().unwrap();
    let e = t.find_by_type::<NavigationBar>()[0];
    assert_eq!(
        t.state(e, |s: &NavigationBarState| (s.selection(0), s.selection(1))),
        Some((0.0, 1.0))
    );
    let rects = indicator_rects(&t, s.secondary_container);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].size(), Size::new(64.0, 32.0));
}
