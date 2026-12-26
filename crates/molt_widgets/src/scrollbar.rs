//! [`Scrollbar`]: a thumb showing where a scrollable is, Flutter's
//! `RawScrollbar` without theming.
//!
//! The scrollbar listens to the [`ScrollNotification`]s of the scrollable
//! directly below it (depth 0) and places the thumb with
//! [`scrollbar_geometry`] from `molt_scroll`. Unless `thumb_visibility` is
//! set it fades in when scrolling starts and fades out 600 ms after it
//! ends, over 300 ms (Flutter's `timeToFade` and `fadeDuration`), on its
//! ticker. Dragging the thumb scrolls proportionally; tapping the track
//! before or after the thumb animates by 80% of the viewport.
//!
//! The thumb is a [`ColoredBox`] (rectangular, no radius) in a strip along
//! the trailing edge (right for vertical, bottom for horizontal).

use std::time::Duration;

use molt_core::{Axis, Color, Rect};
use molt_scroll::{
    FixedScrollMetrics, ScrollNotification, ScrollbarConfig, ScrollbarGeometry, scrollbar_geometry,
    scrollbar_track_to_scroll,
};

use crate::basic::{ColoredBox, Positioned, SizedBox, Stack};
use crate::context::{BuildCx, EventCx};
use crate::element::ElementId;
use crate::gesture_detector::GestureDetector;
use crate::listener::HitTestBehavior;
use crate::notification::NotificationListener;
use crate::owner::BuildOwner;
use crate::scrollable::{SCROLL_PAGE_FACTOR, ScrollController, Scrollable, ScrollableHandle};
use crate::widget::{IntoWidget, State, StatefulWidget, Widget};

/// How long the thumb stays after scrolling ends. Flutter's `timeToFade`.
pub const SCROLLBAR_TIME_TO_FADE: Duration = Duration::from_millis(600);

/// How long the thumb takes to fade out. Flutter's `fadeDuration`.
pub const SCROLLBAR_FADE_DURATION: Duration = Duration::from_millis(300);

/// How long a track tap animates.
const TRACK_TAP_DURATION: Duration = Duration::from_millis(100);

/// A scrollbar over the scrollable in `child`. Flutter's `RawScrollbar`.
#[derive(Clone, Debug)]
pub struct Scrollbar {
    /// The scrollable's subtree.
    pub child: Widget,
    /// The scrollable to drive. `None` drives the first scrollable below.
    pub controller: Option<ScrollController>,
    /// Always show the thumb instead of fading it. Default false.
    pub thumb_visibility: bool,
    /// Thumb thickness across the axis. Default 6, Flutter's
    /// `_kScrollbarThickness`.
    pub thickness: f64,
    /// Thumb color. Default 50% black.
    pub thumb_color: Color,
    /// Main axis geometry settings.
    pub config: ScrollbarConfig,
    /// Whether the thumb can be dragged and the track tapped. Default true.
    pub interactive: bool,
}

impl Scrollbar {
    /// A scrollbar for the scrollable in `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
            controller: None,
            thumb_visibility: false,
            thickness: 6.0,
            thumb_color: Color::from_rgba8(0, 0, 0, 128),
            config: ScrollbarConfig::default(),
            interactive: true,
        }
    }

    /// Sets `thumb_visibility`.
    pub fn thumb_visibility(mut self, visible: bool) -> Self {
        self.thumb_visibility = visible;
        self
    }

    /// Sets the controller.
    pub fn controller(mut self, controller: ScrollController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Sets the thickness.
    pub fn thickness(mut self, thickness: f64) -> Self {
        self.thickness = thickness;
        self
    }
}

/// The state of a [`Scrollbar`].
#[derive(Debug, Default)]
pub struct ScrollbarState {
    metrics: Option<FixedScrollMetrics>,
    opacity: f64,
    scrolling: bool,
    dragging: bool,
}

impl ScrollbarState {
    /// The latest metrics of the scrollable.
    pub fn metrics(&self) -> Option<FixedScrollMetrics> {
        self.metrics
    }

    /// The thumb's opacity, 0 to 1 (always 1 with `thumb_visibility`).
    pub fn opacity(&self) -> f64 {
        self.opacity
    }

    /// The track and thumb along the main axis, or `None` when there is
    /// nothing to scroll.
    pub fn geometry(&self, config: &ScrollbarConfig) -> Option<ScrollbarGeometry> {
        scrollbar_geometry(&self.metrics?, config)
    }

    /// The thumb's rectangle in the scrollbar's coordinates, for a
    /// scrollbar of `size` and `thickness`.
    pub fn thumb_rect(&self, widget: &Scrollbar, size: molt_core::Size) -> Option<Rect> {
        let g = self.geometry(&widget.config)?;
        let axis = self.metrics?.axis_direction.axis();
        Some(match axis {
            Axis::Vertical => Rect::from_ltwh(
                size.width - widget.thickness,
                g.thumb_offset,
                widget.thickness,
                g.thumb_extent,
            ),
            Axis::Horizontal => Rect::from_ltwh(
                g.thumb_offset,
                size.height - widget.thickness,
                g.thumb_extent,
                widget.thickness,
            ),
        })
    }
}

impl StatefulWidget for Scrollbar {
    type State = ScrollbarState;

    fn create_state(&self) -> ScrollbarState {
        ScrollbarState::default()
    }
}

/// The scrollable a scrollbar drives.
fn target(
    owner: &BuildOwner,
    element: ElementId,
    controller: Option<ScrollController>,
) -> Option<ScrollableHandle> {
    if let Some(controller) = controller {
        return controller.scrollable(owner);
    }
    owner
        .descendants(element)
        .into_iter()
        .find(|&e| owner.widget(e).is_some_and(Widget::is::<Scrollable>))
        .map(ScrollableHandle::new)
}

fn on_notification(cx: &mut EventCx<'_>, element: ElementId, notification: &ScrollNotification) {
    let owner = cx.owner_mut();
    let restart = owner
        .with_state_mut::<ScrollbarState, _>(element, |s| {
            s.metrics = Some(*notification.metrics());
            match notification {
                ScrollNotification::ScrollStart { .. } => {
                    s.scrolling = true;
                    s.opacity = 1.0;
                    false
                }
                ScrollNotification::ScrollUpdate { .. } | ScrollNotification::Overscroll { .. } => {
                    s.opacity = 1.0;
                    true
                }
                ScrollNotification::ScrollEnd { .. } => {
                    s.scrolling = false;
                    true
                }
                ScrollNotification::UserScroll { .. } | ScrollNotification::ScrollMetricsChanged { .. } => {
                    false
                }
            }
        })
        .unwrap_or(false);
    if restart {
        // Restart the fade clock.
        owner.stop_ticker(element);
        owner.start_ticker(element);
    }
    owner.mark_needs_build(element);
}

/// The axis component of an offset.
fn along(axis: Axis, offset: molt_core::Offset) -> f64 {
    match axis {
        Axis::Vertical => offset.dy,
        Axis::Horizontal => offset.dx,
    }
}

impl State<Scrollbar> for ScrollbarState {
    fn init_state(&mut self, widget: &Scrollbar, _cx: &mut BuildCx<'_>) {
        self.opacity = if widget.thumb_visibility { 1.0 } else { 0.0 };
    }

    fn on_tick(&mut self, widget: &Scrollbar, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let old = self.opacity;
        if widget.thumb_visibility || self.scrolling || self.dragging {
            self.opacity = 1.0;
            cx.stop_ticker();
        } else if elapsed < SCROLLBAR_TIME_TO_FADE {
            self.opacity = 1.0;
        } else {
            let t = elapsed.saturating_sub(SCROLLBAR_TIME_TO_FADE).as_secs_f64()
                / SCROLLBAR_FADE_DURATION.as_secs_f64();
            self.opacity = (1.0 - t).clamp(0.0, 1.0);
            if self.opacity == 0.0 {
                cx.stop_ticker();
            }
        }
        if self.opacity != old {
            cx.mark_needs_build();
        }
    }

    fn build(&mut self, widget: &Scrollbar, cx: &mut BuildCx<'_>) -> Widget {
        let element = cx.element();
        if widget.thumb_visibility {
            self.opacity = 1.0;
        }
        let listener = NotificationListener::<ScrollNotification>::with_depth(
            widget.child.clone(),
            move |cx, notification, depth| {
                if depth == 0 {
                    on_notification(cx, element, notification);
                }
                false
            },
        )
        .into_widget();
        let (Some(metrics), Some(geometry)) = (self.metrics, self.geometry(&widget.config)) else {
            return Stack::new([listener]).into_widget();
        };
        let axis = metrics.axis_direction.axis();
        let thickness = widget.thickness;
        #[allow(clippy::cast_possible_truncation)]
        let color = widget.thumb_color.scale_alpha(self.opacity as f32);
        let thumb = ColoredBox::new(color).child(SizedBox::expand());
        let thumb = match axis {
            Axis::Vertical => Positioned::new(thumb)
                .left(0.0)
                .right(0.0)
                .top(geometry.thumb_offset)
                .height(geometry.thumb_extent),
            Axis::Horizontal => Positioned::new(thumb)
                .top(0.0)
                .bottom(0.0)
                .left(geometry.thumb_offset)
                .width(geometry.thumb_extent),
        };
        let mut track: Widget = Stack::new([thumb.into_widget()]).into_widget();
        if widget.interactive && self.opacity > 0.0 {
            track = interactive_track(track, axis, element, widget.controller, widget.config);
        }
        let strip = match axis {
            Axis::Vertical => Positioned::new(track)
                .top(0.0)
                .bottom(0.0)
                .right(0.0)
                .width(thickness),
            Axis::Horizontal => Positioned::new(track)
                .left(0.0)
                .right(0.0)
                .bottom(0.0)
                .height(thickness),
        };
        Stack::new([listener, strip.into_widget()]).into_widget()
    }
}

/// Wraps the scrollbar track in the gestures that page on a track tap and
/// scroll when the thumb is dragged.
fn interactive_track(
    track: Widget,
    axis: Axis,
    element: ElementId,
    controller: Option<ScrollController>,
    config: ScrollbarConfig,
) -> Widget {
    let on_tap_up = move |cx: &mut EventCx<'_>, details: &molt_gestures::TapUpDetails| {
        let position = along(axis, details.local_position);
        let Some(target) = target(cx.owner(), element, controller) else {
            return;
        };
        let Some(metrics) = target.metrics(cx) else {
            return;
        };
        let Some(g) = scrollbar_geometry(&metrics, &config) else {
            return;
        };
        let mut increment = SCROLL_PAGE_FACTOR * metrics.viewport_dimension;
        if position < g.thumb_offset {
            increment = -increment;
        } else if position <= g.thumb_offset + g.thumb_extent {
            return;
        }
        if metrics.axis_direction.is_reversed() {
            increment = -increment;
        }
        let to = (metrics.pixels + increment)
            .max(metrics.min_scroll_extent)
            .min(metrics.max_scroll_extent);
        target.animate_to(cx, to, TRACK_TAP_DURATION, molt_animation::curves::EASE_IN_OUT);
    };
    let on_start = move |cx: &mut EventCx<'_>, details: &molt_gestures::DragStartDetails| {
        let position = along(axis, details.local_position);
        let owner = cx.owner_mut();
        owner.with_state_mut::<ScrollbarState, _>(element, |s| {
            s.dragging = s
                .geometry(&config)
                .is_some_and(|g| position >= g.thumb_offset && position <= g.thumb_offset + g.thumb_extent);
        });
    };
    let on_update = move |cx: &mut EventCx<'_>, details: &molt_gestures::DragUpdateDetails| {
        let dragging = cx
            .owner()
            .with_state::<ScrollbarState, _>(element, |s| s.dragging)
            .unwrap_or(false);
        if !dragging {
            return;
        }
        let Some(target) = target(cx.owner(), element, controller) else {
            return;
        };
        let Some(metrics) = target.metrics(cx) else {
            return;
        };
        let delta = details
            .primary_delta
            .unwrap_or_else(|| along(axis, details.delta));
        let mut scroll = scrollbar_track_to_scroll(&metrics, &config, delta);
        if metrics.axis_direction.is_reversed() {
            scroll = -scroll;
        }
        let to = (metrics.pixels + scroll)
            .max(metrics.min_scroll_extent)
            .min(metrics.max_scroll_extent);
        target.jump_to(cx, to);
    };
    let on_end = move |cx: &mut EventCx<'_>| {
        cx.owner_mut()
            .with_state_mut::<ScrollbarState, _>(element, |s| s.dragging = false);
        cx.owner_mut().stop_ticker(element);
        cx.owner_mut().start_ticker(element);
    };
    let on_end_details = move |cx: &mut EventCx<'_>, _: &molt_gestures::DragEndDetails| on_end(cx);
    let mut detector = GestureDetector::new()
        .behavior(HitTestBehavior::Opaque)
        .on_tap_up(on_tap_up)
        .child(track);
    detector = match axis {
        Axis::Vertical => detector
            .on_vertical_drag_start(on_start)
            .on_vertical_drag_update(on_update)
            .on_vertical_drag_end(on_end_details)
            .on_vertical_drag_cancel(on_end),
        Axis::Horizontal => detector
            .on_horizontal_drag_start(on_start)
            .on_horizontal_drag_update(on_update)
            .on_horizontal_drag_end(on_end_details)
            .on_horizontal_drag_cancel(on_end),
    };
    detector.into_widget()
}
