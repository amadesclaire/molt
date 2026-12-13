//! Gesture recognition for molt: a port of Flutter's `gestures` library.
//!
//! Everything here is plain data and logic. There are no callbacks, timers,
//! threads or shared cells. The owner feeds pointer events and the current
//! time in, and recognized gestures come out as values:
//!
//! - [`PointerEvent`] and friends: the input.
//! - [`VelocityTracker`]: velocity estimation by least-squares fit.
//! - [`GestureArenaManager`]: decides which recognizer wins a pointer. Its
//!   operations return [`ArenaOutcome`]s instead of calling members back.
//! - [`GestureRecognizer`] and the recognizers in this crate: tap, double
//!   tap, long press, vertical/horizontal/pan drag, scale and eager.
//! - [`GestureSystem`]: Flutter's `GestureBinding`, `PointerRouter` and
//!   arena owner in one struct. The widget layer drives it with hit-test
//!   results and the clock and turns the returned [`GestureEvent`]s into
//!   callbacks.
//!
//! # Driving a `GestureSystem`
//!
//! 1. Register recognizers with [`GestureSystem::add_recognizer`].
//! 2. On pointer down, hit test and pass the recognizers along the hit path,
//!    deepest first, to [`GestureSystem::pointer_down`].
//! 3. Pass every other event to [`GestureSystem::pointer_event`].
//! 4. When [`GestureSystem::next_deadline`] is `Some(t)`, call
//!    [`GestureSystem::advance_time`] once the clock reaches `t` (events also
//!    advance the clock).
//! 5. Each call returns `(RecognizerId, GestureEvent)` pairs in the order
//!    Flutter would invoke the callbacks.

pub mod arena;
pub mod constants;
mod details;
mod events;
mod lsq_solver;
mod recognizer;
pub mod recognizers;
mod router;
mod velocity_tracker;

pub use arena::{
    ArenaEntry, ArenaMemberId, ArenaOutcome, ArenaOutcomeKind, GestureArenaManager, GestureDisposition,
};
pub use details::{
    DragDownDetails, DragEndDetails, DragStartDetails, DragUpdateDetails, GestureButton, GestureEvent,
    LongPressDownDetails, LongPressEndDetails, LongPressMoveUpdateDetails, LongPressStartDetails,
    ScaleEndDetails, ScaleStartDetails, ScaleUpdateDetails, TapDownDetails, TapUpDetails,
};
pub use events::{
    OffsetPair, PointerButtons, PointerDeviceKind, PointerEvent, PointerEventKind, PointerId, TestPointer,
    transform_delta_via_positions, transform_position,
};
pub use lsq_solver::{LeastSquaresSolver, PolynomialFit};
pub use recognizer::{
    DragStartBehavior, GestureRecognizer, RecognizerCx, RecognizerSettings, accept_all_buttons,
    accept_primary_button_only, dispatch_outcomes,
};
pub use recognizers::{
    DoubleTapGestureRecognizer, EagerGestureRecognizer, HorizontalDragGestureRecognizer,
    LongPressGestureRecognizer, PanGestureRecognizer, ScaleGestureRecognizer, TapGestureRecognizer,
    VerticalDragGestureRecognizer,
};
pub use router::{GestureEvents, GestureSystem, RecognizerId};
pub use velocity_tracker::{Velocity, VelocityEstimate, VelocityTracker};

#[cfg(test)]
mod test_util;
