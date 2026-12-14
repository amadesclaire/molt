//! Golden images of text fields, the selection toolbar, an open dropdown
//! menu, segmented buttons and the range slider. Run with
//! `UPDATE_GOLDENS=1` to regenerate them.

#![allow(clippy::unwrap_used, reason = "tests")]

use molt_core::{Affine, CrossAxisAlignment, EdgeInsets, Offset, Size};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_material::{
    ButtonSegment, DropdownMenu, DropdownMenuEntry, Icon, Icons, InputDecoration, MaterialApp, RangeSlider,
    RangeValues, Scaffold, SegmentedButton, TextField, ThemeData,
};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{Column, IntoWidget, Padding, PointerButtons, PointerDeviceKind, Row, SizedBox, Widget};

/// Pumps `home` in a `MaterialApp` with `theme` at `width` x `height` with
/// a steady caret, settles, runs `act`, and renders the frame.
fn render(theme: ThemeData, width: u32, height: u32, home: Widget, act: fn(&mut WidgetTester)) -> Vec<u8> {
    let mut t = WidgetTester::with_size(Size::new(f64::from(width), f64::from(height)));
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(MaterialApp::new(home).theme(theme)).unwrap();
    t.pump_and_settle().unwrap();
    act(&mut t);
    let list = t.display_list().unwrap();
    let mut scene = vello::Scene::new();
    molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
    render_scene_to_rgba(&scene, width, height)
}

fn nothing(_: &mut WidgetTester) {}

/// `content` padded on the scaffold background.
fn page<M>(content: impl IntoWidget<M>) -> Widget {
    Scaffold::new()
        .body(Padding::new(EdgeInsets::all(16.0)).child(content))
        .into_widget()
}

fn column(children: Vec<Widget>) -> Widget {
    Column::new(children)
        .spacing(16.0)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into_widget()
}

fn sized<M>(width: f64, child: impl IntoWidget<M>) -> Widget {
    SizedBox::from_options(Some(width), None)
        .child(child)
        .into_widget()
}

// ---------------------------------------------------------------------------
// Text fields.

/// The five states of one variant: empty, focused, with text, error,
/// disabled.
fn field_states(base: fn() -> InputDecoration) -> Widget {
    let field = |decoration: InputDecoration| sized(280.0, TextField::new().with_decoration(decoration));
    column(vec![
        field(base().label_text("Empty").hint_text("Hint")),
        sized(
            280.0,
            TextField::new()
                .autofocus(true)
                .with_decoration(base().label_text("Focused").helper_text("Helper text")),
        ),
        sized(
            280.0,
            TextField::new().controller_text("Ada Lovelace").with_decoration(
                base()
                    .label_text("With text")
                    .prefix_icon(Icon::new(Icons::person())),
            ),
        ),
        sized(
            280.0,
            TextField::new()
                .controller_text("ada@")
                .with_decoration(base().label_text("Error").error_text("Not a valid address")),
        ),
        sized(
            280.0,
            TextField::new()
                .enabled(false)
                .controller_text("Read only")
                .with_decoration(base().label_text("Disabled")),
        ),
    ])
}

fn text_fields() -> Widget {
    page(
        Row::new(vec![
            field_states(InputDecoration::filled_variant),
            field_states(InputDecoration::outlined),
        ])
        .spacing(24.0)
        .cross_axis_alignment(CrossAxisAlignment::Start),
    )
}

// ---------------------------------------------------------------------------
// Selection handles and toolbar.

fn toolbar_field() -> Widget {
    page(column(vec![
        SizedBox::from_options(None, Some(60.0)).into_widget(),
        sized(
            320.0,
            TextField::new()
                .controller_text("hello selection world")
                .with_decoration(InputDecoration::outlined().label_text("Message")),
        ),
    ]))
}

fn long_press_word(t: &mut WidgetTester) {
    // On "selection": the field starts at 92 and is 56 high.
    t.long_press_at(Offset::new(100.0, 120.0)).unwrap();
    t.pump_and_settle().unwrap();
}

// ---------------------------------------------------------------------------
// Dropdown menu.

fn dropdown() -> Widget {
    let entries = ["Apple", "Banana", "Cherry", "Grape", "Orange"]
        .into_iter()
        .enumerate()
        .map(|(i, label)| DropdownMenuEntry::new(i, label))
        .collect();
    page(DropdownMenu::new(entries).label("Fruit").initial_selection(1))
}

/// A mouse click, as on desktop (a touch tap would also show the caret
/// handle).
fn open_dropdown(t: &mut WidgetTester) {
    let mut click = t.start_gesture_with(
        Offset::new(60.0, 44.0),
        PointerDeviceKind::Mouse,
        PointerButtons::PRIMARY,
    );
    click.up(t);
    t.pump_and_settle().unwrap();
}

// ---------------------------------------------------------------------------
// Segmented buttons and range slider.

fn segmented() -> Widget {
    let views = || {
        vec![
            ButtonSegment::new(0).label("Day").icon(Icon::new(Icons::star())),
            ButtonSegment::new(1).label("Week"),
            ButtonSegment::new(2).label("Month"),
            ButtonSegment::new(3).label("Year").enabled(false),
        ]
    };
    page(column(vec![
        sized(
            360.0,
            SegmentedButton::new(views(), vec![1]).on_selection_changed(|_, _| {}),
        ),
        sized(
            360.0,
            SegmentedButton::new(views(), vec![0, 2])
                .multi_selection_enabled(true)
                .on_selection_changed(|_, _| {}),
        ),
        sized(360.0, SegmentedButton::new(views(), vec![1])),
    ]))
}

fn range_sliders() -> Widget {
    page(column(vec![
        sized(
            320.0,
            RangeSlider::new(RangeValues::new(0.2, 0.7)).on_changed(|_, _| {}),
        ),
        sized(
            320.0,
            RangeSlider::new(RangeValues::new(20.0, 60.0))
                .range(0.0, 100.0)
                .divisions(10)
                .on_changed(|_, _| {}),
        ),
        sized(320.0, RangeSlider::new(RangeValues::new(0.3, 0.5))),
    ]))
}

// ---------------------------------------------------------------------------
// Tests.

macro_rules! golden {
    ($test:ident, $theme:expr, $name:literal, $w:expr, $h:expr, $build:expr, $act:expr) => {
        #[test]
        fn $test() {
            let rgba = render($theme, $w, $h, $build, $act);
            assert_golden!(concat!("material/", $name), rgba, $w, $h);
        }
    };
}

golden!(
    text_fields_light,
    ThemeData::light(),
    "text_fields_light",
    640,
    480,
    text_fields(),
    nothing
);
golden!(
    text_fields_dark,
    ThemeData::dark(),
    "text_fields_dark",
    640,
    480,
    text_fields(),
    nothing
);
golden!(
    text_field_toolbar_light,
    ThemeData::light(),
    "text_field_toolbar_light",
    360,
    220,
    toolbar_field(),
    long_press_word
);
golden!(
    dropdown_menu_open_light,
    ThemeData::light(),
    "dropdown_menu_open_light",
    320,
    360,
    dropdown(),
    open_dropdown
);
golden!(
    segmented_buttons_light,
    ThemeData::light(),
    "segmented_buttons_light",
    400,
    200,
    segmented(),
    nothing
);
golden!(
    range_slider_light,
    ThemeData::light(),
    "range_slider_light",
    360,
    200,
    range_sliders(),
    nothing
);
