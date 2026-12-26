//! Page arithmetic, ported from `PageMetrics` and `_PagePosition` in Flutter's
//! `page_view.dart`.

use crate::metrics::{FixedScrollMetrics, ScrollMetrics};
use crate::util::{PRECISION_ERROR_TOLERANCE, clamp_double};

fn sane_fraction(viewport_fraction: f64) -> f64 {
    if viewport_fraction.is_finite() && viewport_fraction > 0.0 {
        viewport_fraction
    } else {
        1.0
    }
}

/// The offset that centers pages when `viewport_fraction` is above 1: it is
/// added to the start of the range and taken off the end.
/// Flutter's `_PagePosition._initialPageOffset`.
pub fn initial_page_offset(viewport_dimension: f64, viewport_fraction: f64) -> f64 {
    (viewport_dimension * (sane_fraction(viewport_fraction) - 1.0) / 2.0).max(0.0)
}

/// The fractional page shown at `pixels`. Values within
/// [`PRECISION_ERROR_TOLERANCE`] of a whole page snap to it.
/// Flutter's `_PagePosition.getPageFromPixels`.
///
/// A viewport that is not positive and finite (Flutter asserts) gives page 0.
pub fn page_from_pixels(pixels: f64, viewport_dimension: f64, viewport_fraction: f64) -> f64 {
    let fraction = sane_fraction(viewport_fraction);
    if !(viewport_dimension.is_finite() && viewport_dimension > 0.0) || pixels.is_nan() {
        return 0.0;
    }
    let actual = (pixels - initial_page_offset(viewport_dimension, fraction)).max(0.0)
        / (viewport_dimension * fraction);
    let round = actual.round();
    if (actual - round).abs() < PRECISION_ERROR_TOLERANCE {
        return round;
    }
    actual
}

/// The scroll offset of `page`. Flutter's `_PagePosition.getPixelsFromPage`.
pub fn pixels_from_page(page: f64, viewport_dimension: f64, viewport_fraction: f64) -> f64 {
    let fraction = sane_fraction(viewport_fraction);
    page * viewport_dimension * fraction + initial_page_offset(viewport_dimension, fraction)
}

/// The pixels that keep the same page in view after the viewport changes
/// from `old_viewport` to `new_viewport`. The part of
/// `_PagePosition.applyViewportDimension` that does arithmetic.
///
/// Flutter caches the page while the viewport is zero; the caller keeps that
/// page and passes it as `page_when_old_viewport_was_zero`.
pub fn pixels_after_viewport_resize(
    old_pixels: f64,
    old_viewport: f64,
    new_viewport: f64,
    viewport_fraction: f64,
    page_when_old_viewport_was_zero: f64,
) -> f64 {
    let page = if old_viewport == 0.0 {
        page_when_old_viewport_was_zero
    } else {
        page_from_pixels(old_pixels, old_viewport, viewport_fraction)
    };
    pixels_from_page(page, new_viewport, viewport_fraction)
}

/// Scroll metrics with the page fraction of a `PageView`. Flutter's
/// `PageMetrics`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageMetrics {
    /// The underlying metrics.
    pub metrics: FixedScrollMetrics,
    /// The share of the viewport each page fills.
    pub viewport_fraction: f64,
}

impl PageMetrics {
    /// Pairs metrics with a viewport fraction.
    pub const fn new(metrics: FixedScrollMetrics, viewport_fraction: f64) -> Self {
        Self {
            metrics,
            viewport_fraction,
        }
    }

    /// The current page, as `PageMetrics.page` computes it:
    /// `max(0, clamp(pixels)) / max(1, viewport * fraction)`.
    pub fn page(&self) -> f64 {
        let m = &self.metrics;
        let clamped = clamp_double(m.pixels, m.min_scroll_extent, m.max_scroll_extent).max(0.0);
        clamped / (m.viewport_dimension * self.viewport_fraction).max(1.0)
    }

    /// The current page as a `PageView` position reports it, which also
    /// accounts for the centering offset of fractions above 1.
    /// `_PagePosition.page`.
    pub fn position_page(&self) -> f64 {
        let m = &self.metrics;
        page_from_pixels(
            clamp_double(m.pixels, m.min_scroll_extent, m.max_scroll_extent),
            m.viewport_dimension,
            self.viewport_fraction,
        )
    }
}

impl ScrollMetrics for PageMetrics {
    fn min_scroll_extent(&self) -> f64 {
        self.metrics.min_scroll_extent
    }

    fn max_scroll_extent(&self) -> f64 {
        self.metrics.max_scroll_extent
    }

    fn pixels(&self) -> f64 {
        self.metrics.pixels
    }

    fn viewport_dimension(&self) -> f64 {
        self.metrics.viewport_dimension
    }

    fn axis_direction(&self) -> crate::AxisDirection {
        self.metrics.axis_direction
    }

    fn device_pixel_ratio(&self) -> f64 {
        self.metrics.device_pixel_ratio
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_viewport_pages() {
        assert_eq!(page_from_pixels(0.0, 400.0, 1.0), 0.0);
        assert_eq!(page_from_pixels(600.0, 400.0, 1.0), 1.5);
        assert_eq!(pixels_from_page(3.0, 400.0, 1.0), 1200.0);
        assert_eq!(initial_page_offset(400.0, 1.0), 0.0);
        // Rounding noise snaps to the whole page.
        assert_eq!(page_from_pixels(800.0 + 1e-9, 400.0, 1.0), 2.0);
        // Negative pixels count as page 0.
        assert_eq!(page_from_pixels(-50.0, 400.0, 1.0), 0.0);
    }

    #[test]
    fn fractional_pages() {
        // Each page is 0.8 * 500 = 400 long.
        assert_eq!(page_from_pixels(600.0, 500.0, 0.8), 1.5);
        assert_eq!(pixels_from_page(2.0, 500.0, 0.8), 800.0);
        // Fraction 1.5: pages are 600 long and offset by 400 * 0.5 / 2 = 100.
        assert_eq!(initial_page_offset(400.0, 1.5), 100.0);
        assert_eq!(pixels_from_page(1.0, 400.0, 1.5), 700.0);
        assert_eq!(page_from_pixels(700.0, 400.0, 1.5), 1.0);
        // Before the offset counts as page 0.
        assert_eq!(page_from_pixels(50.0, 400.0, 1.5), 0.0);
    }

    #[test]
    fn bad_input_does_not_panic() {
        assert_eq!(page_from_pixels(100.0, 0.0, 1.0), 0.0);
        assert_eq!(page_from_pixels(100.0, f64::NAN, 1.0), 0.0);
        assert_eq!(page_from_pixels(f64::NAN, 400.0, 1.0), 0.0);
        assert_eq!(page_from_pixels(400.0, 400.0, f64::NAN), 1.0);
        assert_eq!(page_from_pixels(400.0, 400.0, -2.0), 1.0);
    }

    #[test]
    fn resize_keeps_page() {
        // Page 1.5 at viewport 400 stays page 1.5 at viewport 300.
        assert_eq!(pixels_after_viewport_resize(600.0, 400.0, 300.0, 1.0, 0.0), 450.0);
        assert_eq!(pixels_after_viewport_resize(0.0, 0.0, 300.0, 1.0, 2.0), 600.0);
    }

    #[test]
    fn page_metrics() {
        let m = PageMetrics::new(FixedScrollMetrics::new(0.0, 1600.0, 600.0, 400.0), 1.0);
        assert_eq!(m.page(), 1.5);
        assert_eq!(m.position_page(), 1.5);
        let past = PageMetrics::new(m.metrics.with_pixels(1900.0), 1.0);
        assert_eq!(past.page(), 4.0);
        assert_eq!(past.extent_after(), 0.0);
        assert_eq!(past.axis_direction(), crate::AxisDirection::Down);
        assert_eq!(past.device_pixel_ratio(), 1.0);
        // A tiny viewport divides by at least 1.
        let tiny = PageMetrics::new(FixedScrollMetrics::new(0.0, 10.0, 5.0, 0.5), 1.0);
        assert_eq!(tiny.page(), 5.0);
    }
}
