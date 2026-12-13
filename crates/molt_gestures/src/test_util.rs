//! Helpers for the scenario tests.

use std::time::Duration;

use crate::{GestureEvent, GestureEvents, RecognizerId};

pub(crate) fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// The events as `(recognizer, name)` pairs.
pub(crate) fn names(events: &GestureEvents) -> Vec<(RecognizerId, &'static str)> {
    events.iter().map(|(id, e)| (*id, e.name())).collect()
}

/// The events of one recognizer.
pub(crate) fn of(events: &GestureEvents, id: RecognizerId) -> Vec<GestureEvent> {
    events.iter().filter(|(r, _)| *r == id).map(|(_, e)| *e).collect()
}

pub(crate) fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}
