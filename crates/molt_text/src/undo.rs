//! Undo and redo for an editable field, Flutter's `UndoHistory` and
//! `_UndoStack` from `widgets/undo_history.dart`.

use std::time::Duration;

use crate::editing::TextEditingValue;

/// How long changes are gathered into one undo step, Flutter's
/// `_kThrottleDuration`.
pub const UNDO_THROTTLE: Duration = Duration::from_millis(500);

/// A change waiting to become an undo step.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    value: TextEditingValue,
    deadline: Duration,
}

/// The undo stack of an editable field.
///
/// Flutter pushes values through a throttle: the first change starts a
/// 500 ms timer, later changes only replace the value waiting, and when the
/// timer fires the latest value becomes one undo step. So a burst of typing
/// undoes as one step. molt has no timers here: every call takes `now`, a
/// monotonic time from the caller (any origin), and a waiting value whose
/// deadline has passed is pushed at the start of the next call (or by
/// [`flush`](Self::flush)).
///
/// As in Flutter's `EditableText`, a value is only recorded when its text
/// or composing range differs from the last recorded one (selection moves
/// alone are not steps), and, with [`ignore_composing`](Self::ignore_composing)
/// (the default, as on every platform but Android), not while an input
/// method is composing.
///
/// Differences from Flutter: the very first value is pushed at once rather
/// than after the throttle, so undo always has a base to return to; and
/// [`redo`](Self::redo) does nothing while a change is waiting, because
/// that change is newer than anything that could be redone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoHistory {
    stack: Vec<TextEditingValue>,
    index: usize,
    pending: Option<Pending>,
    last_value: Option<TextEditingValue>,
    throttle: Duration,
    /// Whether values with a composing range are left out of the history.
    pub ignore_composing: bool,
}

impl Default for UndoHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoHistory {
    /// An empty history with Flutter's 500 ms throttle.
    pub fn new() -> Self {
        Self::with_throttle(UNDO_THROTTLE)
    }

    /// An empty history gathering changes for `throttle`.
    pub fn with_throttle(throttle: Duration) -> Self {
        Self {
            stack: Vec::new(),
            index: 0,
            pending: None,
            last_value: None,
            throttle,
            ignore_composing: true,
        }
    }

    /// Records the field's current value at time `now`.
    pub fn record(&mut self, value: &TextEditingValue, now: Duration) {
        self.flush(now);
        if self.last_value.as_ref() == Some(value) || !self.should_change(value) {
            return;
        }
        self.last_value = Some(value.clone());
        if self.stack.is_empty() && self.pending.is_none() {
            self.push(value.clone());
            return;
        }
        match &mut self.pending {
            Some(pending) => pending.value = value.clone(),
            None => {
                self.pending = Some(Pending {
                    value: value.clone(),
                    deadline: now.saturating_add(self.throttle),
                });
            }
        }
    }

    /// Pushes the waiting change if its throttle has run out by `now`.
    pub fn flush(&mut self, now: Duration) {
        if self.pending.as_ref().is_some_and(|p| now >= p.deadline)
            && let Some(pending) = self.pending.take()
        {
            self.push(pending.value);
        }
    }

    /// Steps back, returning the value to show, or `None` if there is
    /// nothing to undo.
    ///
    /// While a change is waiting (typed less than the throttle ago), undo
    /// drops it and returns the newest step, as Flutter does.
    pub fn undo(&mut self, now: Duration) -> Option<TextEditingValue> {
        self.flush(now);
        if self.stack.is_empty() {
            return None;
        }
        if self.pending.take().is_none() {
            if self.index == 0 {
                return None;
            }
            self.index -= 1;
        }
        let value = self.stack.get(self.index).cloned();
        self.last_value.clone_from(&value);
        value
    }

    /// Steps forward again, returning the value to show, or `None` if there
    /// is nothing to redo.
    pub fn redo(&mut self, now: Duration) -> Option<TextEditingValue> {
        self.flush(now);
        if self.pending.is_some() || self.index + 1 >= self.stack.len() {
            return None;
        }
        self.index += 1;
        let value = self.stack.get(self.index).cloned();
        self.last_value.clone_from(&value);
        value
    }

    /// Whether [`undo`](Self::undo) would return a value.
    pub fn can_undo(&self) -> bool {
        self.pending.is_some() || self.index > 0
    }

    /// Whether [`redo`](Self::redo) would return a value, ignoring a
    /// waiting change whose throttle may have run out.
    pub fn can_redo(&self) -> bool {
        self.pending.is_none() && self.index + 1 < self.stack.len()
    }

    /// The number of recorded steps, the first value included.
    pub fn len(&self) -> usize {
        self.stack.len()
    }

    /// Whether nothing was recorded yet.
    pub fn is_empty(&self) -> bool {
        self.stack.is_empty() && self.pending.is_none()
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.stack.clear();
        self.index = 0;
        self.pending = None;
        self.last_value = None;
    }

    /// Whether `value` counts as a step after the last recorded value,
    /// Flutter's `shouldChangeUndoStack` from `EditableText`.
    fn should_change(&self, value: &TextEditingValue) -> bool {
        if self.ignore_composing && value.composing.is_some() {
            return false;
        }
        match &self.last_value {
            None => true,
            Some(old) => old.text != value.text || old.composing != value.composing,
        }
    }

    /// Flutter's `_UndoStack.push`: drops anything redoable and adds
    /// `value` unless it is already the current step.
    fn push(&mut self, value: TextEditingValue) {
        if self.stack.get(self.index) == Some(&value) {
            return;
        }
        if !self.stack.is_empty() {
            self.stack.truncate(self.index + 1);
        }
        self.stack.push(value);
        self.index = self.stack.len() - 1;
    }
}
