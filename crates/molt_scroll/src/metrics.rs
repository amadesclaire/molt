//! Scroll metrics, ported from Flutter's `scroll_metrics.dart`.

use molt_core::Axis;

use crate::util::clamp_double;

/// The direction in which scroll offsets increase. Flutter's `AxisDirection`.
///
/// `molt_core` has no `AxisDirection` yet, so it lives here for now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AxisDirection {
    /// Offsets increase toward the top.
    Up,
    /// Offsets increase toward the right.
    Right,
    /// Offsets increase toward the bottom. The usual vertical list.
    #[default]
    Down,
    /// Offsets increase toward the left.
    Left,
}

impl AxisDirection {
    /// The axis this direction lies on. Flutter's `axisDirectionToAxis`.
    pub const fn axis(self) -> Axis {
        match self {
            Self::Up | Self::Down => Axis::Vertical,
            Self::Left | Self::Right => Axis::Horizontal,
        }
    }

    /// Whether offsets grow against the reading direction of the axis (up or
    /// left). Flutter's `axisDirectionIsReversed`.
    pub const fn is_reversed(self) -> bool {
        matches!(self, Self::Up | Self::Left)
    }

    /// The opposite direction. Flutter's `flipAxisDirection`.
    pub const fn flip(self) -> Self {
        match self {
            Self::Up => Self::Down,
            Self::Right => Self::Left,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
        }
    }
}

/// A description of a scroll position: the range, the offset and the
/// viewport. Flutter's `ScrollMetrics` mixin.
///
/// Implementors supply the six getters; the derived quantities are provided.
pub trait ScrollMetrics {
    /// The smallest in-range value of [`pixels`](Self::pixels).
    fn min_scroll_extent(&self) -> f64;
    /// The largest in-range value of [`pixels`](Self::pixels). May be infinite.
    fn max_scroll_extent(&self) -> f64;
    /// The scroll offset in logical pixels.
    fn pixels(&self) -> f64;
    /// The extent of the viewport along the scroll axis.
    fn viewport_dimension(&self) -> f64;
    /// The direction in which [`pixels`](Self::pixels) increases.
    fn axis_direction(&self) -> AxisDirection;
    /// Physical pixels per logical pixel of the view the scrollable is in.
    fn device_pixel_ratio(&self) -> f64;

    /// The scroll axis.
    fn axis(&self) -> Axis {
        self.axis_direction().axis()
    }

    /// Whether `pixels` lies outside `min_scroll_extent..=max_scroll_extent`.
    fn out_of_range(&self) -> bool {
        self.pixels() < self.min_scroll_extent() || self.pixels() > self.max_scroll_extent()
    }

    /// Whether `pixels` is exactly at one of the extents.
    fn at_edge(&self) -> bool {
        self.pixels() == self.min_scroll_extent() || self.pixels() == self.max_scroll_extent()
    }

    /// Content above (before) the viewport, in logical pixels.
    fn extent_before(&self) -> f64 {
        (self.pixels() - self.min_scroll_extent()).max(0.0)
    }

    /// Content visible in the viewport: the viewport minus any overscroll.
    fn extent_inside(&self) -> f64 {
        let viewport = self.viewport_dimension();
        viewport
            - clamp_double(self.min_scroll_extent() - self.pixels(), 0.0, viewport)
            - clamp_double(self.pixels() - self.max_scroll_extent(), 0.0, viewport)
    }

    /// Content below (after) the viewport, in logical pixels.
    fn extent_after(&self) -> f64 {
        (self.max_scroll_extent() - self.pixels()).max(0.0)
    }

    /// The whole content extent: the scroll range plus the viewport.
    fn extent_total(&self) -> f64 {
        self.max_scroll_extent() - self.min_scroll_extent() + self.viewport_dimension()
    }

    /// A plain copy of these metrics.
    fn to_fixed(&self) -> FixedScrollMetrics {
        FixedScrollMetrics {
            min_scroll_extent: self.min_scroll_extent(),
            max_scroll_extent: self.max_scroll_extent(),
            pixels: self.pixels(),
            viewport_dimension: self.viewport_dimension(),
            axis_direction: self.axis_direction(),
            device_pixel_ratio: self.device_pixel_ratio(),
        }
    }
}

/// An immutable snapshot of [`ScrollMetrics`]. Flutter's `FixedScrollMetrics`.
///
/// Physics and notifications work on this type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedScrollMetrics {
    /// See [`ScrollMetrics::min_scroll_extent`].
    pub min_scroll_extent: f64,
    /// See [`ScrollMetrics::max_scroll_extent`].
    pub max_scroll_extent: f64,
    /// See [`ScrollMetrics::pixels`].
    pub pixels: f64,
    /// See [`ScrollMetrics::viewport_dimension`].
    pub viewport_dimension: f64,
    /// See [`ScrollMetrics::axis_direction`].
    pub axis_direction: AxisDirection,
    /// See [`ScrollMetrics::device_pixel_ratio`].
    pub device_pixel_ratio: f64,
}

impl FixedScrollMetrics {
    /// Metrics for a vertical (`AxisDirection::Down`) scrollable at device
    /// pixel ratio 1.
    pub const fn new(
        min_scroll_extent: f64,
        max_scroll_extent: f64,
        pixels: f64,
        viewport_dimension: f64,
    ) -> Self {
        Self {
            min_scroll_extent,
            max_scroll_extent,
            pixels,
            viewport_dimension,
            axis_direction: AxisDirection::Down,
            device_pixel_ratio: 1.0,
        }
    }

    /// A copy with other pixels.
    pub const fn with_pixels(mut self, pixels: f64) -> Self {
        self.pixels = pixels;
        self
    }

    /// A copy with another scroll range.
    pub const fn with_extents(mut self, min_scroll_extent: f64, max_scroll_extent: f64) -> Self {
        self.min_scroll_extent = min_scroll_extent;
        self.max_scroll_extent = max_scroll_extent;
        self
    }

    /// A copy with another viewport dimension.
    pub const fn with_viewport_dimension(mut self, viewport_dimension: f64) -> Self {
        self.viewport_dimension = viewport_dimension;
        self
    }

    /// A copy with another axis direction.
    pub const fn with_axis_direction(mut self, axis_direction: AxisDirection) -> Self {
        self.axis_direction = axis_direction;
        self
    }

    /// A copy with another device pixel ratio.
    pub const fn with_device_pixel_ratio(mut self, device_pixel_ratio: f64) -> Self {
        self.device_pixel_ratio = device_pixel_ratio;
        self
    }
}

impl ScrollMetrics for FixedScrollMetrics {
    fn min_scroll_extent(&self) -> f64 {
        self.min_scroll_extent
    }

    fn max_scroll_extent(&self) -> f64 {
        self.max_scroll_extent
    }

    fn pixels(&self) -> f64 {
        self.pixels
    }

    fn viewport_dimension(&self) -> f64 {
        self.viewport_dimension
    }

    fn axis_direction(&self) -> AxisDirection {
        self.axis_direction
    }

    fn device_pixel_ratio(&self) -> f64 {
        self.device_pixel_ratio
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extents_in_range() {
        let m = FixedScrollMetrics::new(0.0, 1000.0, 300.0, 500.0);
        assert_eq!(m.extent_before(), 300.0);
        assert_eq!(m.extent_inside(), 500.0);
        assert_eq!(m.extent_after(), 700.0);
        assert_eq!(m.extent_total(), 1500.0);
        assert!(!m.out_of_range());
        assert!(!m.at_edge());
        assert_eq!(m.axis(), Axis::Vertical);
    }

    #[test]
    fn extents_overscrolled() {
        // 120 past the start: only 380 of the 500 viewport shows content.
        let m = FixedScrollMetrics::new(0.0, 1000.0, -120.0, 500.0);
        assert_eq!(m.extent_before(), 0.0);
        assert_eq!(m.extent_inside(), 380.0);
        assert_eq!(m.extent_after(), 1120.0);
        assert!(m.out_of_range());
        // Past the end by more than a viewport: nothing inside.
        let m = m.with_pixels(1700.0);
        assert_eq!(m.extent_inside(), 0.0);
        assert_eq!(m.extent_after(), 0.0);
        assert_eq!(m.extent_before(), 1700.0);
        let m = m.with_pixels(1000.0);
        assert!(m.at_edge());
        assert!(!m.out_of_range());
    }

    #[test]
    fn axis_direction_helpers() {
        assert!(AxisDirection::Up.is_reversed());
        assert!(AxisDirection::Left.is_reversed());
        assert!(!AxisDirection::Down.is_reversed());
        assert!(!AxisDirection::Right.is_reversed());
        assert_eq!(AxisDirection::Left.axis(), Axis::Horizontal);
        assert_eq!(AxisDirection::Up.flip(), AxisDirection::Down);
        assert_eq!(AxisDirection::Right.flip(), AxisDirection::Left);
        let m = FixedScrollMetrics::new(0.0, 1.0, 0.0, 1.0)
            .with_axis_direction(AxisDirection::Left)
            .with_device_pixel_ratio(2.0)
            .with_extents(-1.0, 2.0)
            .with_viewport_dimension(3.0);
        assert_eq!(m.to_fixed(), m);
        assert_eq!(m.axis(), Axis::Horizontal);
        assert_eq!(m.extent_total(), 6.0);
    }
}
