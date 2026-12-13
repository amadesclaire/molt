//! Scroll physics, ported from Flutter's `scroll_physics.dart`, plus
//! `PageScrollPhysics` (`page_view.dart`) and `FixedExtentScrollPhysics`
//! (`list_wheel_scroll_view.dart`).
//!
//! Physics form a chain. Every method of [`ScrollPhysics`] has a default that
//! asks the [`parent`](ScrollPhysics::parent) and falls back to Flutter's base
//! `ScrollPhysics` behaviour when there is none. A type overrides the methods
//! it changes and calls the parent where Flutter calls `super`.

use std::fmt;

use molt_animation::{
    FrictionSimulation, ScrollSpringSimulation, Simulation, SpringDescription, SpringSimulation, Tolerance,
};

use crate::metrics::{FixedScrollMetrics, ScrollMetrics};
use crate::page::page_from_pixels;
use crate::page::pixels_from_page;
use crate::simulation::{BouncingScrollSimulation, ClampingScrollSimulation};
use crate::util::{clamp_double, sign};

/// Flutter's `kTouchSlop`, in logical pixels.
pub const TOUCH_SLOP: f64 = 18.0;
/// Flutter's `kMinFlingVelocity`, in logical pixels per second.
pub const MIN_FLING_VELOCITY: f64 = 50.0;
/// Flutter's `kMaxFlingVelocity`, in logical pixels per second.
pub const MAX_FLING_VELOCITY: f64 = 8000.0;

/// The spring physics use when nothing overrides it: mass 0.5, stiffness
/// 100, damping ratio 1.1. Flutter's `ScrollPhysics._kDefaultSpring`.
pub fn default_scroll_spring() -> SpringDescription {
    SpringDescription::with_damping_ratio(0.5, 100.0, 1.1)
}

/// The tolerance physics use when nothing overrides it: a velocity of one
/// physical pixel per 50 ms and a distance of one physical pixel.
/// Flutter's base `ScrollPhysics.toleranceFor`.
///
/// A device pixel ratio that is not a positive finite number counts as 1.
pub fn default_scroll_tolerance(device_pixel_ratio: f64) -> Tolerance {
    let dpr = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0.0 {
        device_pixel_ratio
    } else {
        1.0
    };
    Tolerance {
        distance: 1.0 / dpr,
        time: Tolerance::DEFAULT.time,
        velocity: 1.0 / (0.050 * dpr),
    }
}

/// How a scrollable responds to input and settles. Flutter's `ScrollPhysics`.
///
/// Offsets passed to [`apply_physics_to_user_offset`](Self::apply_physics_to_user_offset)
/// are drag deltas in scroll terms: positive moves content toward the start
/// (pixels decrease). Velocities are in pixels per second, positive when
/// pixels increase.
pub trait ScrollPhysics: fmt::Debug {
    /// The next physics in the chain.
    fn parent(&self) -> Option<&dyn ScrollPhysics>;

    /// A copy of this physics with `parent` as its parent.
    fn rebuild_with_parent(&self, parent: Option<Box<dyn ScrollPhysics>>) -> Box<dyn ScrollPhysics>;

    /// A deep copy.
    fn clone_box(&self) -> Box<dyn ScrollPhysics> {
        self.rebuild_with_parent(self.parent().map(ScrollPhysics::clone_box))
    }

    /// This chain with `ancestor` appended at the end. Flutter's `applyTo`.
    fn apply_to(&self, ancestor: Option<&dyn ScrollPhysics>) -> Box<dyn ScrollPhysics> {
        let parent = match self.parent() {
            Some(parent) => Some(parent.apply_to(ancestor)),
            None => ancestor.map(ScrollPhysics::clone_box),
        };
        self.rebuild_with_parent(parent)
    }

    /// How much of a drag delta actually moves the content.
    fn apply_physics_to_user_offset(&self, position: &FixedScrollMetrics, offset: f64) -> f64 {
        self.parent()
            .map_or(offset, |p| p.apply_physics_to_user_offset(position, offset))
    }

    /// Whether the user may drag. With no parent, only when there is
    /// something to scroll or the position is not at zero.
    fn should_accept_user_offset(&self, position: &FixedScrollMetrics) -> bool {
        if !self.allow_user_scrolling() {
            return false;
        }
        match self.parent() {
            None => position.pixels != 0.0 || position.min_scroll_extent != position.max_scroll_extent,
            Some(p) => p.should_accept_user_offset(position),
        }
    }

    /// Whether a scrollable moving at `velocity` should defer loading heavy
    /// content. With no parent: faster than the screen's longest side, in
    /// physical pixels, per second.
    fn recommend_deferred_loading(
        &self,
        velocity: f64,
        position: &FixedScrollMetrics,
        max_physical_pixels: f64,
    ) -> bool {
        match self.parent() {
            None => velocity.abs() > max_physical_pixels,
            Some(p) => p.recommend_deferred_loading(velocity, position, max_physical_pixels),
        }
    }

    /// The overscroll of a move to `value`: the part of the move that is
    /// refused. Zero accepts the whole move.
    fn apply_boundary_conditions(&self, position: &FixedScrollMetrics, value: f64) -> f64 {
        self.parent()
            .map_or(0.0, |p| p.apply_boundary_conditions(position, value))
    }

    /// The pixels to use after the content or viewport changed size.
    fn adjust_position_for_new_dimensions(
        &self,
        old_position: &FixedScrollMetrics,
        new_position: &FixedScrollMetrics,
        is_scrolling: bool,
        velocity: f64,
    ) -> f64 {
        self.parent().map_or(new_position.pixels, |p| {
            p.adjust_position_for_new_dimensions(old_position, new_position, is_scrolling, velocity)
        })
    }

    /// The motion after the user lets go at `velocity`, or `None` to stay put.
    fn create_ballistic_simulation(
        &self,
        position: &FixedScrollMetrics,
        velocity: f64,
    ) -> Option<Box<dyn Simulation>> {
        self.parent()
            .and_then(|p| p.create_ballistic_simulation(position, velocity))
    }

    /// The spring used to settle.
    fn spring(&self) -> SpringDescription {
        self.parent()
            .map_or_else(default_scroll_spring, ScrollPhysics::spring)
    }

    /// When a settling motion counts as stopped.
    fn tolerance_for(&self, metrics: &FixedScrollMetrics) -> Tolerance {
        self.parent().map_or_else(
            || default_scroll_tolerance(metrics.device_pixel_ratio),
            |p| p.tolerance_for(metrics),
        )
    }

    /// Shortest drag that can be a fling.
    fn min_fling_distance(&self) -> f64 {
        self.parent()
            .map_or(TOUCH_SLOP, ScrollPhysics::min_fling_distance)
    }

    /// Slowest release that counts as a fling.
    fn min_fling_velocity(&self) -> f64 {
        self.parent()
            .map_or(MIN_FLING_VELOCITY, ScrollPhysics::min_fling_velocity)
    }

    /// Fastest fling; faster releases are clamped to this.
    fn max_fling_velocity(&self) -> f64 {
        self.parent()
            .map_or(MAX_FLING_VELOCITY, ScrollPhysics::max_fling_velocity)
    }

    /// Velocity a new drag inherits from the ballistic motion it interrupted.
    fn carried_momentum(&self, existing_velocity: f64) -> f64 {
        self.parent()
            .map_or(0.0, |p| p.carried_momentum(existing_velocity))
    }

    /// Distance a drag must move after pausing before it scrolls again.
    fn drag_start_distance_motion_threshold(&self) -> Option<f64> {
        self.parent()
            .and_then(ScrollPhysics::drag_start_distance_motion_threshold)
    }

    /// Whether focus traversal and similar may scroll. Not inherited.
    fn allow_implicit_scrolling(&self) -> bool {
        true
    }

    /// Whether the user may scroll at all. Not inherited, as in Flutter;
    /// [`should_accept_user_offset`](Self::should_accept_user_offset) checks
    /// every link of the chain.
    fn allow_user_scrolling(&self) -> bool {
        true
    }
}

impl Clone for Box<dyn ScrollPhysics> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

macro_rules! physics_common {
    () => {
        fn parent(&self) -> Option<&dyn ScrollPhysics> {
            self.parent.as_deref()
        }

        fn rebuild_with_parent(&self, parent: Option<Box<dyn ScrollPhysics>>) -> Box<dyn ScrollPhysics> {
            let mut copy = self.clone();
            copy.parent = parent;
            Box::new(copy)
        }
    };
}

macro_rules! parent_builder {
    ($ty:ident) => {
        impl $ty {
            /// Sets the parent physics.
            pub fn with_parent<P: ScrollPhysics + 'static>(mut self, parent: P) -> Self {
                self.parent = Some(Box::new(parent));
                self
            }

            /// Sets the parent physics from a box.
            pub fn with_boxed_parent(mut self, parent: Box<dyn ScrollPhysics>) -> Self {
                self.parent = Some(parent);
                self
            }
        }
    };
}

/// Flutter's base `ScrollPhysics`: every method defers to the parent.
#[derive(Clone, Debug, Default)]
pub struct BaseScrollPhysics {
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl BaseScrollPhysics {
    /// Physics with no parent.
    pub fn new() -> Self {
        Self::default()
    }
}

parent_builder!(BaseScrollPhysics);

impl ScrollPhysics for BaseScrollPhysics {
    physics_common!();
}

/// Keeps the visible content in place when the content changes size, and
/// clamps the position into the new range when it was in range before.
/// Flutter's `RangeMaintainingScrollPhysics`.
#[derive(Clone, Debug, Default)]
pub struct RangeMaintainingScrollPhysics {
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl RangeMaintainingScrollPhysics {
    /// Physics with no parent.
    pub fn new() -> Self {
        Self::default()
    }
}

parent_builder!(RangeMaintainingScrollPhysics);

impl ScrollPhysics for RangeMaintainingScrollPhysics {
    physics_common!();

    fn adjust_position_for_new_dimensions(
        &self,
        old: &FixedScrollMetrics,
        new: &FixedScrollMetrics,
        is_scrolling: bool,
        velocity: f64,
    ) -> f64 {
        let mut maintain_overscroll = true;
        let mut enforce_boundary = true;
        if velocity != 0.0 {
            // Don't adjust an animating position: the jumping would distract.
            maintain_overscroll = false;
            enforce_boundary = false;
        }
        if old.min_scroll_extent == new.min_scroll_extent && old.max_scroll_extent == new.max_scroll_extent {
            // Nothing changed size, so there is no overscroll to keep.
            maintain_overscroll = false;
        }
        if old.pixels != new.pixels {
            // The position was changed on purpose while resizing.
            maintain_overscroll = false;
            if old.min_scroll_extent.is_finite()
                && old.max_scroll_extent.is_finite()
                && new.min_scroll_extent.is_finite()
                && new.max_scroll_extent.is_finite()
            {
                enforce_boundary = false;
            }
        }
        if old.pixels < old.min_scroll_extent || old.pixels > old.max_scroll_extent {
            // It was already out of range: don't snap it into range.
            enforce_boundary = false;
        }
        if maintain_overscroll {
            if old.pixels < old.min_scroll_extent && new.min_scroll_extent > old.min_scroll_extent {
                let old_delta = old.min_scroll_extent - old.pixels;
                return new.min_scroll_extent - old_delta;
            }
            if old.pixels > old.max_scroll_extent && new.max_scroll_extent < old.max_scroll_extent {
                let old_delta = old.pixels - old.max_scroll_extent;
                return new.max_scroll_extent + old_delta;
            }
        }
        let mut result = self.parent.as_deref().map_or(new.pixels, |p| {
            p.adjust_position_for_new_dimensions(old, new, is_scrolling, velocity)
        });
        if enforce_boundary {
            result = clamp_double(result, new.min_scroll_extent, new.max_scroll_extent);
        }
        result
    }
}

/// Deceleration profiles of [`BouncingScrollPhysics`]. Flutter's
/// `ScrollDecelerationRate`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollDecelerationRate {
    /// The iOS profile.
    #[default]
    Normal,
    /// A quicker stop, used on macOS.
    Fast,
}

/// Lets the content go past the edges and springs it back. iOS behaviour.
/// Flutter's `BouncingScrollPhysics`.
#[derive(Clone, Debug, Default)]
pub struct BouncingScrollPhysics {
    /// The deceleration profile.
    pub deceleration_rate: ScrollDecelerationRate,
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl BouncingScrollPhysics {
    /// Normal deceleration, no parent.
    pub fn new() -> Self {
        Self::default()
    }

    /// The given deceleration profile, no parent.
    pub fn with_deceleration_rate(deceleration_rate: ScrollDecelerationRate) -> Self {
        Self {
            deceleration_rate,
            parent: None,
        }
    }

    /// The spring used to settle a position released, at rest, while out of
    /// range: overdamped with a 0.07 s half life. Flutter's `rubberBandSpring`.
    pub fn rubber_band_spring() -> SpringDescription {
        let lambda = 2.0_f64.ln() / 0.07;
        SpringDescription::new(1.0, 1e5 * lambda * lambda, (1e5 + 1.0) * lambda)
    }

    /// The share of a drag that moves the content when `overscroll_fraction`
    /// of the viewport is already overscrolled: `0.52 * (1 - f)^2`, or `0.26`
    /// for the fast rate.
    pub fn friction_factor(&self, overscroll_fraction: f64) -> f64 {
        let k = match self.deceleration_rate {
            ScrollDecelerationRate::Fast => 0.26,
            ScrollDecelerationRate::Normal => 0.52,
        };
        (1.0 - overscroll_fraction).powi(2) * k
    }

    fn apply_friction(extent_outside: f64, abs_delta: f64, gamma: f64) -> f64 {
        let mut abs_delta = abs_delta;
        let mut total = 0.0;
        if extent_outside > 0.0 {
            let delta_to_limit = extent_outside / gamma;
            if abs_delta < delta_to_limit {
                return abs_delta * gamma;
            }
            total += extent_outside;
            abs_delta -= delta_to_limit;
        }
        total + abs_delta
    }
}

parent_builder!(BouncingScrollPhysics);

impl ScrollPhysics for BouncingScrollPhysics {
    physics_common!();

    fn apply_physics_to_user_offset(&self, position: &FixedScrollMetrics, offset: f64) -> f64 {
        if !position.out_of_range() || offset == 0.0 {
            return offset;
        }
        let past_start = (position.min_scroll_extent - position.pixels).max(0.0);
        let past_end = (position.pixels - position.max_scroll_extent).max(0.0);
        let past = past_start.max(past_end);
        let easing = (past_start > 0.0 && offset < 0.0) || (past_end > 0.0 && offset > 0.0);
        let friction = if easing {
            // Less resistance when easing the overscroll than when stretching it.
            self.friction_factor((past - offset.abs()) / position.viewport_dimension)
        } else {
            self.friction_factor(past / position.viewport_dimension)
        };
        let direction = sign(offset);
        if easing && self.deceleration_rate == ScrollDecelerationRate::Fast {
            return direction * offset.abs();
        }
        direction * Self::apply_friction(past, offset.abs(), friction)
    }

    fn apply_boundary_conditions(&self, _position: &FixedScrollMetrics, _value: f64) -> f64 {
        0.0
    }

    fn create_ballistic_simulation(
        &self,
        position: &FixedScrollMetrics,
        velocity: f64,
    ) -> Option<Box<dyn Simulation>> {
        let tolerance = self.tolerance_for(position);
        let is_stationary = velocity.abs() < tolerance.velocity;
        let is_rubber_band = is_stationary && position.out_of_range();
        if !is_stationary || position.out_of_range() {
            let spring = if is_rubber_band {
                Self::rubber_band_spring()
            } else {
                self.spring()
            };
            let constant_deceleration = match self.deceleration_rate {
                ScrollDecelerationRate::Fast => 1400.0,
                ScrollDecelerationRate::Normal => 0.0,
            };
            return Some(Box::new(BouncingScrollSimulation::new(
                position.pixels,
                velocity,
                position.min_scroll_extent,
                position.max_scroll_extent,
                spring,
                constant_deceleration,
                tolerance,
            )));
        }
        None
    }

    fn min_fling_velocity(&self) -> f64 {
        MIN_FLING_VELOCITY * 2.0
    }

    fn carried_momentum(&self, existing_velocity: f64) -> f64 {
        sign(existing_velocity) * (0.000_816 * existing_velocity.abs().powf(1.967)).min(40000.0)
    }

    fn drag_start_distance_motion_threshold(&self) -> Option<f64> {
        Some(3.5)
    }

    fn max_fling_velocity(&self) -> f64 {
        match self.deceleration_rate {
            ScrollDecelerationRate::Fast => MAX_FLING_VELOCITY * 8.0,
            ScrollDecelerationRate::Normal => self
                .parent
                .as_deref()
                .map_or(MAX_FLING_VELOCITY, ScrollPhysics::max_fling_velocity),
        }
    }

    fn spring(&self) -> SpringDescription {
        match self.deceleration_rate {
            ScrollDecelerationRate::Fast => SpringDescription::with_damping_ratio(0.3, 75.0, 1.3),
            ScrollDecelerationRate::Normal => self
                .parent
                .as_deref()
                .map_or_else(default_scroll_spring, ScrollPhysics::spring),
        }
    }
}

/// Stops hard at the edges. Android behaviour. Flutter's
/// `ClampingScrollPhysics`.
#[derive(Clone, Debug, Default)]
pub struct ClampingScrollPhysics {
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl ClampingScrollPhysics {
    /// Physics with no parent.
    pub fn new() -> Self {
        Self::default()
    }
}

parent_builder!(ClampingScrollPhysics);

impl ScrollPhysics for ClampingScrollPhysics {
    physics_common!();

    fn apply_boundary_conditions(&self, position: &FixedScrollMetrics, value: f64) -> f64 {
        let pixels = position.pixels;
        let min = position.min_scroll_extent;
        let max = position.max_scroll_extent;
        if value < pixels && pixels <= min {
            // Underscroll.
            return value - pixels;
        }
        if max <= pixels && pixels < value {
            // Overscroll.
            return value - pixels;
        }
        if value < min && min < pixels {
            // Hit the top edge.
            return value - min;
        }
        if pixels < max && max < value {
            // Hit the bottom edge.
            return value - max;
        }
        0.0
    }

    fn create_ballistic_simulation(
        &self,
        position: &FixedScrollMetrics,
        velocity: f64,
    ) -> Option<Box<dyn Simulation>> {
        let tolerance = self.tolerance_for(position);
        if position.out_of_range() {
            let end = if position.pixels > position.max_scroll_extent {
                position.max_scroll_extent
            } else {
                position.min_scroll_extent
            };
            // `min(0, velocity)` is Flutter's: a release past either edge never
            // carries a positive velocity into the spring.
            return Some(Box::new(
                ScrollSpringSimulation::new(self.spring(), position.pixels, end, velocity.min(0.0))
                    .with_tolerance(tolerance),
            ));
        }
        if velocity.abs() < tolerance.velocity {
            return None;
        }
        if velocity > 0.0 && position.pixels >= position.max_scroll_extent {
            return None;
        }
        if velocity < 0.0 && position.pixels <= position.min_scroll_extent {
            return None;
        }
        Some(Box::new(
            ClampingScrollSimulation::new(position.pixels, velocity).with_tolerance(tolerance),
        ))
    }
}

/// Accepts user scrolling even when the content fits. Flutter's
/// `AlwaysScrollableScrollPhysics`.
#[derive(Clone, Debug, Default)]
pub struct AlwaysScrollableScrollPhysics {
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl AlwaysScrollableScrollPhysics {
    /// Physics with no parent.
    pub fn new() -> Self {
        Self::default()
    }
}

parent_builder!(AlwaysScrollableScrollPhysics);

impl ScrollPhysics for AlwaysScrollableScrollPhysics {
    physics_common!();

    fn should_accept_user_offset(&self, _position: &FixedScrollMetrics) -> bool {
        true
    }
}

/// Refuses all user scrolling. Programmatic scrolling still works. Flutter's
/// `NeverScrollableScrollPhysics`.
#[derive(Clone, Debug, Default)]
pub struct NeverScrollableScrollPhysics {
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl NeverScrollableScrollPhysics {
    /// Physics with no parent.
    pub fn new() -> Self {
        Self::default()
    }
}

parent_builder!(NeverScrollableScrollPhysics);

impl ScrollPhysics for NeverScrollableScrollPhysics {
    physics_common!();

    fn allow_user_scrolling(&self) -> bool {
        false
    }

    fn allow_implicit_scrolling(&self) -> bool {
        false
    }
}

/// Settles on page boundaries. Flutter's `PageScrollPhysics`.
///
/// Flutter reads the viewport fraction from the `PageView`'s position. Here it
/// is a field, 1.0 by default.
#[derive(Clone, Debug)]
pub struct PageScrollPhysics {
    viewport_fraction: f64,
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl Default for PageScrollPhysics {
    fn default() -> Self {
        Self {
            viewport_fraction: 1.0,
            parent: None,
        }
    }
}

impl PageScrollPhysics {
    /// One page per viewport, no parent.
    pub fn new() -> Self {
        Self::default()
    }

    /// Pages that are `viewport_fraction` of the viewport long. Values that
    /// are not positive and finite mean 1.
    pub fn with_viewport_fraction(mut self, viewport_fraction: f64) -> Self {
        self.viewport_fraction = if viewport_fraction.is_finite() && viewport_fraction > 0.0 {
            viewport_fraction
        } else {
            1.0
        };
        self
    }

    /// The viewport fraction.
    pub const fn viewport_fraction(&self) -> f64 {
        self.viewport_fraction
    }

    fn page(&self, position: &FixedScrollMetrics) -> f64 {
        page_from_pixels(
            clamp_double(
                position.pixels,
                position.min_scroll_extent,
                position.max_scroll_extent,
            ),
            position.viewport_dimension,
            self.viewport_fraction,
        )
    }

    fn target_pixels(&self, position: &FixedScrollMetrics, tolerance: Tolerance, velocity: f64) -> f64 {
        let mut page = self.page(position);
        if velocity < -tolerance.velocity {
            page -= 0.5;
        } else if velocity > tolerance.velocity {
            page += 0.5;
        }
        pixels_from_page(page.round(), position.viewport_dimension, self.viewport_fraction)
    }
}

parent_builder!(PageScrollPhysics);

impl ScrollPhysics for PageScrollPhysics {
    physics_common!();

    fn create_ballistic_simulation(
        &self,
        position: &FixedScrollMetrics,
        velocity: f64,
    ) -> Option<Box<dyn Simulation>> {
        // Out of range and not heading back: let the parent bring it back.
        if (velocity <= 0.0 && position.pixels <= position.min_scroll_extent)
            || (velocity >= 0.0 && position.pixels >= position.max_scroll_extent)
        {
            return self
                .parent
                .as_deref()
                .and_then(|p| p.create_ballistic_simulation(position, velocity));
        }
        let tolerance = self.tolerance_for(position);
        let target = self.target_pixels(position, tolerance, velocity);
        if target != position.pixels {
            return Some(Box::new(
                ScrollSpringSimulation::new(self.spring(), position.pixels, target, velocity)
                    .with_tolerance(tolerance),
            ));
        }
        None
    }

    fn allow_implicit_scrolling(&self) -> bool {
        false
    }
}

/// Settles on item boundaries of a fixed item extent. Flutter's
/// `FixedExtentScrollPhysics`, which reads the extent from a
/// `FixedExtentScrollController`; here it is a field.
#[derive(Clone, Debug)]
pub struct FixedExtentScrollPhysics {
    item_extent: f64,
    parent: Option<Box<dyn ScrollPhysics>>,
}

impl FixedExtentScrollPhysics {
    /// Items `item_extent` long, no parent. An extent that is not positive
    /// and finite disables snapping (the parent decides).
    pub fn new(item_extent: f64) -> Self {
        Self {
            item_extent,
            parent: None,
        }
    }

    /// The item extent.
    pub const fn item_extent(&self) -> f64 {
        self.item_extent
    }

    /// The index of the item at `offset`, clamped into the scroll range.
    pub fn item_from_offset(&self, offset: f64, min_scroll_extent: f64, max_scroll_extent: f64) -> f64 {
        (clamp_double(offset, min_scroll_extent, max_scroll_extent) / self.item_extent).round()
    }
}

parent_builder!(FixedExtentScrollPhysics);

impl ScrollPhysics for FixedExtentScrollPhysics {
    physics_common!();

    fn create_ballistic_simulation(
        &self,
        position: &FixedScrollMetrics,
        velocity: f64,
    ) -> Option<Box<dyn Simulation>> {
        let parent_sim = |v: f64| {
            self.parent
                .as_deref()
                .and_then(|p| p.create_ballistic_simulation(position, v))
        };
        if !(self.item_extent.is_finite() && self.item_extent > 0.0) {
            return parent_sim(velocity);
        }
        // Scenario 1: out of range and not heading back.
        if (velocity <= 0.0 && position.pixels <= position.min_scroll_extent)
            || (velocity >= 0.0 && position.pixels >= position.max_scroll_extent)
        {
            return parent_sim(velocity);
        }
        let test = parent_sim(velocity);
        let natural_end = test.as_ref().map(|s| s.x(f64::INFINITY));
        // Scenario 2: the fling would end at an edge anyway.
        if let Some(end) = natural_end
            && (end == position.min_scroll_extent || end == position.max_scroll_extent)
        {
            return test;
        }
        let min = position.min_scroll_extent;
        let max = position.max_scroll_extent;
        let settling_index = self.item_from_offset(natural_end.unwrap_or(position.pixels), min, max);
        let settling_pixels = settling_index * self.item_extent;
        let tolerance = self.tolerance_for(position);
        // Scenario 3: already there and at rest.
        if velocity.abs() < tolerance.velocity
            && (settling_pixels - position.pixels).abs() < tolerance.distance
        {
            return None;
        }
        // Scenario 4: too slow to leave the current item: spring back to it.
        if settling_index == self.item_from_offset(position.pixels, min, max) {
            return Some(Box::new(
                SpringSimulation::new(self.spring(), position.pixels, settling_pixels, velocity)
                    .with_tolerance(tolerance),
            ));
        }
        // Scenario 5: friction tuned to land exactly on the item.
        Some(Box::new(FrictionSimulation::through(
            position.pixels,
            settling_pixels,
            velocity,
            tolerance.velocity * sign(velocity),
        )))
    }
}

/// The physics Flutter's `ScrollBehavior` picks: bouncing on iOS and macOS,
/// clamping elsewhere, both over [`RangeMaintainingScrollPhysics`].
pub fn platform_default_physics(bouncing: bool) -> Box<dyn ScrollPhysics> {
    if bouncing {
        Box::new(BouncingScrollPhysics::new().with_parent(RangeMaintainingScrollPhysics::new()))
    } else {
        Box::new(ClampingScrollPhysics::new().with_parent(RangeMaintainingScrollPhysics::new()))
    }
}
