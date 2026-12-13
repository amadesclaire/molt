//! Notifications that bubble up the element tree, like Flutter's
//! `Notification` and `NotificationListener`.
//!
//! A notification is plain data. [`BuildOwner::dispatch_notification`]
//! walks from an element up to the root and calls every
//! [`NotificationListener`] for that notification type on the way, nearest
//! first, until one returns true. Listeners are found by the concrete type
//! of their widget, so a `NotificationListener<ScrollNotification>` only
//! hears scroll notifications.
//!
//! Scrollables dispatch their [`ScrollNotification`]s this way after every
//! input event, every frame's tick and every layout (see
//! [`Scrollable`](crate::Scrollable)).

use std::any::Any;
use std::fmt;
use std::rc::Rc;

use molt_scroll::ScrollNotification;

use crate::context::{BuildCx, EventCx};
use crate::element::ElementId;
use crate::owner::BuildOwner;
use crate::widget::{IntoWidget, StatelessWidget, Widget};

/// Data that can bubble up the element tree to [`NotificationListener`]s.
/// Flutter's `Notification`.
pub trait Notification: Any + fmt::Debug {
    /// Whether an ancestor configured by `widget` adds one to the depth
    /// listeners above it see. Flutter counts viewports between the source
    /// and the listener for scroll notifications; molt counts the
    /// [`Scrollable`](crate::Scrollable)s above the source, which gives the
    /// same depth to every listener outside a scrollable's own internals.
    /// The default counts nothing.
    fn is_depth_boundary(widget: &Widget) -> bool
    where
        Self: Sized,
    {
        let _ = widget;
        false
    }
}

impl Notification for ScrollNotification {
    fn is_depth_boundary(widget: &Widget) -> bool {
        widget.is::<crate::scrollable::Scrollable>()
    }
}

/// A listener callback: the notification and its depth (how many depth
/// boundaries lie between the source and the listener; 0 for the nearest
/// source). Returns true to stop the notification from bubbling further.
pub type NotificationCallback<N> = Rc<dyn Fn(&mut EventCx<'_>, &N, usize) -> bool>;

/// Calls a callback for notifications of type `N` dispatched below it.
/// Flutter's `NotificationListener<T>`.
///
/// The callback returns true to stop the notification, false to let it
/// bubble on to listeners further up.
pub struct NotificationListener<N> {
    on_notification: NotificationCallback<N>,
    child: Widget,
}

impl<N> Clone for NotificationListener<N> {
    fn clone(&self) -> Self {
        Self {
            on_notification: Rc::clone(&self.on_notification),
            child: self.child.clone(),
        }
    }
}

impl<N> fmt::Debug for NotificationListener<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotificationListener")
            .field("type", &std::any::type_name::<N>())
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl<N: Notification> NotificationListener<N> {
    /// Listens for `N` below `child` with `f`.
    pub fn new<M>(child: impl IntoWidget<M>, f: impl Fn(&mut EventCx<'_>, &N) -> bool + 'static) -> Self {
        Self {
            on_notification: Rc::new(move |cx, n, _| f(cx, n)),
            child: child.into_widget(),
        }
    }

    /// Like [`new`](Self::new), with the notification's depth passed to `f`
    /// (Flutter's `ScrollNotification.depth`).
    pub fn with_depth<M>(
        child: impl IntoWidget<M>,
        f: impl Fn(&mut EventCx<'_>, &N, usize) -> bool + 'static,
    ) -> Self {
        Self {
            on_notification: Rc::new(f),
            child: child.into_widget(),
        }
    }
}

impl<N: Notification> StatelessWidget for NotificationListener<N> {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        self.child.clone()
    }
}

impl BuildOwner {
    /// Bubbles `notification` from `from` (inclusive) up to the root,
    /// calling each [`NotificationListener<N>`] on the way, nearest first,
    /// until one returns true. Returns whether a listener stopped it.
    /// Flutter's `Notification.dispatch`.
    ///
    /// The listeners on the path are collected before the first one runs,
    /// so a listener that changes the tree does not change who hears this
    /// notification.
    pub fn dispatch_notification<N: Notification>(&mut self, from: ElementId, notification: &N) -> bool {
        let mut listeners: Vec<(NotificationCallback<N>, usize)> = Vec::new();
        let mut depth = 0;
        let mut current = Some(from);
        while let Some(element) = current {
            if let Some(widget) = self.widget(element) {
                if let Some(listener) = widget.downcast_ref::<NotificationListener<N>>() {
                    listeners.push((Rc::clone(&listener.on_notification), depth));
                }
                if element != from && N::is_depth_boundary(widget) {
                    depth += 1;
                }
            }
            current = self.parent(element);
        }
        for (callback, depth) in listeners {
            if callback(&mut EventCx::new(self), notification, depth) {
                return true;
            }
        }
        false
    }
}
