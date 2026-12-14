//! Tickers: per-state frame callbacks that drive animations.
//!
//! Flutter gives a `State` a `Ticker` through `TickerProviderStateMixin`,
//! and the ticker calls back into a shared `AnimationController`. molt keeps
//! no shared mutable controllers: a [`State`](crate::State) owns its
//! `AnimationController` as a plain field, and the element owns a ticker
//! flag kept by the [`BuildOwner`]. While the ticker is active,
//! [`BuildOwner::begin_frame`] calls the state's
//! [`on_tick`](crate::State::on_tick) once per frame with the time since
//! the ticker's first frame. The state ticks its controller, asks for a
//! rebuild when the value changed and stops the ticker when it is done.
//!
//! Start and stop a ticker with [`BuildCx::start_ticker`] and
//! [`BuildCx::stop_ticker`] (in `init_state`, `did_update_widget_with_cx`,
//! `build` and `on_tick`), or with [`StateHandle::start_ticker`] from an
//! event callback. A ticker stops for good when its element is unmounted.

use std::collections::HashSet;
use std::time::Duration;

use crate::context::{BuildCx, OwnerContext, StateHandle, owner_of, owner_of_mut};
use crate::element::{ElementId, ElementKind};
use crate::owner::BuildOwner;

impl BuildOwner {
    /// Calls [`on_tick`](crate::State::on_tick) on every state whose ticker
    /// is active, in tree order (depth-first pre-order), like the transient
    /// frame callbacks of Flutter's `handleBeginFrame`. Call it once per
    /// frame, before [`pump`](Self::pump), with a monotonic frame
    /// `timestamp`.
    ///
    /// A ticker started since the previous call gets its first tick now,
    /// with zero elapsed time. A state that stops its own ticker, or whose
    /// ticker is stopped by an earlier state in the same frame, is not
    /// called. Tickers of elements that are not in the tree are dropped.
    pub fn begin_frame(&mut self, timestamp: Duration) {
        if self.tickers.is_empty() {
            return;
        }
        let order: Vec<ElementId> = match self.root() {
            Some(root) => self
                .elements
                .descendants(root)
                .filter(|e| self.tickers.contains_key(e))
                .collect(),
            None => Vec::new(),
        };
        // Tickers of elements outside the tree cannot fire. Drop them.
        if order.len() != self.tickers.len() {
            let live: HashSet<ElementId> = order.iter().copied().collect();
            self.tickers.retain(|e, _| live.contains(e));
        }
        self.hooks.in_tick_phase = true;
        for element in order {
            let Some(start) = self.tickers.get_mut(&element) else {
                continue;
            };
            let start = *start.get_or_insert(timestamp);
            let elapsed = timestamp.saturating_sub(start);
            self.tick_state(element, elapsed);
        }
        self.hooks.in_tick_phase = false;
        self.run_after_tick_callbacks();
        // Scroll motions moved during the ticks.
        self.dispatch_scroll_notifications();
    }

    /// Whether any state's ticker is active, so a shell should schedule
    /// another frame.
    pub fn has_active_tickers(&self) -> bool {
        !self.tickers.is_empty()
    }

    /// Number of active tickers.
    pub fn active_ticker_count(&self) -> usize {
        self.tickers.len()
    }

    fn tick_state(&mut self, element: ElementId, elapsed: Duration) {
        let Some(node) = self.elements.get_mut(element) else {
            return;
        };
        if !node.is_active() {
            return;
        }
        let widget = node.widget.clone();
        let ElementKind::Stateful { state, .. } = &mut node.kind else {
            return;
        };
        let Some(mut taken) = state.take() else {
            return;
        };
        taken.on_tick(widget.as_any(), &mut BuildCx::new(self, element), elapsed);
        self.put_state(element, taken);
    }

    /// Starts the ticker of the stateful element `element`. Returns false if
    /// it is not an active stateful element or its ticker already runs.
    pub(crate) fn start_ticker(&mut self, element: ElementId) -> bool {
        let stateful = self
            .elements
            .get(element)
            .is_some_and(|n| n.is_active() && matches!(n.kind, ElementKind::Stateful { .. }));
        if !stateful || self.tickers.contains_key(&element) {
            return false;
        }
        self.tickers.insert(element, None);
        true
    }

    /// Stops the ticker of `element`. Returns whether it was running.
    pub(crate) fn stop_ticker(&mut self, element: ElementId) -> bool {
        self.tickers.remove(&element).is_some()
    }

    /// Whether the ticker of `element` runs.
    pub(crate) fn is_ticker_active(&self, element: ElementId) -> bool {
        self.tickers.contains_key(&element)
    }
}

impl BuildCx<'_> {
    /// Starts this state's ticker: from the next
    /// [`BuildOwner::begin_frame`] on, [`State::on_tick`](crate::State::on_tick)
    /// is called once per frame until [`stop_ticker`](Self::stop_ticker).
    ///
    /// Returns false, doing nothing, when the ticker already runs or this
    /// element is not a stateful element. Flutter asserts instead; here a
    /// second start keeps the running ticker and its elapsed time.
    pub fn start_ticker(&mut self) -> bool {
        let element = self.element();
        owner_of_mut(self).start_ticker(element)
    }

    /// Stops this state's ticker. Returns whether it was running.
    pub fn stop_ticker(&mut self) -> bool {
        let element = self.element();
        owner_of_mut(self).stop_ticker(element)
    }

    /// Whether this state's ticker runs.
    pub fn is_ticker_active(&self) -> bool {
        owner_of(self).is_ticker_active(self.element())
    }

    /// Schedules this element to rebuild in the next build phase. Use it from
    /// [`State::on_tick`](crate::State::on_tick) after the animation value
    /// changed; `set_state` through a handle does not work there, because
    /// the state is in use. Calling it during this element's own `build`
    /// has no effect, as in Flutter.
    pub fn mark_needs_build(&mut self) {
        let element = self.element();
        owner_of_mut(self).mark_needs_build(element);
    }
}

impl<S: 'static> StateHandle<S> {
    /// Starts the ticker of this handle's state, like
    /// [`BuildCx::start_ticker`]. For event callbacks. Returns false when
    /// the element is gone, is not stateful, or its ticker already runs.
    pub fn start_ticker(&self, cx: &mut impl OwnerContext) -> bool {
        owner_of_mut(cx).start_ticker(self.element())
    }

    /// Stops the ticker of this handle's state. Returns whether it was
    /// running.
    pub fn stop_ticker(&self, cx: &mut impl OwnerContext) -> bool {
        owner_of_mut(cx).stop_ticker(self.element())
    }

    /// Whether the ticker of this handle's state runs.
    pub fn is_ticker_active(&self, cx: &impl OwnerContext) -> bool {
        owner_of(cx).is_ticker_active(self.element())
    }
}
