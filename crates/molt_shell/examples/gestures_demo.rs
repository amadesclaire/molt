//! Gestures, hover and keys: drag the box around, double tap it to send
//! it back, move it with the arrow keys, and watch it light up under the
//! mouse.
//!
//! ```text
//! cargo run -p molt_shell --example gestures_demo
//! cargo run -p molt_shell --example gestures_demo -- --screenshot gestures.png
//! ```

use molt_core::{Alignment, BorderRadius, Color, Offset, Size, StackFit};
use molt_paint::{Border, BorderSide, BoxDecoration};
use molt_shell::{ShellError, WindowConfig, run_or_screenshot};
use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, Container, Focus, GestureDetector, IntoWidget, KeyEventKind, KeyEventResult, LogicalKey,
    MouseCursor, MouseRegion, Positioned, Stack, State, StatefulWidget, Text, Widget,
};

/// The window's logical size.
pub const SIZE: Size = Size::new(480.0, 320.0);

/// The background behind the app.
pub const BACKGROUND: Color = Color::from_rgba8(0x1E, 0x29, 0x3B, 0xFF);

/// The edge of the box in logical pixels.
pub const BOX_SIDE: f64 = 112.0;

/// How far one arrow key press moves the box.
pub const KEY_STEP: f64 = 16.0;

const BOX_COLOR: Color = Color::from_rgba8(0x38, 0xBD, 0xF8, 0xFF);
const HOVER_COLOR: Color = Color::from_rgba8(0x7D, 0xD3, 0xFC, 0xFF);
const OUTLINE: Color = Color::from_rgba8(0xF8, 0xFA, 0xFC, 0xFF);

/// The top left of the box at rest: centered.
pub fn home() -> Offset {
    Offset::new((SIZE.width - BOX_SIDE) / 2.0, (SIZE.height - BOX_SIDE) / 2.0)
}

/// The demo widget.
pub struct GesturesDemo;

/// The demo's state.
#[derive(Debug)]
pub struct GesturesDemoState {
    /// How far the box was moved from its home position.
    pub offset: Offset,
    /// Whether the mouse is over the box.
    pub hovered: bool,
    /// Whether the box is being dragged.
    pub dragging: bool,
}

impl StatefulWidget for GesturesDemo {
    type State = GesturesDemoState;

    fn create_state(&self) -> GesturesDemoState {
        GesturesDemoState {
            offset: Offset::ZERO,
            hovered: false,
            dragging: false,
        }
    }
}

impl State<GesturesDemo> for GesturesDemoState {
    fn build(&mut self, _widget: &GesturesDemo, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        let fill = if self.hovered || self.dragging {
            HOVER_COLOR
        } else {
            BOX_COLOR
        };
        let outline = if self.dragging { 6.0 } else { 3.0 };
        let square = Container::new().width(BOX_SIDE).height(BOX_SIDE).decoration(
            BoxDecoration::new()
                .with_color(fill)
                .with_border_radius(BorderRadius::circular(24.0))
                .with_border(Border::all(BorderSide::new(OUTLINE, outline))),
        );
        let draggable = GestureDetector::new()
            .on_pan_start(move |cx, _| {
                handle.set_state(cx, |s| s.dragging = true);
            })
            .on_pan_update(move |cx, details| {
                let delta = details.delta;
                handle.set_state(cx, |s| s.offset += delta);
            })
            .on_pan_end(move |cx, _| {
                handle.set_state(cx, |s| s.dragging = false);
            })
            .on_pan_cancel(move |cx| {
                handle.set_state(cx, |s| s.dragging = false);
            })
            .on_double_tap(move |cx| {
                handle.set_state(cx, |s| s.offset = Offset::ZERO);
            })
            .child(square);
        let hoverable = MouseRegion::new()
            .cursor(if self.dragging {
                MouseCursor::Grabbing
            } else {
                MouseCursor::Grab
            })
            .on_enter(move |cx, _| {
                handle.set_state(cx, |s| s.hovered = true);
            })
            .on_exit(move |cx, _| {
                handle.set_state(cx, |s| s.hovered = false);
            })
            .child(draggable);
        let position = home() + self.offset;
        let hint = Text::new("drag me · double tap to reset · arrow keys move").style(
            TextStyle::new()
                .with_color(Color::from_rgba8(0xCB, 0xD5, 0xE1, 0xFF))
                .with_font_size(14.0),
        );
        let content = Stack::new([
            Positioned::new(hoverable)
                .left(position.dx)
                .top(position.dy)
                .into_widget(),
            Positioned::new(hint).left(16.0).bottom(16.0).into_widget(),
        ])
        .alignment(Alignment::TOP_LEFT)
        .fit(StackFit::Expand);
        Focus::new(content)
            .debug_label("gestures demo")
            .autofocus(true)
            .on_key_event(move |cx, _node, event| {
                if event.kind == KeyEventKind::Up {
                    return KeyEventResult::Ignored;
                }
                let step = match event.logical {
                    LogicalKey::ArrowLeft => Offset::new(-KEY_STEP, 0.0),
                    LogicalKey::ArrowRight => Offset::new(KEY_STEP, 0.0),
                    LogicalKey::ArrowUp => Offset::new(0.0, -KEY_STEP),
                    LogicalKey::ArrowDown => Offset::new(0.0, KEY_STEP),
                    _ => return KeyEventResult::Ignored,
                };
                handle.set_state(cx, |s| s.offset += step);
                KeyEventResult::Handled
            })
            .into_widget()
    }
}

/// The app's root widget.
pub fn app() -> Widget {
    GesturesDemo.into_widget()
}

/// The window settings.
pub fn window_config() -> WindowConfig {
    WindowConfig {
        background: BACKGROUND,
        ..WindowConfig::new("molt gestures", SIZE)
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(app(), window_config())
}
