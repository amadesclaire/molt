//! Scrollbar geometry, ported from the arithmetic in Flutter's
//! `ScrollbarPainter` (`widgets/scrollbar.dart`): the thumb length and
//! position along the main axis. Painting, hit testing and fading are not
//! here.

use crate::metrics::{FixedScrollMetrics, ScrollMetrics};
use crate::util::{PRECISION_ERROR_TOLERANCE, clamp_double};

/// Flutter's `_kMinThumbExtent`.
pub const MIN_THUMB_EXTENT: f64 = 18.0;

/// Main-axis settings of a scrollbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarConfig {
    /// Gap between the track ends and the thumb's travel. Flutter's
    /// `mainAxisMargin`.
    pub main_axis_margin: f64,
    /// Padding before the track along the main axis (top for a vertical bar,
    /// left for a horizontal one).
    pub padding_leading: f64,
    /// Padding after the track along the main axis.
    pub padding_trailing: f64,
    /// Smallest thumb while scrolling normally. Flutter's `minLength`.
    pub min_length: f64,
    /// Smallest thumb while overscrolling, at most `min_length`. Flutter's
    /// `minOverscrollLength`.
    pub min_overscroll_length: f64,
}

impl Default for ScrollbarConfig {
    fn default() -> Self {
        Self {
            main_axis_margin: 0.0,
            padding_leading: 0.0,
            padding_trailing: 0.0,
            min_length: MIN_THUMB_EXTENT,
            min_overscroll_length: MIN_THUMB_EXTENT,
        }
    }
}

impl ScrollbarConfig {
    fn sanitized(&self) -> Self {
        let nonneg = |v: f64| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        let min_length = nonneg(self.min_length);
        Self {
            main_axis_margin: nonneg(self.main_axis_margin),
            padding_leading: nonneg(self.padding_leading),
            padding_trailing: nonneg(self.padding_trailing),
            min_length,
            min_overscroll_length: nonneg(self.min_overscroll_length).min(min_length),
        }
    }

    fn total_padding(&self) -> f64 {
        self.padding_leading + self.padding_trailing
    }
}

/// Where the track and thumb go, measured along the main axis from the
/// viewport's leading edge (top or left), in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGeometry {
    /// Start of the track (the leading padding).
    pub track_offset: f64,
    /// Length of the track: the viewport minus the padding.
    pub track_extent: f64,
    /// Start of the thumb.
    pub thumb_offset: f64,
    /// Length of the thumb.
    pub thumb_extent: f64,
}

fn traversable_track_extent(metrics: &FixedScrollMetrics, config: &ScrollbarConfig) -> f64 {
    metrics.viewport_dimension - config.total_padding() - 2.0 * config.main_axis_margin
}

fn thumb_extent(metrics: &FixedScrollMetrics, config: &ScrollbarConfig) -> f64 {
    let padding = config.total_padding();
    let traversable = traversable_track_extent(metrics, config);
    let total_content = metrics.extent_total();
    let fraction_visible = clamp_double(
        (metrics.extent_inside() - padding) / (total_content - padding),
        0.0,
        1.0,
    );
    let thumb = traversable
        .min(config.min_overscroll_length)
        .max(traversable * fraction_visible);
    let fraction_overscrolled = 1.0 - metrics.extent_inside() / metrics.viewport_dimension;
    let safe_min_length = config.min_length.min(traversable);
    let reversed = metrics.axis_direction.is_reversed();
    let (before, after) = if reversed {
        (metrics.extent_after(), metrics.extent_before())
    } else {
        (metrics.extent_before(), metrics.extent_after())
    };
    let new_min_length = if before > 0.0 && after > 0.0 {
        safe_min_length
    } else {
        // Overscrolling: shrink from min_length toward nothing over the first
        // 20% of overscroll, as iOS does.
        safe_min_length * (1.0 - clamp_double(fraction_overscrolled, 0.0, 0.2) / 0.2)
    };
    clamp_double(thumb, new_min_length, traversable)
}

/// The track and thumb for `metrics`, or `None` when Flutter paints no
/// scrollbar: no scroll range, no room for the thumb, or infinite content.
pub fn scrollbar_geometry(
    metrics: &FixedScrollMetrics,
    config: &ScrollbarConfig,
) -> Option<ScrollbarGeometry> {
    let config = config.sanitized();
    let scrollable = metrics.max_scroll_extent - metrics.min_scroll_extent;
    if scrollable.is_nan() || scrollable <= PRECISION_ERROR_TOLERANCE {
        return None;
    }
    let traversable = traversable_track_extent(metrics, &config);
    if traversable.is_nan()
        || traversable <= 0.0
        || metrics.max_scroll_extent.is_infinite()
        || !metrics.pixels.is_finite()
    {
        return None;
    }
    let thumb_extent = thumb_extent(metrics, &config);
    let fraction_past = clamp_double(
        (metrics.pixels - metrics.min_scroll_extent) / scrollable,
        0.0,
        1.0,
    );
    let fraction = if metrics.axis_direction.is_reversed() {
        1.0 - fraction_past
    } else {
        fraction_past
    };
    let thumb_position = fraction * (traversable - thumb_extent);
    Some(ScrollbarGeometry {
        track_offset: config.padding_leading,
        track_extent: metrics.viewport_dimension - config.total_padding(),
        thumb_offset: thumb_position + config.padding_leading + config.main_axis_margin,
        thumb_extent,
    })
}

/// The scroll distance that moving the thumb by `thumb_offset_local` along
/// the track corresponds to. Flutter's `ScrollbarPainter.getTrackToScroll`.
///
/// Returns 0 when the thumb cannot move.
pub fn scrollbar_track_to_scroll(
    metrics: &FixedScrollMetrics,
    config: &ScrollbarConfig,
    thumb_offset_local: f64,
) -> f64 {
    let config = config.sanitized();
    let scrollable = metrics.max_scroll_extent - metrics.min_scroll_extent;
    let movable = traversable_track_extent(metrics, &config) - thumb_extent(metrics, &config);
    let result = scrollable * thumb_offset_local / movable;
    if result.is_finite() { result } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AxisDirection;

    #[test]
    fn thumb_matches_visible_fraction() {
        // Content 2000 (range 1500 + viewport 500): a quarter is visible.
        let m = FixedScrollMetrics::new(0.0, 1500.0, 0.0, 500.0);
        let g = scrollbar_geometry(&m, &ScrollbarConfig::default()).unwrap();
        assert_eq!(g.thumb_extent, 125.0);
        assert_eq!(g.thumb_offset, 0.0);
        assert_eq!(g.track_extent, 500.0);
        // Halfway: thumb at half of 500 - 125.
        let g = scrollbar_geometry(&m.with_pixels(750.0), &ScrollbarConfig::default()).unwrap();
        assert_eq!(g.thumb_offset, 187.5);
        let g = scrollbar_geometry(&m.with_pixels(1500.0), &ScrollbarConfig::default()).unwrap();
        assert_eq!(g.thumb_offset, 375.0);
    }

    #[test]
    fn reversed_axis_flips_thumb() {
        let m = FixedScrollMetrics::new(0.0, 1500.0, 0.0, 500.0).with_axis_direction(AxisDirection::Up);
        let g = scrollbar_geometry(&m, &ScrollbarConfig::default()).unwrap();
        assert_eq!(g.thumb_offset, 375.0);
    }

    #[test]
    fn padding_and_margin() {
        let config = ScrollbarConfig {
            main_axis_margin: 5.0,
            padding_leading: 20.0,
            padding_trailing: 30.0,
            ..ScrollbarConfig::default()
        };
        // Track 450, traversable 440. Visible fraction (500 - 50) / (2000 - 50).
        let m = FixedScrollMetrics::new(0.0, 1500.0, 1500.0, 500.0);
        let g = scrollbar_geometry(&m, &config).unwrap();
        let thumb = 440.0 * (450.0 / 1950.0);
        assert!((g.thumb_extent - thumb).abs() < 1e-12);
        assert_eq!(g.track_offset, 20.0);
        assert_eq!(g.track_extent, 450.0);
        assert!((g.thumb_offset - (440.0 - thumb + 25.0)).abs() < 1e-12);
    }

    #[test]
    fn minimum_length_and_overscroll_shrink() {
        // A tiny visible fraction is held at min_length 18.
        let m = FixedScrollMetrics::new(0.0, 100_000.0, 50_000.0, 500.0);
        let g = scrollbar_geometry(&m, &ScrollbarConfig::default()).unwrap();
        assert_eq!(g.thumb_extent, 18.0);
        // At the start edge (extent before 0) with 10% overscroll the minimum
        // is 18 * (1 - 0.1 / 0.2) = 9; the visible fraction is smaller, but
        // min_overscroll_length (18) wins over both as the floor of `thumb`.
        let m = m.with_pixels(-50.0);
        let g = scrollbar_geometry(&m, &ScrollbarConfig::default()).unwrap();
        assert_eq!(g.thumb_extent, 18.0);
        // With min_overscroll_length 0 the thumb shrinks to 9.
        let config = ScrollbarConfig {
            min_overscroll_length: 0.0,
            ..ScrollbarConfig::default()
        };
        let g = scrollbar_geometry(&m, &config).unwrap();
        assert!((g.thumb_extent - 9.0).abs() < 1e-12, "{}", g.thumb_extent);
        // 20% or more overscroll: no minimum, so the visible fraction rules.
        let g = scrollbar_geometry(&m.with_pixels(-200.0), &config).unwrap();
        let visible = (300.0 / 100_500.0) * 500.0;
        assert!((g.thumb_extent - visible).abs() < 1e-12, "{}", g.thumb_extent);
    }

    #[test]
    fn no_scrollbar_cases() {
        let config = ScrollbarConfig::default();
        assert!(scrollbar_geometry(&FixedScrollMetrics::new(0.0, 0.0, 0.0, 500.0), &config).is_none());
        assert!(
            scrollbar_geometry(&FixedScrollMetrics::new(0.0, f64::INFINITY, 0.0, 500.0), &config).is_none()
        );
        assert!(scrollbar_geometry(&FixedScrollMetrics::new(0.0, 100.0, 0.0, 0.0), &config).is_none());
        assert!(scrollbar_geometry(&FixedScrollMetrics::new(0.0, f64::NAN, 0.0, 500.0), &config).is_none());
        assert!(scrollbar_geometry(&FixedScrollMetrics::new(0.0, 100.0, f64::NAN, 500.0), &config).is_none());
        let bad = ScrollbarConfig {
            min_length: f64::NAN,
            main_axis_margin: -3.0,
            ..config
        };
        let g = scrollbar_geometry(&FixedScrollMetrics::new(0.0, 1500.0, 0.0, 500.0), &bad).unwrap();
        assert_eq!(g.thumb_extent, 125.0);
    }

    #[test]
    fn track_to_scroll() {
        let m = FixedScrollMetrics::new(0.0, 1500.0, 0.0, 500.0);
        // Thumb 125, movable 375: moving the thumb 375 scrolls the whole 1500.
        assert_eq!(
            scrollbar_track_to_scroll(&m, &ScrollbarConfig::default(), 375.0),
            1500.0
        );
        assert_eq!(
            scrollbar_track_to_scroll(&m, &ScrollbarConfig::default(), 75.0),
            300.0
        );
        let fits = FixedScrollMetrics::new(0.0, 0.0, 0.0, 500.0);
        assert_eq!(
            scrollbar_track_to_scroll(&fits, &ScrollbarConfig::default(), 10.0),
            0.0
        );
    }
}
