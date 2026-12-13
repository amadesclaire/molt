//! The concrete recognizers.

mod double_tap;
mod drag;
mod eager;
mod long_press;
mod scale;
mod tap;

pub use double_tap::DoubleTapGestureRecognizer;
pub use drag::{
    DragAxis, DragGestureRecognizer, FlingConfig, HorizontalAxis, HorizontalDragGestureRecognizer,
    MultitouchDragStrategy, PanAxis, PanGestureRecognizer, VerticalAxis, VerticalDragGestureRecognizer,
};
pub use eager::EagerGestureRecognizer;
pub use long_press::LongPressGestureRecognizer;
pub use scale::ScaleGestureRecognizer;
pub use tap::TapGestureRecognizer;
