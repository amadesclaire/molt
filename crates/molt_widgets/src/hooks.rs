//! Frame hooks: callbacks that run after a build pass and after layout.
//!
//! Flutter widgets such as `Overlay`, `Navigator` and `KeepAlive` defer
//! work to the end of the frame with `addPostFrameCallback` or
//! `scheduleMicrotask`, and slivers like `SliverPersistentHeader` rebuild
//! from inside layout. molt never builds during layout, so both kinds of
//! work go through the [`BuildOwner`]:
//!
//! - post-build callbacks ([`BuildOwner::add_post_build_callback`]) run
//!   once, after the dirty elements of a build pass were rebuilt and the
//!   removed ones unmounted. They may change state; whatever they dirty is
//!   rebuilt in the same build scope.
//! - after-layout hooks run after every layout round of
//!   [`BuildOwner::pump`], next to the layout builder requests. A hook
//!   reads what layout produced and may schedule rebuilds, which make the
//!   frame run another round.

use std::collections::HashMap;
use std::fmt;

use crate::context::{BuildCx, EventCx, OwnerContext, owner_of_mut};
use crate::element::ElementId;
use crate::owner::BuildOwner;

/// A deferred callback run after a build pass.
type PostBuildCallback = Box<dyn FnOnce(&mut EventCx<'_>)>;

/// An after-layout hook: called with the element that registered it,
/// returns whether it scheduled more work.
pub(crate) type AfterLayoutHook = fn(&mut BuildOwner, ElementId) -> bool;

/// The owner's pending frame hooks.
#[derive(Default)]
pub(crate) struct FrameHooks {
    post_build: Vec<PostBuildCallback>,
    /// Callbacks queued during the tick phase, run when it ends.
    after_ticks: Vec<PostBuildCallback>,
    /// Whether [`BuildOwner::begin_frame`] is ticking states.
    pub(crate) in_tick_phase: bool,
    after_layout: HashMap<ElementId, AfterLayoutHook>,
    /// Overlay portal controllers and their portals.
    pub(crate) portals: crate::overlay::PortalRecords,
    /// The last keep-alive wish of each keep-alive client.
    pub(crate) keep_alive_clients: crate::keep_alive::KeepAliveClients,
}

impl fmt::Debug for FrameHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameHooks")
            .field("post_build", &self.post_build.len())
            .field("after_ticks", &self.after_ticks.len())
            .field("in_tick_phase", &self.in_tick_phase)
            .field("after_layout", &self.after_layout.len())
            .field("portals", &self.portals.len())
            .field("keep_alive_clients", &self.keep_alive_clients.len())
            .finish()
    }
}

impl BuildOwner {
    /// Schedules `f` to run once after the current (or next) build pass,
    /// when every dirty element was rebuilt and removed elements were
    /// unmounted. State changes made by `f` are built in the same build
    /// scope. Like Flutter's `addPostFrameCallback`, but run before layout.
    pub fn add_post_build_callback(&mut self, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
        self.hooks.post_build.push(Box::new(f));
    }

    /// Runs `f` with an [`EventCx`] once the tick phase of
    /// [`begin_frame`](Self::begin_frame) is over, before the frame's
    /// build. Outside the tick phase it runs after the current (or next)
    /// build pass, like [`add_post_build_callback`](Self::add_post_build_callback).
    pub fn run_after_ticks(&mut self, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
        if self.hooks.in_tick_phase {
            self.hooks.after_ticks.push(Box::new(f));
        } else {
            self.hooks.post_build.push(Box::new(f));
        }
    }

    /// Runs the callbacks queued during the tick phase, including ones
    /// they queue.
    pub(crate) fn run_after_tick_callbacks(&mut self) {
        for _ in 0..8 {
            let callbacks = std::mem::take(&mut self.hooks.after_ticks);
            if callbacks.is_empty() {
                break;
            }
            for callback in callbacks {
                callback(&mut EventCx::new(self));
            }
        }
        // Anything still queued runs after the next build pass.
        let rest = std::mem::take(&mut self.hooks.after_ticks);
        self.hooks.post_build.extend(rest);
    }

    /// Runs the pending post-build callbacks, including ones they add.
    /// Returns whether any ran.
    pub(crate) fn run_post_build_callbacks(&mut self) -> bool {
        let mut ran = false;
        // Callbacks may add more callbacks; settle a few rounds at most and
        // leave the rest for the next build scope.
        for _ in 0..8 {
            let callbacks = std::mem::take(&mut self.hooks.post_build);
            if callbacks.is_empty() {
                break;
            }
            ran = true;
            for callback in callbacks {
                callback(&mut EventCx::new(self));
            }
        }
        ran
    }

    /// Registers `hook` to run for `element` after every layout round
    /// until the element is unmounted (or [`remove_after_layout_hook`]).
    ///
    /// [`remove_after_layout_hook`]: Self::remove_after_layout_hook
    pub(crate) fn add_after_layout_hook(&mut self, element: ElementId, hook: AfterLayoutHook) {
        self.hooks.after_layout.insert(element, hook);
    }

    /// Unregisters the after-layout hook of `element`.
    #[allow(dead_code)] // Kept for symmetry; hooks are dropped with their element.
    pub(crate) fn remove_after_layout_hook(&mut self, element: ElementId) {
        self.hooks.after_layout.remove(&element);
    }

    /// Runs every after-layout hook, dropping the ones whose element is
    /// gone. Returns whether any hook scheduled more work.
    pub(crate) fn run_after_layout_hooks(&mut self) -> bool {
        let mut work = crate::overlay::sweep_portals(self);
        if self.hooks.after_layout.is_empty() {
            return work;
        }
        let mut hooks: Vec<(ElementId, AfterLayoutHook)> =
            self.hooks.after_layout.iter().map(|(&e, &h)| (e, h)).collect();
        // Shallowest first, so a parent's rebuild settles before its
        // children are asked.
        hooks.sort_by_key(|&(e, _)| self.depth(e).unwrap_or(usize::MAX));
        for (element, hook) in hooks {
            if !self.contains(element) {
                self.hooks.after_layout.remove(&element);
                continue;
            }
            work |= hook(self, element);
        }
        work
    }
}

impl BuildCx<'_> {
    /// Schedules `f` to run once after the current build pass. See
    /// [`BuildOwner::add_post_build_callback`].
    pub fn add_post_build_callback(&mut self, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
        owner_of_mut(self).add_post_build_callback(f);
    }
}

impl BuildCx<'_> {
    /// Queues `f` to run with an [`EventCx`] right after the tick phase of
    /// the current frame. This is how [`State::on_tick`](crate::State::on_tick)
    /// runs user callbacks (an `on_end`, an `on_dismissed`): the state is
    /// taken out of its element during `on_tick`, so callbacks that use
    /// handles to it, or that need an `EventCx`, must wait until the ticks
    /// are done. Called outside a tick, `f` runs after the current build
    /// pass instead.
    pub fn run_after_ticks(&mut self, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
        owner_of_mut(self).run_after_ticks(f);
    }
}

impl EventCx<'_> {
    /// Schedules `f` to run once after the next build pass. See
    /// [`BuildOwner::add_post_build_callback`].
    pub fn add_post_build_callback(&mut self, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
        self.owner_mut().add_post_build_callback(f);
    }
}

/// Schedules `f` after the next build pass from any context.
pub(crate) fn post_build(cx: &mut impl OwnerContext, f: impl FnOnce(&mut EventCx<'_>) + 'static) {
    owner_of_mut(cx).add_post_build_callback(f);
}
