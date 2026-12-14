//! [`KeepAlive`] and [`AutomaticKeepAlive`]: lazy list children that stay
//! alive while scrolled out of view.
//!
//! A lazy sliver drops the children that leave its cache area, losing their
//! state. A child whose [`SliverMultiBoxParentData::keep_alive`] flag is
//! set stays mounted instead (dormant: not laid out, painted or hit
//! tested). [`KeepAlive`] sets that flag; [`AutomaticKeepAlive`], which the
//! list delegates put around every child by default, sets it while any
//! state below it wants to be kept alive.
//!
//! A state asks by overriding [`State::wants_keep_alive`](crate::State::wants_keep_alive)
//! (checked after every build, Flutter's `AutomaticKeepAliveClientMixin`),
//! or by calling [`BuildCx::update_keep_alive`].

use std::collections::HashMap;

use molt_render::SliverMultiBoxParentData;

use crate::context::{BuildCx, owner_of_mut};
use crate::element::ElementId;
use crate::hooks::post_build;
use crate::notification::{Notification, NotificationListener};
use crate::owner::BuildOwner;
use crate::page_view::PageView;
use crate::scroll_view::{GridView, ListView};
use crate::sliver::SliverChildDelegate;
use crate::widget::{IntoWidget, State, StatefulWidget, StatelessWidget, Widget};

/// Sent up the tree when a keep-alive client starts or stops wanting to be
/// kept alive. [`AutomaticKeepAlive`] handles it. Flutter's
/// `KeepAliveNotification` and `KeepAliveHandle.release`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeepAliveNotification {
    /// The element that wants (or no longer wants) to be kept alive.
    pub client: ElementId,
    /// Whether it wants to be kept alive.
    pub keep_alive: bool,
}

impl Notification for KeepAliveNotification {}

/// The last keep-alive wish of each client that ever wanted one.
pub(crate) type KeepAliveClients = HashMap<ElementId, bool>;

impl BuildOwner {
    /// Records the keep-alive wish of `client` and tells the enclosing
    /// [`AutomaticKeepAlive`] after the build when it changed.
    pub(crate) fn note_keep_alive(&mut self, client: ElementId, keep_alive: bool) {
        let clients = &mut self.hooks.keep_alive_clients;
        if clients.get(&client).copied().unwrap_or(false) == keep_alive {
            return;
        }
        clients.insert(client, keep_alive);
        if clients.len() > 256 {
            let known: Vec<ElementId> = clients.keys().copied().collect();
            let dead: Vec<ElementId> = known.into_iter().filter(|&e| !self.contains(e)).collect();
            for e in dead {
                self.hooks.keep_alive_clients.remove(&e);
            }
        }
        self.add_post_build_callback(move |cx| {
            let notification = KeepAliveNotification { client, keep_alive };
            cx.owner_mut().dispatch_notification(client, &notification);
        });
    }
}

impl BuildCx<'_> {
    /// Tells the enclosing [`AutomaticKeepAlive`] whether this element wants
    /// to be kept alive. Flutter's `updateKeepAlive`. Cheap to call on
    /// every build: only changes are sent.
    pub fn update_keep_alive(&mut self, keep_alive: bool) {
        let element = self.element();
        owner_of_mut(self).note_keep_alive(element, keep_alive);
    }
}

/// Marks the lazy list child below it as kept alive or not. Flutter's
/// `KeepAlive` (a parent data widget there; here it writes the flag on its
/// child's render object after each build, so it can sit inside the list's
/// own parent data widget). Outside a lazy sliver it does nothing.
#[derive(Clone, Debug)]
pub struct KeepAlive {
    /// Whether the child stays alive out of view.
    pub keep_alive: bool,
    /// The child.
    pub child: Widget,
}

impl KeepAlive {
    /// A keep-alive marker around `child`.
    pub fn new<M>(keep_alive: bool, child: impl IntoWidget<M>) -> Self {
        Self {
            keep_alive,
            child: child.into_widget(),
        }
    }
}

impl StatelessWidget for KeepAlive {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        let keep_alive = self.keep_alive;
        post_build(cx, move |cx| {
            let owner = cx.owner_mut();
            if let Some(id) = owner.render_object_of(element) {
                owner
                    .render
                    .update_parent_data::<SliverMultiBoxParentData>(id, |d| d.keep_alive = keep_alive);
            }
        });
        self.child.clone()
    }
}

/// Keeps its lazy list child alive while any keep-alive client below it
/// asks to be. Flutter's `AutomaticKeepAlive`.
#[derive(Clone, Debug)]
pub struct AutomaticKeepAlive {
    /// The child.
    pub child: Widget,
}

impl AutomaticKeepAlive {
    /// An automatic keep-alive around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
        }
    }
}

/// The state of an [`AutomaticKeepAlive`]: its clients' wishes.
#[derive(Debug, Default)]
pub struct AutomaticKeepAliveState {
    clients: HashMap<ElementId, bool>,
}

impl StatefulWidget for AutomaticKeepAlive {
    type State = AutomaticKeepAliveState;

    fn create_state(&self) -> AutomaticKeepAliveState {
        AutomaticKeepAliveState::default()
    }
}

impl State<AutomaticKeepAlive> for AutomaticKeepAliveState {
    fn build(&mut self, widget: &AutomaticKeepAlive, cx: &mut BuildCx<'_>) -> Widget {
        let owner = owner_of_mut(cx);
        self.clients.retain(|&e, wants| *wants && owner.contains(e));
        let keep_alive = !self.clients.is_empty();
        let handle = cx.handle::<Self>();
        NotificationListener::<KeepAliveNotification>::new(
            KeepAlive::new(keep_alive, widget.child.clone()),
            move |cx, n: &KeepAliveNotification| {
                let known = handle.read(cx, |s| s.clients.get(&n.client).copied().unwrap_or(false));
                if known != Some(n.keep_alive) {
                    handle.set_state(cx, |s| {
                        s.clients.insert(n.client, n.keep_alive);
                    });
                }
                true
            },
        )
        .into_widget()
    }
}

impl SliverChildDelegate {
    /// Returns the delegate with `add_automatic_keep_alives` set.
    #[must_use]
    pub fn with_automatic_keep_alives(mut self, value: bool) -> Self {
        match &mut self {
            Self::Builder(d) => d.add_automatic_keep_alives = value,
            Self::List(d) => d.add_automatic_keep_alives = value,
        }
        self
    }
}

impl ListView {
    /// Sets whether each item gets an [`AutomaticKeepAlive`] (default
    /// true).
    #[must_use]
    pub fn add_automatic_keep_alives(mut self, value: bool) -> Self {
        self.delegate = self.delegate.with_automatic_keep_alives(value);
        self
    }
}

impl GridView {
    /// Sets whether each item gets an [`AutomaticKeepAlive`] (default
    /// true).
    #[must_use]
    pub fn add_automatic_keep_alives(mut self, value: bool) -> Self {
        self.delegate = self.delegate.with_automatic_keep_alives(value);
        self
    }
}

impl PageView {
    /// Sets whether each page gets an [`AutomaticKeepAlive`] (default
    /// true).
    #[must_use]
    pub fn add_automatic_keep_alives(mut self, value: bool) -> Self {
        self.delegate = self.delegate.with_automatic_keep_alives(value);
        self
    }
}
