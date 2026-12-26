//! Forms, dropdown menus, autocomplete, segmented buttons, the range
//! slider and the list tiles with controls.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp, missing_docs)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{app, drawn, same_color};
use molt_core::{Alignment, Offset};
use molt_material::{
    Autocomplete, AutocompleteState, AutovalidateMode, ButtonSegment, CheckboxListTile, DropdownButton,
    DropdownMenu, DropdownMenuEntry, DropdownMenuItem, DropdownMenuState, Form, FormHandle, InputDecoration,
    RadioListTile, RangeSlider, RangeValues, SegmentedButton, SwitchListTile, TextButton, TextFormField,
    ThemeData,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{
    Align, Column, EditableText, GlobalKey, IntoWidget, LogicalKey, Overlay, OverlayEntry, SizedBox,
    StatefulBuilder, Text, Widget,
};

type Log = Rc<RefCell<Vec<String>>>;

fn log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

/// `child` at the top left of an overlay, `width` wide.
fn host<M>(width: f64, child: impl IntoWidget<M>) -> Widget {
    let child = Align::new(Alignment::TOP_LEFT)
        .child(SizedBox::from_options(Some(width), None).child(child))
        .into_widget();
    app(Overlay::new(vec![OverlayEntry::new(move |_| child.clone())]))
}

fn pumped(widget: Widget) -> WidgetTester {
    let mut t = WidgetTester::new();
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(widget).unwrap();
    t
}

fn tap_text(t: &mut WidgetTester, text: &str) {
    let e = *t.find_text(text).last().unwrap_or_else(|| panic!("no {text}"));
    let c = t.global_rect(e).unwrap().center();
    t.tap_at(c);
    t.pump().unwrap();
}

fn field_text(t: &WidgetTester, index: usize) -> String {
    let e = t.find_by_type::<EditableText>()[index];
    let w = t
        .owner()
        .widget(e)
        .unwrap()
        .downcast_ref::<EditableText>()
        .unwrap();
    w.controller.unwrap().text(t)
}

// ---------------------------------------------------------------------------
// Form.

fn form(key: GlobalKey, saved: &Log, mode: AutovalidateMode) -> Widget {
    let s1 = Rc::clone(saved);
    let s2 = Rc::clone(saved);
    let name = TextFormField::new()
        .decoration(InputDecoration::new().label_text("Name"))
        .validator(|s| s.is_empty().then(|| "Required".to_owned()))
        .on_saved(move |s| s1.borrow_mut().push(format!("name={s}")));
    let city = TextFormField::new()
        .initial_value("Oslo")
        .validator(|s| (s.len() < 3).then(|| "Too short".to_owned()))
        .on_saved(move |s| s2.borrow_mut().push(format!("city={s}")));
    let submit = TextButton::new(Text::new("Submit")).on_pressed(move |cx| {
        let form = FormHandle::from_key(cx, &key).unwrap();
        if form.validate(cx) {
            form.save(cx);
        }
    });
    Form::new(Column::new([
        name.into_widget(),
        city.into_widget(),
        submit.into_widget(),
    ]))
    .autovalidate_mode(mode)
    .into_widget()
    .with_key(key)
}

#[test]
fn form_validates_saves_and_resets() {
    let key = GlobalKey::new();
    let saved = log();
    let mut t = pumped(host(300.0, form(key, &saved, AutovalidateMode::Disabled)));
    assert!(t.find_text("Required").is_empty());
    tap_text(&mut t, "Submit");
    assert_eq!(t.find_text("Required").len(), 1);
    assert!(saved.borrow().is_empty());

    let name = t.find_by_type::<EditableText>()[0];
    t.enter_text(name, "Ada");
    t.pump().unwrap();
    // Without autovalidation the error stays until the next validation.
    assert_eq!(t.find_text("Required").len(), 1);
    tap_text(&mut t, "Submit");
    assert!(t.find_text("Required").is_empty());
    assert_eq!(*saved.borrow(), ["name=Ada", "city=Oslo"]);

    let city = t.find_by_type::<EditableText>()[1];
    t.enter_text(city, "NY");
    t.pump().unwrap();
    tap_text(&mut t, "Submit");
    assert_eq!(t.find_text("Too short").len(), 1);
    assert_eq!(saved.borrow().len(), 2);
    let form = FormHandle::from_key(&mut t, &key).unwrap();
    assert!(!form.validate(&mut t));
    form.reset(&mut t);
    t.pump().unwrap();
    assert!(t.find_text("Too short").is_empty());
    assert_eq!(field_text(&t, 0), "");
    assert_eq!(field_text(&t, 1), "Oslo");
}

/// Typing in the second field, then validating from a button, marks the
/// button and both fields dirty in one event. Both errors show in the very
/// next build pass, as in Flutter.
#[test]
fn form_validate_shows_every_error_in_one_pass() {
    let key = GlobalKey::new();
    let saved = log();
    let mut t = pumped(host(300.0, form(key, &saved, AutovalidateMode::Disabled)));
    let city = t.find_by_type::<EditableText>()[1];
    t.enter_text(city, "NY");
    t.pump().unwrap();
    let e = *t.find_text("Submit").last().unwrap();
    let c = t.global_rect(e).unwrap().center();
    t.tap_at(c);
    t.pump().unwrap();
    assert_eq!(t.find_text("Required").len(), 1);
    assert_eq!(t.find_text("Too short").len(), 1);
    for field in t.find_by_type::<EditableText>() {
        assert!(!t.owner().is_dirty(field));
    }
}

#[test]
fn form_autovalidates_always_and_after_interaction() {
    let saved = log();
    let t = pumped(host(
        300.0,
        form(GlobalKey::new(), &saved, AutovalidateMode::Always),
    ));
    assert_eq!(t.find_text("Required").len(), 1);

    let mut t = pumped(host(
        300.0,
        form(GlobalKey::new(), &saved, AutovalidateMode::OnUserInteraction),
    ));
    assert!(t.find_text("Required").is_empty());
    // Changing one field validates every field of the form.
    let city = t.find_by_type::<EditableText>()[1];
    t.enter_text(city, "Bergen");
    t.pump().unwrap();
    assert_eq!(t.find_text("Required").len(), 1);
}

#[test]
fn field_autovalidates_on_user_interaction() {
    let field = TextFormField::new()
        .autovalidate_mode(AutovalidateMode::OnUserInteraction)
        .validator(|s| s.contains('@').not_then("Need an @"));
    let mut t = pumped(host(300.0, field));
    assert!(t.find_text("Need an @").is_empty());
    let e = t.find_by_type::<EditableText>()[0];
    t.enter_text(e, "ada");
    t.pump().unwrap();
    assert_eq!(t.find_text("Need an @").len(), 1);
    t.enter_text(e, "ada@x");
    t.pump().unwrap();
    assert!(t.find_text("Need an @").is_empty());
    // The error colors the decoration.
    let error = ThemeData::light().color_scheme.error;
    t.enter_text(e, "ada");
    t.pump().unwrap();
    assert!(drawn(&t).iter().any(|d| same_color(d.color(), error)));
}

trait NotThen {
    fn not_then(self, text: &str) -> Option<String>;
}

impl NotThen for bool {
    fn not_then(self, text: &str) -> Option<String> {
        (!self).then(|| text.to_owned())
    }
}

// ---------------------------------------------------------------------------
// DropdownMenu.

fn fruits() -> Vec<DropdownMenuEntry<u32>> {
    vec![
        DropdownMenuEntry::new(1, "Apple"),
        DropdownMenuEntry::new(2, "Banana"),
        DropdownMenuEntry::new(3, "Cherry"),
    ]
}

fn menu_state<R>(t: &WidgetTester, f: impl FnOnce(&DropdownMenuState<u32>) -> R) -> R {
    let e = t.find_by_type::<DropdownMenu<u32>>()[0];
    t.state::<DropdownMenuState<u32>, _>(e, f).unwrap()
}

#[test]
fn dropdown_menu_opens_filters_and_selects_with_keys() {
    let chosen = log();
    let c = Rc::clone(&chosen);
    let menu = DropdownMenu::new(fruits())
        .label("Fruit")
        .width(200.0)
        .enable_filter(true)
        .on_selected(move |_, v| c.borrow_mut().push(format!("{v:?}")));
    let mut t = pumped(host(400.0, menu));
    assert!(t.find_text("Banana").is_empty());
    // Tap opens the menu below the 56 high field.
    t.tap_at(Offset::new(100.0, 28.0));
    t.pump().unwrap();
    assert!(menu_state(&t, DropdownMenuState::is_open));
    let banana = t.global_rect(t.find_text("Banana")[0]).unwrap();
    assert!(banana.top > 56.0, "{banana:?}");
    assert_eq!(t.find_text("Apple").len(), 1);

    // Typing filters.
    let field = t.find_by_type::<EditableText>()[0];
    t.enter_text(field, "an");
    t.pump().unwrap();
    assert!(t.find_text("Apple").is_empty());
    assert_eq!(t.find_text("Banana").len(), 1);
    assert!(t.find_text("Cherry").is_empty());

    // Arrow down highlights, Enter selects.
    t.send_key_down_up(LogicalKey::ArrowDown);
    t.pump().unwrap();
    assert_eq!(menu_state(&t, DropdownMenuState::highlighted), Some(0));
    t.send_key_down_up(LogicalKey::Enter);
    t.pump().unwrap();
    assert_eq!(*chosen.borrow(), ["Some(2)"]);
    assert!(!menu_state(&t, DropdownMenuState::is_open));
    assert_eq!(field_text(&t, 0), "Banana");
    assert_eq!(menu_state(&t, |s| s.selected().copied()), Some(2));
}

#[test]
fn dropdown_menu_escape_closes_and_tap_selects() {
    let chosen = log();
    let c = Rc::clone(&chosen);
    let menu = DropdownMenu::new(fruits())
        .width(200.0)
        .initial_selection(3)
        .on_selected(move |_, v| c.borrow_mut().push(format!("{v:?}")));
    let mut t = pumped(host(400.0, menu));
    assert_eq!(field_text(&t, 0), "Cherry");
    t.tap_at(Offset::new(100.0, 28.0));
    t.pump().unwrap();
    assert!(menu_state(&t, DropdownMenuState::is_open));
    // The selected entry opens highlighted.
    assert_eq!(menu_state(&t, DropdownMenuState::highlighted), Some(2));
    t.send_key_down_up(LogicalKey::Escape);
    t.pump().unwrap();
    assert!(!menu_state(&t, DropdownMenuState::is_open));
    t.tap_at(Offset::new(100.0, 28.0));
    t.pump().unwrap();
    tap_text(&mut t, "Apple");
    assert_eq!(*chosen.borrow(), ["Some(1)"]);
    assert_eq!(field_text(&t, 0), "Apple");
    // Arrow keys wrap around and skip nothing when all are enabled.
    t.send_key_down_up(LogicalKey::ArrowUp);
    t.pump().unwrap();
    assert!(menu_state(&t, DropdownMenuState::is_open));
    assert_eq!(menu_state(&t, DropdownMenuState::highlighted), Some(2));
}

#[test]
fn dropdown_menu_sizes_to_the_widest_entry() {
    let narrow = pumped(host(
        400.0,
        Align::new(Alignment::TOP_LEFT).child(DropdownMenu::new(vec![DropdownMenuEntry::new(1, "A")])),
    ));
    let wide = pumped(host(
        400.0,
        Align::new(Alignment::TOP_LEFT).child(DropdownMenu::new(vec![DropdownMenuEntry::new(
            1,
            "A much longer entry label",
        )])),
    ));
    let width = |t: &WidgetTester| t.size(t.find_by_type::<DropdownMenu<i32>>()[0]).unwrap().width;
    assert!(width(&wide) > width(&narrow) + 100.0);
    // Under loose height constraints the field stays 56 high, and the menu
    // opens right below it: 8 of padding, then 48 high items.
    let mut t = narrow;
    assert_eq!(
        t.size(t.find_by_type::<DropdownMenu<i32>>()[0]).unwrap().height,
        56.0
    );
    t.tap_at(Offset::new(20.0, 28.0));
    t.pump().unwrap();
    let item = t.global_rect(*t.find_text("A").last().unwrap()).unwrap();
    assert_eq!(item.center().dy, 56.0 + 8.0 + 24.0);
}

#[test]
fn dropdown_button_opens_and_changes() {
    let chosen = log();
    let c = Rc::clone(&chosen);
    let button = DropdownButton::new(
        vec![
            DropdownMenuItem::new(1, Text::new("One")),
            DropdownMenuItem::new(2, Text::new("Two")),
        ],
        Some(1),
    )
    .on_changed(move |_, v| c.borrow_mut().push(format!("{v:?}")));
    let mut t = pumped(host(200.0, button));
    assert_eq!(t.find_text("One").len(), 1);
    tap_text(&mut t, "One");
    assert_eq!(t.find_text("Two").len(), 1);
    tap_text(&mut t, "Two");
    assert_eq!(*chosen.borrow(), ["Some(2)"]);
    assert!(t.find_text("Two").is_empty());
}

// ---------------------------------------------------------------------------
// Autocomplete.

fn animals(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    ["aardvark", "bobcat", "chameleon"]
        .into_iter()
        .filter(|a| a.contains(text))
        .map(str::to_owned)
        .collect()
}

#[test]
fn autocomplete_shows_options_and_selects_with_keys() {
    let chosen = log();
    let c = Rc::clone(&chosen);
    let auto = Autocomplete::new(animals).on_selected(move |_, v: String| c.borrow_mut().push(v));
    let mut t = pumped(host(300.0, auto));
    let field = t.find_by_type::<EditableText>()[0];
    t.enter_text(field, "a");
    t.pump().unwrap();
    for a in ["aardvark", "bobcat", "chameleon"] {
        assert_eq!(t.find_text(a).len(), 1, "{a}");
    }
    // Options sit below the field, as wide as it.
    let first = t.global_rect(t.find_text("aardvark")[0]).unwrap();
    assert!(first.top >= 56.0, "{first:?}");
    t.send_key_down_up(LogicalKey::ArrowDown);
    t.pump().unwrap();
    let e = t.find_by_type::<Autocomplete<String>>()[0];
    assert_eq!(
        t.state::<AutocompleteState, _>(e, AutocompleteState::highlighted),
        Some(1)
    );
    t.send_key_down_up(LogicalKey::Enter);
    t.pump().unwrap();
    assert_eq!(*chosen.borrow(), ["bobcat"]);
    assert_eq!(field_text(&t, 0), "bobcat");
    assert!(t.find_text("chameleon").is_empty());

    // Typing again shows the options; a tap selects; Escape hides.
    t.enter_text(field, "cha");
    t.pump().unwrap();
    assert_eq!(t.find_text("chameleon").len(), 1);
    t.send_key_down_up(LogicalKey::Escape);
    t.pump().unwrap();
    assert!(t.find_text("chameleon").is_empty());
    t.enter_text(field, "ch");
    t.pump().unwrap();
    tap_text(&mut t, "chameleon");
    assert_eq!(*chosen.borrow(), ["bobcat", "chameleon"]);
}

// ---------------------------------------------------------------------------
// SegmentedButton.

fn segments() -> Vec<ButtonSegment<&'static str>> {
    vec![
        ButtonSegment::new("day").label("Day"),
        ButtonSegment::new("week").label("Week"),
        ButtonSegment::new("month").label("Month"),
    ]
}

/// A segmented button keeping its selection in a stateful builder.
fn segmented(multi: bool, initial: Vec<&'static str>, log: &Log) -> Widget {
    let log = Rc::clone(log);
    StatefulBuilder::new(initial, move |_, selected, handle| {
        let log = Rc::clone(&log);
        SegmentedButton::new(segments(), selected.clone())
            .multi_selection_enabled(multi)
            .on_selection_changed(move |cx, next| {
                log.borrow_mut().push(next.join(","));
                handle.set_state(cx, |s| s.value = next);
            })
            .into_widget()
    })
    .into_widget()
}

#[test]
fn segmented_button_single_selection() {
    let changes = log();
    let mut t = pumped(host(
        400.0,
        Align::new(Alignment::TOP_LEFT).child(segmented(false, vec!["week"], &changes)),
    ));
    let e = t.find_by_type::<SegmentedButton<&str>>()[0];
    assert_eq!(t.size(e).unwrap().height, 48.0);
    // Equal widths.
    let widths: Vec<f64> = ["Day", "Week", "Month"]
        .iter()
        .map(|l| {
            let text = t.find_text(l)[0];
            let ink = t
                .find_by_type::<molt_material::InkWell>()
                .into_iter()
                .find(|&i| t.owner().descendants(i).contains(&text))
                .unwrap();
            t.size(ink).unwrap().width
        })
        .collect();
    assert_eq!(widths[0], widths[1]);
    assert_eq!(widths[1], widths[2]);
    tap_text(&mut t, "Month");
    tap_text(&mut t, "Month");
    tap_text(&mut t, "Day");
    assert_eq!(*changes.borrow(), ["month", "day"]);
    // The selected segment is filled with the secondary container.
    let fill = ThemeData::light().color_scheme.secondary_container;
    assert!(
        drawn(&t)
            .iter()
            .any(|d| d.is_fill() && same_color(d.color(), fill))
    );
}

#[test]
fn segmented_button_taps_in_the_padding_reach_the_segment_below() {
    let changes = log();
    let mut t = pumped(host(
        400.0,
        Align::new(Alignment::TOP_LEFT).child(segmented(false, vec!["week"], &changes)),
    ));
    let e = t.find_by_type::<SegmentedButton<&str>>()[0];
    let rect = t.global_rect(e).unwrap();
    let month = t.global_rect(*t.find_text("Month").last().unwrap()).unwrap();
    let day = t.global_rect(*t.find_text("Day").last().unwrap()).unwrap();
    // 2 px from the top and the bottom: inside the 48 target, outside the
    // 40 high outline.
    t.tap_at(Offset::new(month.center().dx, rect.top + 2.0));
    t.pump().unwrap();
    t.tap_at(Offset::new(day.center().dx, rect.bottom - 2.0));
    t.pump().unwrap();
    assert_eq!(*changes.borrow(), ["month", "day"]);
}

#[test]
fn segmented_button_multi_selection() {
    let changes = log();
    let mut t = pumped(host(
        400.0,
        Align::new(Alignment::TOP_LEFT).child(segmented(true, vec!["day"], &changes)),
    ));
    tap_text(&mut t, "Week");
    tap_text(&mut t, "Day");
    tap_text(&mut t, "Week");
    assert_eq!(*changes.borrow(), ["day,week", "week"]);
}

// ---------------------------------------------------------------------------
// RangeSlider.

fn range_slider(values: &Rc<RefCell<RangeValues>>) -> Widget {
    let v = Rc::clone(values);
    let start = *values.borrow();
    StatefulBuilder::new(start, move |_, current, handle| {
        let v = Rc::clone(&v);
        RangeSlider::new(*current)
            .on_changed(move |cx, next| {
                *v.borrow_mut() = next;
                handle.set_state(cx, |s| s.value = next);
            })
            .into_widget()
    })
    .into_widget()
}

#[test]
fn range_slider_thumbs_drag_independently_and_never_cross() {
    let values = Rc::new(RefCell::new(RangeValues::new(0.2, 0.8)));
    let mut t = pumped(host(300.0, range_slider(&values)));
    // The track spans 24 to 276: thumbs at 74.4 and 225.6.
    let track = 252.0;
    t.drag_from(Offset::new(24.0 + 0.2 * track, 24.0), Offset::new(50.4, 0.0));
    t.pump().unwrap();
    let v = *values.borrow();
    assert!((v.start - 0.4).abs() < 1e-9, "{v:?}");
    assert_eq!(v.end, 0.8);

    t.drag_from(Offset::new(24.0 + 0.8 * track, 24.0), Offset::new(-25.2, 0.0));
    t.pump().unwrap();
    let v = *values.borrow();
    assert!((v.start - 0.4).abs() < 1e-9);
    assert!((v.end - 0.7).abs() < 1e-9, "{v:?}");

    // Past the other thumb: stops at it.
    t.drag_from(Offset::new(24.0 + 0.4 * track, 24.0), Offset::new(200.0, 0.0));
    t.pump().unwrap();
    let v = *values.borrow();
    assert!((v.start - 0.7).abs() < 1e-9, "{v:?}");
    assert!((v.end - 0.7).abs() < 1e-9);
    // With both thumbs together, a drag left moves the start thumb.
    t.drag_from(Offset::new(24.0 + 0.7 * track, 24.0), Offset::new(-50.4, 0.0));
    t.pump().unwrap();
    let v = *values.borrow();
    assert!((v.start - 0.5).abs() < 1e-9, "{v:?}");
    assert!((v.end - 0.7).abs() < 1e-9);
}

#[test]
fn range_slider_thumbs_take_focus_and_arrow_keys() {
    let values = Rc::new(RefCell::new(RangeValues::new(0.2, 0.8)));
    let mut t = pumped(host(300.0, range_slider(&values)));
    let slider = t.find_by_type::<RangeSlider>()[0];
    let focused = |t: &WidgetTester| {
        t.state::<molt_material::RangeSliderState, _>(slider, molt_material::RangeSliderState::focused)
            .unwrap()
    };
    assert_eq!(focused(&t), None);
    // Tab focuses the start thumb, then the end thumb.
    t.send_key_down_up(LogicalKey::Tab);
    t.pump().unwrap();
    assert_eq!(focused(&t), Some(molt_material::RangeThumb::Start));
    t.send_key_down_up(LogicalKey::ArrowRight);
    t.pump().unwrap();
    assert!(
        (values.borrow().start - 0.25).abs() < 1e-9,
        "{:?}",
        values.borrow()
    );
    // The focused thumb shows its state layer.
    let primary = ThemeData::light().color_scheme.primary;
    assert!(
        drawn(&t)
            .iter()
            .any(|d| d.is_fill() && same_color(d.color(), primary.scale_alpha(0.1)))
    );
    t.send_key_down_up(LogicalKey::Tab);
    t.pump().unwrap();
    assert_eq!(focused(&t), Some(molt_material::RangeThumb::End));
    for _ in 0..20 {
        t.send_key_down_up(LogicalKey::ArrowLeft);
        t.pump().unwrap();
    }
    // The end thumb stops at the start thumb.
    let v = *values.borrow();
    assert!(
        (v.end - 0.25).abs() < 1e-9 && (v.start - 0.25).abs() < 1e-9,
        "{v:?}"
    );
}

// ---------------------------------------------------------------------------
// List tiles.

#[test]
fn list_tiles_toggle_on_a_tap_anywhere() {
    let changes = log();
    let (a, b, c) = (Rc::clone(&changes), Rc::clone(&changes), Rc::clone(&changes));
    let tiles = Column::new([
        CheckboxListTile::new(false)
            .title(Text::new("Check"))
            .on_changed(move |_, v| a.borrow_mut().push(format!("check {v:?}")))
            .into_widget(),
        SwitchListTile::new(true)
            .title(Text::new("Switch"))
            .on_changed(move |_, v| b.borrow_mut().push(format!("switch {v}")))
            .into_widget(),
        RadioListTile::new(1, Some(0))
            .title(Text::new("Radio"))
            .on_changed(move |_, v| c.borrow_mut().push(format!("radio {v:?}")))
            .into_widget(),
        CheckboxListTile::new(true)
            .title(Text::new("Disabled"))
            .into_widget(),
    ]);
    let mut t = pumped(host(360.0, tiles));
    tap_text(&mut t, "Check");
    tap_text(&mut t, "Switch");
    tap_text(&mut t, "Radio");
    tap_text(&mut t, "Disabled");
    assert_eq!(
        *changes.borrow(),
        ["check Some(true)", "switch false", "radio Some(1)"]
    );
    // A tap on the far end of a tile (away from the text) works too.
    let check = t.global_rect(t.find_text("Check")[0]).unwrap();
    t.tap_at(Offset::new(200.0, check.center().dy));
    t.pump().unwrap();
    assert_eq!(changes.borrow().len(), 4);
}
