//! Flutter's `ScaffoldMessenger`: the queue of snack bars and Material
//! banners that the [`Scaffold`](crate::Scaffold)s below show.

use std::collections::VecDeque;
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use molt_animation::AnimationController;
use molt_widgets::{
    BuildCx, BuildOwner, ElementId, EventCx, InheritedWidget, IntoWidget, OwnerContext, State, StateHandle,
    StatefulWidget, ValueCallback, Widget,
};

use crate::banner::{MATERIAL_BANNER_TRANSITION_DURATION, MaterialBanner};
use crate::snack_bar::{SNACK_BAR_TRANSITION_DURATION, SnackBar, SnackBarClosedReason};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Identifies a snack bar or banner shown by a [`ScaffoldMessenger`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MessageId(u64);

impl MessageId {
    fn next() -> Self {
        Self(NEXT_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// Why a Material banner went away. Flutter's `MaterialBannerClosedReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaterialBannerClosedReason {
    /// It was dismissed.
    Dismiss,
    /// It was swiped away.
    Swipe,
    /// It was hidden with an animation.
    Hide,
    /// It was removed without animation.
    Remove,
}

/// Keeps the snack bars and Material banners of the
/// [`Scaffold`](crate::Scaffold)s below it: one shows at a time, the others
/// wait in a queue. Flutter's `ScaffoldMessenger`.
/// [`MaterialApp`](crate::MaterialApp) puts one above its navigator, so
/// messages survive page changes.
///
/// A snack bar animates in over 250 ms, stays for its
/// [`duration`](SnackBar::duration) (counted from when it is fully shown)
/// and animates out; then the next one comes in. The state drives this
/// from its ticker, so the clock runs while a snack bar shows.
#[derive(Clone, Debug)]
pub struct ScaffoldMessenger {
    /// The subtree.
    pub child: Widget,
}

impl ScaffoldMessenger {
    /// A messenger for `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
        }
    }

    /// The handle of the nearest messenger above the element being built.
    /// Flutter's `ScaffoldMessenger.maybeOf`. Does not rebuild the caller
    /// when messages change.
    pub fn of(cx: &BuildCx<'_>) -> Option<ScaffoldMessengerHandle> {
        cx.get_inherited::<ScaffoldMessengerScope>().map(|s| s.handle)
    }

    /// The nearest messenger at or above `element`. For callbacks and
    /// tests: `cx.owner()` in an event callback, `tester.owner()` in a
    /// test.
    pub fn of_element(owner: &BuildOwner, element: ElementId) -> Option<ScaffoldMessengerHandle> {
        let mut current = Some(element);
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<ScaffoldMessenger>) {
                return Some(ScaffoldMessengerHandle { element: e });
            }
            current = owner.parent(e);
        }
        None
    }
}

/// A function called once with the reason a snack bar closed.
pub type SnackBarClosedCallback = ValueCallback<SnackBarClosedReason>;

struct QueuedSnackBar {
    id: MessageId,
    snack_bar: SnackBar,
    on_closed: Option<SnackBarClosedCallback>,
}

struct QueuedBanner {
    id: MessageId,
    banner: MaterialBanner,
}

/// The state of a [`ScaffoldMessenger`].
pub struct ScaffoldMessengerState {
    snack_bars: VecDeque<QueuedSnackBar>,
    snack_controller: AnimationController,
    snack_hide_reason: Option<SnackBarClosedReason>,
    /// Ticker time at which the current snack bar was fully shown.
    snack_shown_at: Option<Duration>,
    banners: VecDeque<QueuedBanner>,
    banner_controller: AnimationController,
    banner_hiding: bool,
    /// The ticker time of the last tick.
    now: Duration,
}

impl fmt::Debug for ScaffoldMessengerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScaffoldMessengerState")
            .field("snack_bars", &self.snack_bars.len())
            .field("snack_animation", &self.snack_controller.value())
            .field("banners", &self.banners.len())
            .finish_non_exhaustive()
    }
}

impl StatefulWidget for ScaffoldMessenger {
    type State = ScaffoldMessengerState;

    fn create_state(&self) -> ScaffoldMessengerState {
        ScaffoldMessengerState {
            snack_bars: VecDeque::new(),
            snack_controller: AnimationController::new(SNACK_BAR_TRANSITION_DURATION),
            snack_hide_reason: None,
            snack_shown_at: None,
            banners: VecDeque::new(),
            banner_controller: AnimationController::new(MATERIAL_BANNER_TRANSITION_DURATION),
            banner_hiding: false,
            now: Duration::ZERO,
        }
    }
}

impl ScaffoldMessengerState {
    /// The snack bar showing (or about to), with its animation value and
    /// whether it is going away.
    fn snack_snapshot(&self) -> Option<SnackBarSnapshot> {
        let current = self.snack_bars.front()?;
        Some(SnackBarSnapshot {
            id: current.id,
            snack_bar: current.snack_bar.clone(),
            animation: self.snack_controller.value(),
            hiding: self.snack_hide_reason.is_some(),
        })
    }

    fn banner_snapshot(&self) -> Option<BannerSnapshot> {
        let current = self.banners.front()?;
        Some(BannerSnapshot {
            id: current.id,
            banner: current.banner.clone(),
            animation: self.banner_controller.value(),
        })
    }

    /// Number of snack bars shown or waiting.
    pub fn snack_bar_count(&self) -> usize {
        self.snack_bars.len()
    }

    /// The animation value of the current snack bar.
    pub fn snack_bar_animation(&self) -> f64 {
        self.snack_controller.value()
    }

    fn show_snack_bar(
        &mut self,
        snack_bar: SnackBar,
        on_closed: Option<SnackBarClosedCallback>,
    ) -> MessageId {
        let id = MessageId::next();
        self.snack_bars.push_back(QueuedSnackBar {
            id,
            snack_bar,
            on_closed,
        });
        if self.snack_bars.len() == 1 {
            self.snack_controller.forward(Some(0.0));
        }
        id
    }

    /// Starts hiding the current snack bar. Returns the callback to call
    /// at once when it was not visible and was removed instead.
    fn hide_snack_bar(
        &mut self,
        reason: SnackBarClosedReason,
    ) -> Option<(SnackBarClosedCallback, SnackBarClosedReason)> {
        self.snack_bars.front()?;
        if self.snack_hide_reason.is_some() {
            return None;
        }
        if self.snack_controller.is_dismissed() {
            return self.remove_snack_bar(reason);
        }
        self.snack_hide_reason = Some(reason);
        self.snack_shown_at = None;
        self.snack_controller.reverse(None);
        None
    }

    /// Removes the current snack bar at once and starts the next one.
    fn remove_snack_bar(
        &mut self,
        reason: SnackBarClosedReason,
    ) -> Option<(SnackBarClosedCallback, SnackBarClosedReason)> {
        let removed = self.snack_bars.pop_front()?;
        self.snack_hide_reason = None;
        self.snack_shown_at = None;
        self.snack_controller.stop();
        self.snack_controller.set_value(0.0);
        if !self.snack_bars.is_empty() {
            self.snack_controller.forward(Some(0.0));
        }
        removed.on_closed.map(|f| (f, reason))
    }

    fn show_banner(&mut self, banner: MaterialBanner) -> MessageId {
        let id = MessageId::next();
        self.banners.push_back(QueuedBanner { id, banner });
        if self.banners.len() == 1 {
            self.banner_controller.forward(Some(0.0));
        }
        id
    }

    fn hide_banner(&mut self) {
        if self.banners.is_empty() || self.banner_hiding {
            return;
        }
        if self.banner_controller.is_dismissed() {
            self.remove_banner();
            return;
        }
        self.banner_hiding = true;
        self.banner_controller.reverse(None);
    }

    fn remove_banner(&mut self) {
        if self.banners.pop_front().is_none() {
            return;
        }
        self.banner_hiding = false;
        self.banner_controller.stop();
        self.banner_controller.set_value(0.0);
        if !self.banners.is_empty() {
            self.banner_controller.forward(Some(0.0));
        }
    }

    /// Whether the ticker has to keep running: an animation runs or a snack
    /// bar waits for its timeout.
    fn needs_ticks(&self) -> bool {
        self.snack_controller.is_animating()
            || self.banner_controller.is_animating()
            || (!self.snack_bars.is_empty() && self.snack_hide_reason.is_none())
    }
}

impl State<ScaffoldMessenger> for ScaffoldMessengerState {
    fn on_tick(&mut self, _widget: &ScaffoldMessenger, cx: &mut BuildCx<'_>, elapsed: Duration) {
        self.now = elapsed;
        let snack = self.snack_controller.tick(elapsed);
        let banner = self.banner_controller.tick(elapsed);
        let mut changed = snack.changed || banner.changed;
        let mut closed = None;
        if self.snack_hide_reason.is_none()
            && !self.snack_bars.is_empty()
            && self.snack_controller.is_completed()
        {
            let shown_at = *self.snack_shown_at.get_or_insert(elapsed);
            let duration = self
                .snack_bars
                .front()
                .map_or(Duration::ZERO, |s| s.snack_bar.duration);
            if elapsed.saturating_sub(shown_at) >= duration {
                closed = self.hide_snack_bar(SnackBarClosedReason::Timeout);
                // Start the reverse run on this frame.
                self.snack_controller.tick(elapsed);
                changed = true;
            }
        }
        if let Some(reason) = self.snack_hide_reason
            && self.snack_controller.is_dismissed()
        {
            closed = self.remove_snack_bar(reason);
            self.snack_controller.tick(elapsed);
            changed = true;
        }
        if self.banner_hiding && self.banner_controller.is_dismissed() {
            self.remove_banner();
            self.banner_controller.tick(elapsed);
            changed = true;
        }
        if let Some((callback, reason)) = closed {
            cx.add_post_build_callback(move |cx| callback(cx, reason));
        }
        if changed {
            cx.mark_needs_build();
        }
        if !self.needs_ticks() {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &ScaffoldMessenger, cx: &mut BuildCx<'_>) -> Widget {
        ScaffoldMessengerScope {
            handle: ScaffoldMessengerHandle {
                element: cx.element(),
            },
            snack_bar: self.snack_snapshot(),
            banner: self.banner_snapshot(),
            child: widget.child.clone(),
        }
        .into_widget()
    }
}

/// The current snack bar as the scaffolds see it.
#[derive(Clone, Debug)]
pub(crate) struct SnackBarSnapshot {
    pub(crate) id: MessageId,
    pub(crate) snack_bar: SnackBar,
    pub(crate) animation: f64,
    pub(crate) hiding: bool,
}

/// The current banner as the scaffolds see it.
#[derive(Clone, Debug)]
pub(crate) struct BannerSnapshot {
    pub(crate) id: MessageId,
    pub(crate) banner: MaterialBanner,
    pub(crate) animation: f64,
}

/// Carries the messenger's handle and current messages down to the
/// scaffolds.
#[derive(Debug)]
pub(crate) struct ScaffoldMessengerScope {
    pub(crate) handle: ScaffoldMessengerHandle,
    pub(crate) snack_bar: Option<SnackBarSnapshot>,
    pub(crate) banner: Option<BannerSnapshot>,
    child: Widget,
}

impl InheritedWidget for ScaffoldMessengerScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        let snack = |s: &Option<SnackBarSnapshot>| s.as_ref().map(|s| (s.id, s.animation, s.hiding));
        let banner = |b: &Option<BannerSnapshot>| b.as_ref().map(|b| (b.id, b.animation));
        snack(&self.snack_bar) != snack(&old.snack_bar) || banner(&self.banner) != banner(&old.banner)
    }
}

/// A copyable handle to a mounted [`ScaffoldMessenger`]. Get one with
/// [`ScaffoldMessenger::of`]. Calls on an unmounted messenger do nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScaffoldMessengerHandle {
    element: ElementId,
}

impl ScaffoldMessengerHandle {
    /// The messenger's element.
    pub fn element(&self) -> ElementId {
        self.element
    }

    fn state(self) -> StateHandle<ScaffoldMessengerState> {
        StateHandle::new(self.element)
    }

    fn update<R>(
        self,
        cx: &mut impl OwnerContext,
        f: impl FnOnce(&mut ScaffoldMessengerState) -> R,
    ) -> Option<R> {
        let mut out = None;
        let state = self.state();
        state.set_state(cx, |s| out = Some(f(s)));
        let needs_ticks = state
            .read(cx, ScaffoldMessengerState::needs_ticks)
            .unwrap_or(false);
        if needs_ticks {
            state.start_ticker(cx);
        }
        out
    }

    /// Queues `snack_bar`; it shows once those before it are gone. Flutter's
    /// `showSnackBar`.
    pub fn show_snack_bar(&self, cx: &mut impl OwnerContext, snack_bar: SnackBar) -> Option<MessageId> {
        self.update(cx, |s| s.show_snack_bar(snack_bar, None))
    }

    /// [`show_snack_bar`](Self::show_snack_bar) with a callback that gets
    /// the reason the snack bar closed.
    pub fn show_snack_bar_with(
        &self,
        cx: &mut EventCx<'_>,
        snack_bar: SnackBar,
        on_closed: impl Fn(&mut EventCx<'_>, SnackBarClosedReason) + 'static,
    ) -> Option<MessageId> {
        self.update(cx, |s| s.show_snack_bar(snack_bar, Some(Rc::new(on_closed))))
    }

    /// Animates the current snack bar out; the next one follows. Flutter's
    /// `hideCurrentSnackBar`.
    pub fn hide_current_snack_bar(&self, cx: &mut EventCx<'_>, reason: SnackBarClosedReason) {
        if let Some(Some((callback, reason))) = self.update(cx, |s| s.hide_snack_bar(reason)) {
            callback(cx, reason);
        }
    }

    /// Removes the current snack bar at once; the next one comes in.
    /// Flutter's `removeCurrentSnackBar`.
    pub fn remove_current_snack_bar(&self, cx: &mut EventCx<'_>) {
        self.remove_current_snack_bar_with_reason(cx, SnackBarClosedReason::Remove);
    }

    /// [`remove_current_snack_bar`](Self::remove_current_snack_bar) giving
    /// the close callback `reason` (Flutter's `reason` argument).
    pub fn remove_current_snack_bar_with_reason(&self, cx: &mut EventCx<'_>, reason: SnackBarClosedReason) {
        if let Some(Some((callback, reason))) = self.update(cx, |s| s.remove_snack_bar(reason)) {
            callback(cx, reason);
        }
    }

    /// Drops the waiting snack bars and hides the current one. Flutter's
    /// `clearSnackBars`.
    pub fn clear_snack_bars(&self, cx: &mut EventCx<'_>) {
        let closed = self.update(cx, |s| {
            s.snack_bars.truncate(1);
            s.hide_snack_bar(SnackBarClosedReason::Hide)
        });
        if let Some(Some((callback, reason))) = closed {
            callback(cx, reason);
        }
    }

    /// The id of the snack bar showing, if any.
    pub fn current_snack_bar(&self, cx: &impl OwnerContext) -> Option<MessageId> {
        self.state()
            .read(cx, |s| s.snack_bars.front().map(|q| q.id))
            .flatten()
    }

    /// The ids of the snack bars showing and waiting, current first.
    pub fn snack_bar_queue(&self, cx: &impl OwnerContext) -> Vec<MessageId> {
        self.state()
            .read(cx, |s| s.snack_bars.iter().map(|q| q.id).collect())
            .unwrap_or_default()
    }

    /// The animation value of the current snack bar, 0 to 1.
    pub fn snack_bar_animation(&self, cx: &impl OwnerContext) -> f64 {
        self.state()
            .read(cx, ScaffoldMessengerState::snack_bar_animation)
            .unwrap_or(0.0)
    }

    /// Queues `banner`. Flutter's `showMaterialBanner`.
    pub fn show_material_banner(
        &self,
        cx: &mut impl OwnerContext,
        banner: MaterialBanner,
    ) -> Option<MessageId> {
        self.update(cx, |s| s.show_banner(banner))
    }

    /// Animates the current banner out. Flutter's
    /// `hideCurrentMaterialBanner`.
    pub fn hide_current_material_banner(&self, cx: &mut impl OwnerContext) {
        self.update(cx, ScaffoldMessengerState::hide_banner);
    }

    /// Removes the current banner at once. Flutter's
    /// `removeCurrentMaterialBanner`.
    pub fn remove_current_material_banner(&self, cx: &mut impl OwnerContext) {
        self.update(cx, ScaffoldMessengerState::remove_banner);
    }

    /// Drops the waiting banners and hides the current one. Flutter's
    /// `clearMaterialBanners`.
    pub fn clear_material_banners(&self, cx: &mut impl OwnerContext) {
        self.update(cx, |s| {
            s.banners.truncate(1);
            s.hide_banner();
        });
    }

    /// The id of the banner showing, if any.
    pub fn current_material_banner(&self, cx: &impl OwnerContext) -> Option<MessageId> {
        self.state()
            .read(cx, |s| s.banners.front().map(|q| q.id))
            .flatten()
    }
}
