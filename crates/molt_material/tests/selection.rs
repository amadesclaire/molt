//! Selection controls and progress indicators: sizes, painting in both
//! states, toggling by tap and key, animation, slider input.

#![allow(clippy::unwrap_used, clippy::float_cmp, reason = "tests")]

mod common;

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Duration;

use common::{Drawn, app, drawn, same_color};
use molt_core::{Offset, Rect, Size};
use molt_material::{
    Checkbox, CheckboxState, CircularProgressIndicator, ColorScheme, LinearProgressIndicator, Radio,
    RadioState, Slider, Switch, SwitchState,
};
use molt_paint::PaintStyle;
use molt_widgets::testing::WidgetTester;
use molt_widgets::{IntoWidget, LogicalKey, SizedBox, StatefulBuilder, Widget};

fn scheme() -> ColorScheme {
    ColorScheme::light()
}

fn has(ops: &[Drawn], f: impl Fn(&Drawn) -> bool) -> bool {
    ops.iter().any(f)
}

/// A checkbox that keeps its own value, recording every change.
fn live_checkbox(tristate: bool, log: Rc<RefCell<Vec<Option<bool>>>>) -> Widget {
    StatefulBuilder::new(Some(false), move |_cx, value: &Option<bool>, handle| {
        let log = Rc::clone(&log);
        let base = if tristate {
            Checkbox::tristate(*value)
        } else {
            Checkbox::new(value.unwrap_or(false))
        };
        base.autofocus(true)
            .on_changed(move |cx, v| {
                log.borrow_mut().push(v);
                handle.set_state(cx, |s| s.value = v);
            })
            .into_widget()
    })
    .into_widget()
}

#[test]
fn checkbox_sizes_and_unchecked_paint() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Checkbox::new(false).on_changed(|_, _| {})))
        .unwrap();
    let e = t.find_by_type::<Checkbox>()[0];
    assert_eq!(t.rect(e).unwrap(), Rect::from_ltwh(0.0, 0.0, 48.0, 48.0));
    let ops = drawn(&t);
    // The 18 x 18 box, stroked 2 wide on its inside: a 16 x 16 rrect.
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(16.0, 16.0, 16.0, 16.0)
            && p.style == PaintStyle::Stroke && p.stroke_width == 2.0 && same_color(p.color, s.on_surface_variant))));
    assert!(!has(&ops, |d| same_color(d.color(), s.primary)));
}

#[test]
fn checkbox_checked_paint() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Checkbox::new(true).on_changed(|_, _| {})))
        .unwrap();
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(15.0, 15.0, 18.0, 18.0) && p.style == PaintStyle::Fill
            && same_color(p.color, s.primary) && r.top_left.x == 2.0)));
    // The check: from (0.15, 0.45) through (0.4, 0.7) to (0.85, 0.25) of the box.
    let check = ops
        .iter()
        .find_map(|d| match d {
            Drawn::Path(b, _, p) if same_color(p.color, s.on_primary) => Some(*b),
            _ => None,
        })
        .unwrap();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(close(check.left, 15.0 + 18.0 * 0.15), "{check:?}");
    assert!(close(check.right, 15.0 + 18.0 * 0.85), "{check:?}");
    assert!(close(check.top, 15.0 + 18.0 * 0.25), "{check:?}");
    assert!(close(check.bottom, 15.0 + 18.0 * 0.7), "{check:?}");
}

#[test]
fn checkbox_tristate_mixed_shows_dash() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Checkbox::tristate(None).on_changed(|_, _| {})))
        .unwrap();
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::Line(a, b, p)
        if same_color(p.color, s.on_primary) && *a == Offset::new(15.0 + 3.6, 24.0) && *b == Offset::new(15.0 + 14.4, 24.0))));
}

#[test]
fn checkbox_tap_cycles_and_animates() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut t = WidgetTester::new();
    t.pump_widget(app(live_checkbox(false, Rc::clone(&log)))).unwrap();
    t.tap_at(Offset::new(24.0, 24.0));
    t.pump().unwrap();
    assert_eq!(*log.borrow(), vec![Some(true)]);
    // That frame started the ticker; this one is its zero.
    t.pump().unwrap();
    let e = t.find_by_type::<Checkbox>()[0];
    let p0 = t.state(e, |s: &CheckboxState| s.position()).unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let p1 = t.state(e, |s: &CheckboxState| s.position()).unwrap();
    assert!(p0 < p1 && p1 < 1.0, "{p0} {p1}");
    t.pump_and_settle().unwrap();
    assert_eq!(t.state(e, |s: &CheckboxState| s.position()), Some(1.0));
    // The touch target edge also toggles.
    t.tap_at(Offset::new(1.0, 1.0));
    t.pump_and_settle().unwrap();
    assert_eq!(*log.borrow(), vec![Some(true), Some(false)]);
    assert_eq!(t.state(e, |s: &CheckboxState| s.position()), Some(0.0));
}

#[test]
fn tristate_checkbox_cycles_through_mixed() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut t = WidgetTester::new();
    t.pump_widget(app(live_checkbox(true, Rc::clone(&log)))).unwrap();
    for _ in 0..3 {
        t.tap_at(Offset::new(24.0, 24.0));
        t.pump_and_settle().unwrap();
    }
    assert_eq!(*log.borrow(), vec![Some(true), None, Some(false)]);
}

#[test]
fn checkbox_space_and_enter_toggle_when_focused() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut t = WidgetTester::new();
    t.pump_widget(app(live_checkbox(false, Rc::clone(&log)))).unwrap();
    t.pump().unwrap();
    assert!(t.send_key_down_up(LogicalKey::Space));
    t.pump_and_settle().unwrap();
    assert!(t.send_key_down_up(LogicalKey::Enter));
    t.pump_and_settle().unwrap();
    assert_eq!(*log.borrow(), vec![Some(true), Some(false)]);
}

#[test]
fn checkbox_hover_and_focus_state_layers() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Checkbox::new(false).on_changed(|_, _| {})))
        .unwrap();
    t.hover_at(Offset::new(24.0, 24.0));
    t.pump_and_settle().unwrap();
    // A 40 x 40 circle, on-surface at 8% while unchecked.
    let hover = s.on_surface.scale_alpha(0.08);
    assert!(has(&drawn(&t), |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(4.0, 4.0, 40.0, 40.0) && same_color(p.color, hover))));
    t.pump_widget(app(Checkbox::new(true).on_changed(|_, _| {})))
        .unwrap();
    t.pump_and_settle().unwrap();
    let hover = s.primary.scale_alpha(0.08);
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::Oval(_, p) if same_color(p.color, hover))
    ));
}

#[test]
fn disabled_checkbox_ignores_taps_and_greys_out() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Checkbox::new(false))).unwrap();
    assert_eq!(t.tap_at(Offset::new(24.0, 24.0)), 0);
    let grey = s.on_surface.scale_alpha(0.38);
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::RRect(_, p) if same_color(p.color, grey))
    ));
    t.pump_widget(app(Checkbox::new(true))).unwrap();
    t.pump_and_settle().unwrap();
    assert!(has(
        &drawn(&t),
        |d| matches!(d, Drawn::RRect(_, p) if p.style == PaintStyle::Fill && same_color(p.color, grey))
    ));
}

#[test]
fn radio_paints_ring_and_dot() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Radio::new(1, Some(2)).on_changed(|_, _| {})))
        .unwrap();
    let e = t.find_by_type::<Radio<i32>>()[0];
    assert_eq!(t.rect(e).unwrap().size(), Size::new(48.0, 48.0));
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(16.0, 16.0, 16.0, 16.0) && p.style == PaintStyle::Stroke
            && same_color(p.color, s.on_surface_variant))));
    assert!(!has(&ops, |d| d.is_fill()
        && same_color(d.color(), s.on_surface_variant)));

    t.pump_widget(app(Radio::new(2, Some(2)).on_changed(|_, _| {})))
        .unwrap();
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(16.0, 16.0, 16.0, 16.0) && p.style == PaintStyle::Stroke && same_color(p.color, s.primary))));
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(19.5, 19.5, 9.0, 9.0) && p.style == PaintStyle::Fill && same_color(p.color, s.primary))));
}

#[test]
fn radio_group_selects_by_tap_and_animates() {
    let mut t = WidgetTester::new();
    let group = StatefulBuilder::new(Some(0_u8), |_cx, value: &Option<u8>, handle| {
        let radio = |v: u8| {
            Radio::new(v, *value)
                .on_changed(move |cx, nv| {
                    handle.set_state(cx, |s| s.value = nv);
                })
                .into_widget()
        };
        molt_widgets::Row::new([radio(0), radio(1), radio(2)]).into_widget()
    });
    t.pump_widget(app(group)).unwrap();
    let radios = t.find_by_type::<Radio<u8>>();
    assert_eq!(t.rect(radios[1]).unwrap().left, 48.0);
    t.tap_at(Offset::new(48.0 + 24.0, 24.0));
    t.pump().unwrap();
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let mid = t.state(radios[1], |s: &RadioState| s.position()).unwrap();
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    t.pump_and_settle().unwrap();
    assert_eq!(t.state(radios[0], |s: &RadioState| s.position()), Some(0.0));
    assert_eq!(t.state(radios[1], |s: &RadioState| s.position()), Some(1.0));
}

#[test]
fn toggleable_radio_clears_the_group() {
    let got = Rc::new(Cell::new(Some(9)));
    let g = Rc::clone(&got);
    let mut t = WidgetTester::new();
    t.pump_widget(app(Radio::new(1, Some(1))
        .toggleable(true)
        .on_changed(move |_, v| g.set(v))))
        .unwrap();
    t.tap_at(Offset::new(24.0, 24.0));
    assert_eq!(got.get(), None);
}

#[test]
fn switch_geometry_off_and_on() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(Switch::new(false).on_changed(|_, _| {})))
        .unwrap();
    let e = t.find_by_type::<Switch>()[0];
    assert_eq!(t.rect(e).unwrap(), Rect::from_ltwh(0.0, 0.0, 60.0, 48.0));
    let ops = drawn(&t);
    // Track 52 x 32 with a 2 px outline; thumb radius 8 at the start.
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(4.0, 8.0, 52.0, 32.0) && p.style == PaintStyle::Fill
            && same_color(p.color, s.surface_container_highest) && r.top_left.x == 16.0)));
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(5.0, 9.0, 50.0, 30.0) && p.style == PaintStyle::Stroke && same_color(p.color, s.outline))));
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(12.0, 16.0, 16.0, 16.0) && same_color(p.color, s.outline))));

    t.pump_widget(app(Switch::new(true).on_changed(|_, _| {})))
        .unwrap();
    t.pump_and_settle().unwrap();
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(4.0, 8.0, 52.0, 32.0) && same_color(p.color, s.primary))));
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(28.0, 12.0, 24.0, 24.0) && same_color(p.color, s.on_primary))));
}

#[test]
fn switch_toggles_by_tap_and_key_and_slides() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = Rc::clone(&log);
    let mut t = WidgetTester::new();
    t.pump_widget(app(StatefulBuilder::new(false, move |_cx, v: &bool, handle| {
        let l = Rc::clone(&l);
        Switch::new(*v)
            .autofocus(true)
            .on_changed(move |cx, nv| {
                l.borrow_mut().push(nv);
                handle.set_state(cx, |s| s.value = nv);
            })
            .into_widget()
    })))
    .unwrap();
    t.tap_at(Offset::new(30.0, 24.0));
    t.pump().unwrap();
    t.pump().unwrap();
    let e = t.find_by_type::<Switch>()[0];
    t.pump_duration(Duration::from_millis(100)).unwrap();
    let mid = t.state(e, |s: &SwitchState| s.position()).unwrap();
    assert!(mid > 0.0 && mid < 1.0, "{mid}");
    t.pump_and_settle().unwrap();
    assert_eq!(t.state(e, |s: &SwitchState| s.position()), Some(1.0));
    assert!(t.send_key_down_up(LogicalKey::Space));
    t.pump_and_settle().unwrap();
    assert_eq!(*log.borrow(), vec![true, false]);
    assert_eq!(t.state(e, |s: &SwitchState| s.position()), Some(0.0));
}

#[test]
fn pressed_switch_thumb_grows_to_28() {
    let mut t = WidgetTester::new();
    t.pump_widget(app(Switch::new(true).on_changed(|_, _| {})))
        .unwrap();
    let mut g = t.start_gesture(Offset::new(40.0, 24.0));
    t.pump().unwrap();
    t.pump_duration(Duration::from_millis(200)).unwrap();
    let s = scheme();
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(26.0, 10.0, 28.0, 28.0) && same_color(p.color, s.primary_container))));
    // The state layer: radius 20 around the thumb.
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(20.0, 4.0, 40.0, 40.0) && same_color(p.color, s.on_surface.scale_alpha(0.1)))));
    g.up(&mut t);
}

/// A 300 wide slider keeping its value; returns the change log.
fn live_slider(
    t: &mut WidgetTester,
    value: f64,
    divisions: Option<u32>,
    label: bool,
) -> Rc<RefCell<Vec<f64>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = Rc::clone(&log);
    t.pump_widget(app(SizedBox::new(300.0, 48.0).child(StatefulBuilder::new(
        value,
        move |_cx, v: &f64, handle| {
            let l = Rc::clone(&l);
            let mut slider = Slider::new(*v).autofocus(true).on_changed(move |cx, nv| {
                l.borrow_mut().push(nv);
                handle.set_state(cx, |s| s.value = nv);
            });
            if let Some(d) = divisions {
                slider = slider.divisions(d);
            }
            if label {
                slider = slider.label(format!("{:.0}", v * 100.0));
            }
            slider.into_widget()
        },
    ))))
    .unwrap();
    t.pump().unwrap();
    log
}

#[test]
fn slider_geometry() {
    let s = scheme();
    let mut t = WidgetTester::new();
    live_slider(&mut t, 0.5, None, false);
    let e = t.find_by_type::<Slider>()[0];
    assert_eq!(t.rect(e).unwrap(), Rect::from_ltwh(0.0, 0.0, 300.0, 48.0));
    let ops = drawn(&t);
    // Track from 24 to 276; thumb radius 10 at the middle; active track 6
    // high, inactive 4.
    assert!(has(&ops, |d| matches!(d, Drawn::Oval(r, p)
        if *r == Rect::from_ltwh(140.0, 14.0, 20.0, 20.0) && same_color(p.color, s.primary))));
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(24.0, 21.0, 126.0, 6.0) && same_color(p.color, s.primary))));
    assert!(has(&ops, |d| matches!(d, Drawn::RRect(r, p)
        if r.rect == Rect::from_ltwh(150.0, 22.0, 126.0, 4.0) && same_color(p.color, s.surface_container_highest))));
    assert!(has(&ops, |d| matches!(d, Drawn::Shadow(_, _, e) if *e == 1.0)));
}

#[test]
fn slider_tap_seeks() {
    let mut t = WidgetTester::new();
    let log = live_slider(&mut t, 0.5, None, false);
    t.tap_at(Offset::new(24.0 + 252.0 * 0.25, 24.0));
    t.pump().unwrap();
    assert_eq!(*log.borrow(), vec![0.25]);
    // Taps past the ends clamp.
    t.tap_at(Offset::new(5.0, 24.0));
    t.pump().unwrap();
    assert_eq!(log.borrow().last(), Some(&0.0));
}

#[test]
fn slider_drag_moves_by_the_drag_distance() {
    let mut t = WidgetTester::new();
    let log = live_slider(&mut t, 0.5, None, false);
    t.drag_from(Offset::new(150.0, 24.0), Offset::new(63.0, 0.0));
    t.pump().unwrap();
    let last = *log.borrow().last().unwrap();
    assert!((last - 0.75).abs() < 1e-9, "{:?}", log.borrow());
}

#[test]
fn discrete_slider_snaps() {
    let s = scheme();
    let mut t = WidgetTester::new();
    let log = live_slider(&mut t, 0.0, Some(4), false);
    t.tap_at(Offset::new(24.0 + 252.0 * 0.3, 24.0));
    t.pump().unwrap();
    assert_eq!(*log.borrow(), vec![0.25]);
    // Five tick marks of radius 1.
    let ticks = drawn(&t)
        .into_iter()
        .filter(|d| matches!(d, Drawn::Oval(r, _) if r.width() == 2.0))
        .count();
    assert_eq!(ticks, 5);
    let _ = s;
}

#[test]
fn slider_arrow_keys_step() {
    let mut t = WidgetTester::new();
    let log = live_slider(&mut t, 0.5, None, false);
    assert!(t.send_key_down_up(LogicalKey::ArrowRight));
    t.pump().unwrap();
    assert!(t.send_key_down_up(LogicalKey::ArrowLeft));
    t.pump().unwrap();
    assert!(t.send_key_down_up(LogicalKey::ArrowLeft));
    t.pump().unwrap();
    let got = log.borrow().clone();
    assert_eq!(got.len(), 3);
    assert!(
        (got[0] - 0.55).abs() < 1e-9 && (got[1] - 0.5).abs() < 1e-9 && (got[2] - 0.45).abs() < 1e-9,
        "{got:?}"
    );

    let mut t = WidgetTester::new();
    let log = live_slider(&mut t, 0.5, Some(4), false);
    t.send_key_down_up(LogicalKey::ArrowUp);
    t.pump().unwrap();
    assert_eq!(*log.borrow(), vec![0.75]);
}

#[test]
fn slider_value_indicator_shows_while_dragging() {
    let mut t = WidgetTester::new();
    live_slider(&mut t, 0.5, Some(10), true);
    assert!(t.find_by_type::<molt_widgets::Text>().is_empty());
    let mut g = t.start_gesture(Offset::new(150.0, 24.0));
    g.move_by(&mut t, Offset::new(30.0, 0.0));
    t.pump().unwrap();
    let texts = t.find_by_type::<molt_widgets::RichText>();
    assert_eq!(texts.len(), 1);
    // Above the thumb.
    let r = t.rect(texts[0]).unwrap();
    assert!(r.bottom <= 10.0, "{r:?}");
    g.up(&mut t);
    t.pump().unwrap();
    assert!(t.find_by_type::<molt_widgets::RichText>().is_empty());
}

#[test]
fn linear_progress_determinate() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(SizedBox::new(200.0, 100.0).child(
        molt_widgets::Align::new(molt_core::Alignment::TOP_LEFT).child(LinearProgressIndicator::value(0.3)),
    )))
    .unwrap();
    let e = t.find_by_type::<LinearProgressIndicator>()[0];
    assert_eq!(t.size(e).unwrap(), Size::new(200.0, 4.0));
    let ops = drawn(&t);
    assert!(has(&ops, |d| matches!(d, Drawn::Rect(r, p)
        if *r == Rect::from_ltwh(0.0, 0.0, 200.0, 4.0) && same_color(p.color, s.secondary_container))));
    assert!(has(&ops, |d| matches!(d, Drawn::Rect(r, p)
        if (r.width() - 60.0).abs() < 1e-9 && r.left == 0.0 && same_color(p.color, s.primary))));
    assert!(!t.owner().has_active_tickers());
}

#[test]
fn linear_progress_indeterminate_runs_forever() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(
        SizedBox::new(200.0, 4.0).child(LinearProgressIndicator::new())
    ))
    .unwrap();
    assert!(t.owner().has_active_tickers());
    t.pump().unwrap();
    let bars = |t: &WidgetTester| {
        drawn(t)
            .into_iter()
            .filter(|d| matches!(d, Drawn::Rect(_, p) if same_color(p.color, s.primary)))
            .map(|d| d.bounds())
            .collect::<Vec<_>>()
    };
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let a = bars(&t);
    t.pump_duration(Duration::from_millis(300)).unwrap();
    let b = bars(&t);
    assert!(!a.is_empty() && a != b, "{a:?} {b:?}");
    assert!(t.pump_and_settle_with(Duration::from_millis(16), 20).is_err());
    // A value stops the animation.
    t.pump_widget(app(
        SizedBox::new(200.0, 4.0).child(LinearProgressIndicator::value(1.0))
    ))
    .unwrap();
    t.pump().unwrap();
    assert!(!t.owner().has_active_tickers());
}

#[test]
fn indeterminate_linear_bars_follow_flutter_curves() {
    // Halfway through the first line's head interval the head is past
    // halfway (the cubic eases) and the tail has not started.
    let [(x1, w1), _] = molt_material::LinearProgressPainter::indeterminate_bars(375.0 / 1800.0, 100.0);
    assert!(x1 > 0.0 && x1 < 5.0, "{x1}");
    assert!(w1 > 45.0, "{w1}");
    let [(x, w), (x2, w2)] = molt_material::LinearProgressPainter::indeterminate_bars(0.0, 100.0);
    assert_eq!((x, w, x2, w2), (0.0, 0.0, 0.0, 0.0));
}

#[test]
fn circular_progress_determinate_and_indeterminate() {
    let s = scheme();
    let mut t = WidgetTester::new();
    t.pump_widget(app(CircularProgressIndicator::value(0.25)))
        .unwrap();
    let e = t.find_by_type::<CircularProgressIndicator>()[0];
    assert_eq!(t.size(e).unwrap(), Size::new(36.0, 36.0));
    let ops = drawn(&t);
    assert!(has(
        &ops,
        |d| matches!(d, Drawn::Arc { rect, start, sweep, paint }
        if *rect == Rect::from_ltwh(2.0, 2.0, 32.0, 32.0) && *start == -PI / 2.0 && (*sweep - PI / 2.0).abs() < 1e-12
            && paint.stroke_width == 4.0 && same_color(paint.color, s.primary))
    ));

    t.pump_widget(app(CircularProgressIndicator::new())).unwrap();
    assert!(t.owner().has_active_tickers());
    t.pump().unwrap();
    let arc = |t: &WidgetTester| {
        drawn(t).into_iter().find_map(|d| match d {
            Drawn::Arc { start, sweep, .. } => Some((start, sweep)),
            _ => None,
        })
    };
    t.pump_duration(Duration::from_millis(200)).unwrap();
    let a = arc(&t).unwrap();
    t.pump_duration(Duration::from_millis(200)).unwrap();
    let b = arc(&t).unwrap();
    assert!(a != b && a.1 > 0.0 && b.1 > 0.0, "{a:?} {b:?}");
}
