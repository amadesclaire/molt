//! Closure-based widgets.

use std::fmt;
use std::rc::Rc;

use crate::context::{BuildCx, StateHandle};
use crate::widget::{State, StatefulWidget, StatelessWidget, Widget};

/// A stateless widget whose build is a closure. Flutter's `Builder`.
///
/// Every `Builder` is a new widget, so a parent rebuild always rebuilds it.
#[derive(Clone)]
pub struct Builder {
    builder: Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>,
}

impl Builder {
    /// A builder running `f`.
    pub fn new(f: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self { builder: Rc::new(f) }
    }
}

impl fmt::Debug for Builder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Builder").finish_non_exhaustive()
    }
}

impl StatelessWidget for Builder {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        (self.builder)(cx)
    }
}

/// The builder closure of a [`StatefulBuilder`].
pub type StatefulBuilderFn<T> = dyn Fn(&mut BuildCx<'_>, &T, StateHandle<StatefulBuilderState<T>>) -> Widget;

/// A stateful widget whose state is a value of type `T` and whose build is
/// a closure. Flutter's `StatefulBuilder`, with the state value held by the
/// element instead of captured from an enclosing `State`.
///
/// The closure gets the current value and a handle; change the value with
/// `handle.set_state(cx, |s| s.value = ...)`.
pub struct StatefulBuilder<T> {
    initial: T,
    builder: Rc<StatefulBuilderFn<T>>,
}

impl<T: Clone + 'static> StatefulBuilder<T> {
    /// A stateful builder starting at `initial`.
    pub fn new(
        initial: T,
        f: impl Fn(&mut BuildCx<'_>, &T, StateHandle<StatefulBuilderState<T>>) -> Widget + 'static,
    ) -> Self {
        Self {
            initial,
            builder: Rc::new(f),
        }
    }
}

impl<T: Clone> Clone for StatefulBuilder<T> {
    fn clone(&self) -> Self {
        Self {
            initial: self.initial.clone(),
            builder: Rc::clone(&self.builder),
        }
    }
}

impl<T> fmt::Debug for StatefulBuilder<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StatefulBuilder").finish_non_exhaustive()
    }
}

/// The state of a [`StatefulBuilder`].
#[derive(Clone, Debug, PartialEq)]
pub struct StatefulBuilderState<T> {
    /// The current value.
    pub value: T,
}

impl<T: Clone + 'static> StatefulWidget for StatefulBuilder<T> {
    type State = StatefulBuilderState<T>;

    fn create_state(&self) -> StatefulBuilderState<T> {
        StatefulBuilderState {
            value: self.initial.clone(),
        }
    }
}

impl<T: Clone + 'static> State<StatefulBuilder<T>> for StatefulBuilderState<T> {
    fn build(&mut self, widget: &StatefulBuilder<T>, cx: &mut BuildCx<'_>) -> Widget {
        let handle = cx.handle::<Self>();
        (widget.builder)(cx, &self.value, handle)
    }
}
