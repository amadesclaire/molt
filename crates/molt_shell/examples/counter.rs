//! A tap counter: a rounded box that changes size and color on every tap,
//! with a row of dots below that counts taps modulo ten.
//!
//! ```text
//! cargo run -p molt_shell --example counter
//! cargo run -p molt_shell --example counter -- --screenshot counter.png
//! ```

use molt_core::{Alignment, BorderRadius, Color, MainAxisAlignment, Size, StackFit};
use molt_paint::{Border, BorderSide, BoxDecoration, BoxShape};
use molt_shell::{ShellError, WindowConfig, run_or_screenshot};
use molt_widgets::{
    BuildCx, Center, Container, GestureDetector, IntoWidget, Positioned, Row, Stack, State, StatefulWidget,
    Widget,
};

/// The window's logical size.
pub const SIZE: Size = Size::new(400.0, 300.0);

/// The background behind the app.
pub const BACKGROUND: Color = Color::from_rgba8(0xF4, 0xF1, 0xEA, 0xFF);

/// Box fill colors, cycled by the count.
const PALETTE: [Color; 5] = [
    Color::from_rgba8(0x3B, 0x82, 0xF6, 0xFF),
    Color::from_rgba8(0x10, 0xB9, 0x81, 0xFF),
    Color::from_rgba8(0xF5, 0x9E, 0x0B, 0xFF),
    Color::from_rgba8(0xEF, 0x44, 0x44, 0xFF),
    Color::from_rgba8(0x8B, 0x5C, 0xF6, 0xFF),
];

/// The edge of the box at `count` taps, in logical pixels.
pub fn box_side(count: u32) -> f64 {
    96.0 + 16.0 * f64::from(count % 4)
}

/// The fill color of the box at `count` taps.
pub fn box_color(count: u32) -> Color {
    PALETTE[count as usize % PALETTE.len()]
}

/// The counter widget.
pub struct Counter;

/// The counter's state.
pub struct CounterState {
    /// Taps so far.
    pub count: u32,
}

impl StatefulWidget for Counter {
    type State = CounterState;

    fn create_state(&self) -> CounterState {
        CounterState { count: 0 }
    }
}

impl State<Counter> for CounterState {
    fn build(&mut self, _widget: &Counter, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        let side = box_side(self.count);
        let fill = box_color(self.count);
        let tap_box = GestureDetector::new()
            .on_tap(move |ecx| {
                handle.set_state(ecx, |s| s.count += 1);
            })
            .child(
                Container::new().width(side).height(side).decoration(
                    BoxDecoration::new()
                        .with_color(fill)
                        .with_border_radius(BorderRadius::circular(20.0))
                        .with_border(Border::all(BorderSide::new(
                            Color::from_rgba8(0x1F, 0x29, 0x37, 0xFF),
                            4.0,
                        ))),
                ),
            );
        let filled = self.count % 10;
        let dots = (0..10).map(move |i| {
            let decoration = BoxDecoration::new().with_shape(BoxShape::Circle);
            let decoration = if i < filled {
                decoration.with_color(fill)
            } else {
                decoration.with_border(Border::all(BorderSide::new(
                    Color::from_rgba8(0x9C, 0xA3, 0xAF, 0xFF),
                    2.0,
                )))
            };
            Container::new()
                .width(12.0)
                .height(12.0)
                .decoration(decoration)
                .into_widget()
        });
        Stack::new([
            Center::new().child(tap_box).into_widget(),
            Positioned::new(
                Row::new(dots)
                    .main_axis_alignment(MainAxisAlignment::Center)
                    .spacing(8.0),
            )
            .left(0.0)
            .right(0.0)
            .bottom(28.0)
            .into_widget(),
        ])
        .alignment(Alignment::CENTER)
        .fit(StackFit::Expand)
        .into_widget()
    }
}

/// The app's root widget.
pub fn app() -> Widget {
    Counter.into_widget()
}

/// The window settings.
pub fn window_config() -> WindowConfig {
    WindowConfig {
        background: BACKGROUND,
        ..WindowConfig::new("molt counter", SIZE)
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(app(), window_config())
}
