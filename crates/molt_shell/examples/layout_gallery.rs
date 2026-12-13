//! A gallery of layout and paint widgets: rows, columns, a stack, padding,
//! decorated boxes with borders and radii, transforms, clips and opacity.
//!
//! ```text
//! cargo run -p molt_shell --example layout_gallery
//! cargo run -p molt_shell --example layout_gallery -- --screenshot gallery.png
//! ```

use std::f64::consts::PI;

use molt_core::{Affine, Alignment, BorderRadius, Color, CrossAxisAlignment, EdgeInsets, Radius, Size};
use molt_paint::{Border, BorderSide, BoxDecoration, BoxShape};
use molt_shell::{ShellError, WindowConfig, run_or_screenshot};
use molt_widgets::{
    Center, ClipOval, ClipRRect, ClipRect, ColoredBox, Column, Container, Expanded, IntoWidget, Opacity,
    Padding, Positioned, Row, SizedBox, Stack, Transform, Widget,
};

/// The window's logical size.
pub const SIZE: Size = Size::new(480.0, 360.0);

/// The background behind the app.
pub const BACKGROUND: Color = Color::from_rgba8(0xE5, 0xE7, 0xEB, 0xFF);

const INK: Color = Color::from_rgba8(0x1F, 0x29, 0x37, 0xFF);
const CARD: Color = Color::from_rgba8(0xFF, 0xFF, 0xFF, 0xFF);
const BLUE: Color = Color::from_rgba8(0x3B, 0x82, 0xF6, 0xFF);
const GREEN: Color = Color::from_rgba8(0x10, 0xB9, 0x81, 0xFF);
const AMBER: Color = Color::from_rgba8(0xF5, 0x9E, 0x0B, 0xFF);
const RED: Color = Color::from_rgba8(0xEF, 0x44, 0x44, 0xFF);
const VIOLET: Color = Color::from_rgba8(0x8B, 0x5C, 0xF6, 0xFF);

/// A white card holding `child`, centered.
fn card(child: Widget) -> Widget {
    Expanded::new(
        Container::new()
            .decoration(
                BoxDecoration::new()
                    .with_color(CARD)
                    .with_border_radius(BorderRadius::circular(8.0)),
            )
            .child(Center::new().child(child)),
    )
    .into_widget()
}

/// A `side` x `side` box decorated with `decoration`.
fn decorated(side: f64, decoration: BoxDecoration) -> Widget {
    Container::new()
        .width(side)
        .height(side)
        .decoration(decoration)
        .into_widget()
}

/// Four vertical stripes filling the space they get.
fn stripes() -> Widget {
    Row::new([BLUE, GREEN, AMBER, RED].map(|c| Expanded::new(ColoredBox::new(c)).into_widget()))
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .into_widget()
}

/// A row of cards that stretch to the row's height.
fn card_row(cards: impl IntoIterator<Item = Widget>) -> Widget {
    Expanded::new(
        Row::new(cards)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .spacing(12.0),
    )
    .into_widget()
}

/// Decorations: fill and radius, border only, mixed radii, circle.
fn decorations() -> Widget {
    card_row([
        card(decorated(
            64.0,
            BoxDecoration::new()
                .with_color(BLUE)
                .with_border_radius(BorderRadius::circular(12.0)),
        )),
        card(decorated(
            64.0,
            BoxDecoration::new().with_border(Border::all(BorderSide::new(INK, 4.0))),
        )),
        card(decorated(
            64.0,
            BoxDecoration::new()
                .with_color(AMBER)
                .with_border(Border::all(BorderSide::new(INK, 3.0)))
                .with_border_radius(BorderRadius::only(
                    Radius::circular(24.0),
                    Radius::circular(4.0),
                    Radius::circular(24.0),
                    Radius::circular(4.0),
                )),
        )),
        card(decorated(
            64.0,
            BoxDecoration::new()
                .with_color(GREEN)
                .with_border(Border::all(BorderSide::new(INK, 3.0)))
                .with_shape(BoxShape::Circle),
        )),
    ])
}

/// Effects: opacity over stripes, a rotation, a rounded clip, an oval clip.
fn effects() -> Widget {
    card_row([
        card(
            SizedBox::new(72.0, 64.0)
                .child(Stack::new([
                    Positioned::fill(stripes()).into_widget(),
                    Positioned::fill(
                        Padding::new(EdgeInsets::all(12.0))
                            .child(Opacity::new(0.5).child(ColoredBox::new(INK))),
                    )
                    .into_widget(),
                ]))
                .into_widget(),
        ),
        card(
            Transform::new(Affine::rotate(PI / 12.0))
                .alignment(Alignment::CENTER)
                .child(decorated(
                    56.0,
                    BoxDecoration::new()
                        .with_color(VIOLET)
                        .with_border(Border::all(BorderSide::new(INK, 2.0))),
                ))
                .into_widget(),
        ),
        card(
            ClipRRect::new(BorderRadius::circular(20.0))
                .child(SizedBox::new(72.0, 64.0).child(stripes()))
                .into_widget(),
        ),
        card(
            ClipOval::new()
                .child(SizedBox::new(72.0, 56.0).child(stripes()))
                .into_widget(),
        ),
    ])
}

/// Layout: flex factors, a column, and a clipped stack with overflow.
fn layout() -> Widget {
    let flex_bars = Column::new([
        Expanded::new(ColoredBox::new(BLUE)).flex(1.0).into_widget(),
        Expanded::new(ColoredBox::new(GREEN)).flex(2.0).into_widget(),
        Expanded::new(ColoredBox::new(AMBER)).flex(3.0).into_widget(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .spacing(4.0);
    let overflow = ClipRect::new().child(
        SizedBox::new(96.0, 64.0).child(Stack::new([
            Positioned::fill(ColoredBox::new(Color::from_rgba8(0xD1, 0xD5, 0xDB, 0xFF))).into_widget(),
            Positioned::new(decorated(
                40.0,
                BoxDecoration::new().with_color(RED).with_shape(BoxShape::Circle),
            ))
            .left(-12.0)
            .top(-12.0)
            .into_widget(),
            Positioned::new(decorated(48.0, BoxDecoration::new().with_color(BLUE)))
                .right(-16.0)
                .bottom(-16.0)
                .into_widget(),
        ])),
    );
    let row = Row::new([
        Expanded::new(ColoredBox::new(VIOLET)).flex(1.0).into_widget(),
        Expanded::new(ColoredBox::new(RED)).flex(2.0).into_widget(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .spacing(4.0);
    card_row([
        card(SizedBox::new(96.0, 64.0).child(flex_bars).into_widget()),
        card(overflow.into_widget()),
        card(SizedBox::new(96.0, 32.0).child(row).into_widget()),
    ])
}

/// The app's root widget.
pub fn app() -> Widget {
    Padding::new(EdgeInsets::all(16.0))
        .child(
            Column::new([decorations(), effects(), layout()])
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(12.0),
        )
        .into_widget()
}

/// The window settings.
pub fn window_config() -> WindowConfig {
    WindowConfig {
        background: BACKGROUND,
        ..WindowConfig::new("molt layout gallery", SIZE)
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(app(), window_config())
}
