//! The shadow model behind [`Canvas::draw_shadow`](crate::Canvas::draw_shadow).
//!
//! Flutter's `drawShadow` asks Skia for a physically based shadow of an
//! arbitrary path: an ambient shadow all around and a spot shadow cast by a
//! light above the screen. molt approximates both with blurred copies of
//! the shape, placed by the path's bounds:
//!
//! - ambient: the path's bounds, unshifted, blurred with a sigma of
//!   `elevation / 4`, in the shadow color with its alpha scaled by
//!   [`AMBIENT_ALPHA`]
//! - spot: the path's bounds moved down by `elevation / 2`, blurred with a
//!   sigma of `elevation / 2`, alpha scaled by [`SPOT_ALPHA`]
//!
//! Each layer's `rect` is where the path's bounds land. A backend draws the
//! layer as the path's own shape moved by the same amount when the path is
//! a rectangle, rounded rectangle or oval ([`Path::as_rect`],
//! [`Path::as_rrect`], [`Path::as_oval`]), so a circle casts a round
//! shadow. Any other path casts the shadow of its bounding box (the blur
//! hides much of that at larger elevations).
//!
//! Limits: the light does not move with the shape's position on screen, and
//! an opaque occluder is not treated differently from a transparent one:
//! the shadow is always drawn in full, which is what a transparent occluder
//! needs and is hidden by an opaque one.
//!
//! [`Path::as_rect`]: crate::Path::as_rect
//! [`Path::as_rrect`]: crate::Path::as_rrect
//! [`Path::as_oval`]: crate::Path::as_oval

use molt_core::{Color, Offset, Rect};

/// How much the ambient shadow scales the shadow color's alpha.
pub const AMBIENT_ALPHA: f32 = 0.2;

/// How much the spot shadow scales the shadow color's alpha.
pub const SPOT_ALPHA: f32 = 0.3;

/// One blurred layer of a shadow, placed by the bounds of the shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLayer {
    /// Where the shape's bounds land before blurring, in local
    /// coordinates.
    pub rect: Rect,
    /// The color it is drawn with.
    pub color: Color,
    /// Standard deviation of the blur, in local logical pixels.
    pub sigma: f64,
}

impl ShadowLayer {
    /// The area the blurred rectangle visibly covers: `rect` grown by three
    /// sigmas.
    pub fn bounds(&self) -> Rect {
        self.rect.inflate(3.0 * self.sigma)
    }
}

/// The ambient and spot layers of the shadow of a shape with bounds
/// `bounds` at `elevation`, in `color`.
///
/// The ambient layer is `bounds` blurred with a sigma of `elevation / 4`,
/// its alpha scaled by [`AMBIENT_ALPHA`]. The spot layer is `bounds` moved
/// down by `elevation / 2`, blurred with a sigma of `elevation / 2`, its
/// alpha scaled by [`SPOT_ALPHA`]. A backend draws each layer in the
/// path's own shape when the path is a rectangle, rounded rectangle or
/// oval, and as the blurred bounding box otherwise.
///
/// Gives no layers when `elevation` is not above zero or not finite.
pub fn shadow_layers(bounds: Rect, color: Color, elevation: f64) -> Vec<ShadowLayer> {
    if !(elevation.is_finite() && elevation > 0.0) {
        return Vec::new();
    }
    vec![
        ShadowLayer {
            rect: bounds,
            color: color.scale_alpha(AMBIENT_ALPHA),
            sigma: elevation / 4.0,
        },
        ShadowLayer {
            rect: bounds.shift(Offset::new(0.0, elevation / 2.0)),
            color: color.scale_alpha(SPOT_ALPHA),
            sigma: elevation / 2.0,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_and_spot() {
        let bounds = Rect::from_ltwh(10.0, 10.0, 50.0, 30.0);
        let layers = shadow_layers(bounds, Color::BLACK, 8.0);
        assert_eq!(
            layers,
            vec![
                ShadowLayer {
                    rect: bounds,
                    color: Color::BLACK.scale_alpha(AMBIENT_ALPHA),
                    sigma: 2.0,
                },
                ShadowLayer {
                    rect: Rect::from_ltwh(10.0, 14.0, 50.0, 30.0),
                    color: Color::BLACK.scale_alpha(SPOT_ALPHA),
                    sigma: 4.0,
                },
            ]
        );
        assert_eq!(layers[1].bounds(), Rect::from_ltrb(-2.0, 2.0, 72.0, 56.0));
    }

    #[test]
    fn no_elevation_no_shadow() {
        let bounds = Rect::from_ltwh(0.0, 0.0, 1.0, 1.0);
        for elevation in [0.0, -3.0, f64::NAN, f64::INFINITY] {
            assert!(shadow_layers(bounds, Color::BLACK, elevation).is_empty());
        }
    }
}
