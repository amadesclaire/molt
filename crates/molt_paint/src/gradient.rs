//! Gradients: Flutter's `ui.Gradient` shaders and the alignment-based
//! `LinearGradient`, `RadialGradient` and `SweepGradient` from `painting`.

use std::f64::consts::TAU;
use std::sync::Arc;

use molt_core::{Affine, Alignment, Color, Offset, Rect};

use crate::PaintError;

/// A color at a position along a gradient.
///
/// `offset` runs from `0.0` at the gradient's start to `1.0` at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorStop {
    /// Position along the gradient, `0.0..=1.0`.
    pub offset: f64,
    /// Color at that position.
    pub color: Color,
}

impl ColorStop {
    /// A stop of `color` at `offset`.
    pub const fn new(offset: f64, color: Color) -> Self {
        Self { offset, color }
    }

    /// One stop per color, spread evenly from `0.0` to `1.0`.
    ///
    /// Flutter's implied stops: color `i` of `n` sits at `i / (n - 1)`. A
    /// single color sits at `0.0`.
    pub fn evenly_spaced(colors: &[Color]) -> Arc<[ColorStop]> {
        let last = colors.len().saturating_sub(1);
        colors
            .iter()
            .enumerate()
            .map(|(i, &color)| {
                let offset = if last == 0 {
                    0.0
                } else {
                    index_to_f64(i) / index_to_f64(last)
                };
                Self::new(offset, color)
            })
            .collect()
    }

    /// Pairs `colors` with `offsets`, or spaces them evenly when `offsets`
    /// is `None`, as Flutter's gradient constructors do.
    ///
    /// # Errors
    ///
    /// [`PaintError::StopCountMismatch`] when `offsets` is given and its
    /// length differs from the number of colors. Flutter asserts here.
    pub fn from_colors(colors: &[Color], offsets: Option<&[f64]>) -> Result<Arc<[ColorStop]>, PaintError> {
        match offsets {
            None => Ok(Self::evenly_spaced(colors)),
            Some(offsets) if offsets.len() == colors.len() => Ok(colors
                .iter()
                .zip(offsets)
                .map(|(&color, &offset)| Self::new(offset, color))
                .collect()),
            Some(offsets) => Err(PaintError::StopCountMismatch {
                colors: colors.len(),
                stops: offsets.len(),
            }),
        }
    }
}

/// Converts a list index to `f64`. Gradients have a handful of stops, far
/// below where `f64` loses integer precision.
#[allow(clippy::cast_precision_loss)]
fn index_to_f64(i: usize) -> f64 {
    i as f64
}

/// What a gradient paints outside its `0.0..=1.0` range.
///
/// Mirrors Flutter's `TileMode`. The default is [`Clamp`](Self::Clamp).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TileMode {
    /// The edge colors continue forever.
    #[default]
    Clamp,
    /// The gradient repeats.
    Repeated,
    /// The gradient repeats, every other copy mirrored.
    Mirror,
    /// Nothing is painted outside the gradient's range.
    Decal,
}

/// A gradient shader in local coordinates.
///
/// Mirrors Flutter's `ui.Gradient.linear`, `ui.Gradient.radial` and
/// `ui.Gradient.sweep`. Angles are radians, clockwise on screen from the
/// positive x axis. `transform`, when set, maps the gradient's geometry
/// into the coordinates of the shape it fills, like Flutter's `matrix4`
/// argument.
#[derive(Clone, Debug, PartialEq)]
pub enum Gradient {
    /// Colors change along the line from `from` to `to`.
    Linear {
        /// Where offset `0.0` lies.
        from: Offset,
        /// Where offset `1.0` lies.
        to: Offset,
        /// The colors and where they sit.
        stops: Arc<[ColorStop]>,
        /// What happens beyond the ends.
        tile_mode: TileMode,
        /// Extra transform of the gradient geometry.
        transform: Option<Affine>,
    },
    /// Colors change with distance from `center`, offset `1.0` at `radius`.
    ///
    /// With a `focal` point this is a two-point conical gradient: offset
    /// `0.0` is the circle of `focal_radius` around `focal`, offset `1.0`
    /// the circle of `radius` around `center`.
    Radial {
        /// Center of the end circle.
        center: Offset,
        /// Radius of the end circle.
        radius: f64,
        /// Center of the start circle. `None` means `center`.
        focal: Option<Offset>,
        /// Radius of the start circle.
        focal_radius: f64,
        /// The colors and where they sit.
        stops: Arc<[ColorStop]>,
        /// What happens beyond the ends.
        tile_mode: TileMode,
        /// Extra transform of the gradient geometry.
        transform: Option<Affine>,
    },
    /// Colors change with the angle around `center`, offset `0.0` at
    /// `start_angle` and `1.0` at `end_angle`.
    Sweep {
        /// The center.
        center: Offset,
        /// Angle of offset `0.0`.
        start_angle: f64,
        /// Angle of offset `1.0`.
        end_angle: f64,
        /// The colors and where they sit.
        stops: Arc<[ColorStop]>,
        /// What happens beyond the ends.
        tile_mode: TileMode,
        /// Extra transform of the gradient geometry.
        transform: Option<Affine>,
    },
}

impl Gradient {
    /// A linear gradient from `from` to `to`.
    pub fn linear(from: Offset, to: Offset, stops: impl Into<Arc<[ColorStop]>>, tile_mode: TileMode) -> Self {
        Self::Linear {
            from,
            to,
            stops: stops.into(),
            tile_mode,
            transform: None,
        }
    }

    /// A radial gradient around `center`.
    pub fn radial(
        center: Offset,
        radius: f64,
        stops: impl Into<Arc<[ColorStop]>>,
        tile_mode: TileMode,
    ) -> Self {
        Self::Radial {
            center,
            radius,
            focal: None,
            focal_radius: 0.0,
            stops: stops.into(),
            tile_mode,
            transform: None,
        }
    }

    /// A sweep gradient around `center` from `start_angle` to `end_angle`.
    ///
    /// Flutter's defaults are `0.0` and `2 * PI`, see [`sweep_full`](Self::sweep_full).
    pub fn sweep(
        center: Offset,
        start_angle: f64,
        end_angle: f64,
        stops: impl Into<Arc<[ColorStop]>>,
        tile_mode: TileMode,
    ) -> Self {
        Self::Sweep {
            center,
            start_angle,
            end_angle,
            stops: stops.into(),
            tile_mode,
            transform: None,
        }
    }

    /// A sweep gradient once around `center`, starting on the positive x
    /// axis.
    pub fn sweep_full(center: Offset, stops: impl Into<Arc<[ColorStop]>>) -> Self {
        Self::sweep(center, 0.0, TAU, stops, TileMode::Clamp)
    }

    /// Returns a copy with a focal point. Only changes radial gradients.
    pub fn with_focal(mut self, point: Offset, radius: f64) -> Self {
        if let Self::Radial {
            focal, focal_radius, ..
        } = &mut self
        {
            *focal = Some(point);
            *focal_radius = radius;
        }
        self
    }

    /// Returns a copy whose geometry is mapped by `transform`.
    pub fn with_transform(mut self, transform: Affine) -> Self {
        *self.transform_mut() = Some(transform);
        self
    }

    /// Returns a copy with a different tile mode.
    pub fn with_tile_mode(mut self, mode: TileMode) -> Self {
        match &mut self {
            Self::Linear { tile_mode, .. }
            | Self::Radial { tile_mode, .. }
            | Self::Sweep { tile_mode, .. } => {
                *tile_mode = mode;
            }
        }
        self
    }

    /// The color stops.
    pub fn stops(&self) -> &Arc<[ColorStop]> {
        match self {
            Self::Linear { stops, .. } | Self::Radial { stops, .. } | Self::Sweep { stops, .. } => stops,
        }
    }

    /// What the gradient paints beyond its ends.
    pub fn tile_mode(&self) -> TileMode {
        match self {
            Self::Linear { tile_mode, .. }
            | Self::Radial { tile_mode, .. }
            | Self::Sweep { tile_mode, .. } => *tile_mode,
        }
    }

    /// The extra transform of the gradient geometry, if any.
    pub fn transform(&self) -> Option<Affine> {
        match self {
            Self::Linear { transform, .. }
            | Self::Radial { transform, .. }
            | Self::Sweep { transform, .. } => *transform,
        }
    }

    fn transform_mut(&mut self) -> &mut Option<Affine> {
        match self {
            Self::Linear { transform, .. }
            | Self::Radial { transform, .. }
            | Self::Sweep { transform, .. } => transform,
        }
    }
}

/// A gradient described relative to a box, resolved against a rectangle
/// when painted.
///
/// Mirrors Flutter's `LinearGradient`, `RadialGradient` and `SweepGradient`
/// from the `painting` library, as used by `BoxDecoration.gradient`.
/// [`resolve`](Self::resolve) turns it into a [`Gradient`] for a concrete
/// rectangle, like Flutter's `createShader(rect)`.
#[derive(Clone, Debug, PartialEq)]
pub enum GradientSpec {
    /// Flutter's `LinearGradient`: from `begin` to `end` within the box.
    Linear {
        /// Where offset `0.0` lies. Flutter's default is center-left.
        begin: Alignment,
        /// Where offset `1.0` lies. Flutter's default is center-right.
        end: Alignment,
        /// The colors and where they sit.
        stops: Arc<[ColorStop]>,
        /// What happens beyond the ends.
        tile_mode: TileMode,
        /// Extra transform of the resolved gradient, in the rectangle's
        /// coordinates.
        transform: Option<Affine>,
    },
    /// Flutter's `RadialGradient`.
    Radial {
        /// Center of the gradient within the box.
        center: Alignment,
        /// Radius as a fraction of the box's shorter side. Flutter's default
        /// is `0.5`.
        radius: f64,
        /// Focal point within the box, if any.
        focal: Option<Alignment>,
        /// Focal radius as a fraction of the box's shorter side.
        focal_radius: f64,
        /// The colors and where they sit.
        stops: Arc<[ColorStop]>,
        /// What happens beyond the ends.
        tile_mode: TileMode,
        /// Extra transform of the resolved gradient, in the rectangle's
        /// coordinates.
        transform: Option<Affine>,
    },
    /// Flutter's `SweepGradient`.
    Sweep {
        /// Center of the gradient within the box.
        center: Alignment,
        /// Angle of offset `0.0`.
        start_angle: f64,
        /// Angle of offset `1.0`.
        end_angle: f64,
        /// The colors and where they sit.
        stops: Arc<[ColorStop]>,
        /// What happens beyond the ends.
        tile_mode: TileMode,
        /// Extra transform of the resolved gradient, in the rectangle's
        /// coordinates.
        transform: Option<Affine>,
    },
}

impl GradientSpec {
    /// Flutter's `LinearGradient(begin, end, colors)` with implied, evenly
    /// spaced stops and [`TileMode::Clamp`].
    pub fn linear(begin: Alignment, end: Alignment, colors: &[Color]) -> Self {
        Self::Linear {
            begin,
            end,
            stops: ColorStop::evenly_spaced(colors),
            tile_mode: TileMode::Clamp,
            transform: None,
        }
    }

    /// Flutter's `RadialGradient(center, radius, colors)` with implied
    /// stops, no focal point and [`TileMode::Clamp`].
    pub fn radial(center: Alignment, radius: f64, colors: &[Color]) -> Self {
        Self::Radial {
            center,
            radius,
            focal: None,
            focal_radius: 0.0,
            stops: ColorStop::evenly_spaced(colors),
            tile_mode: TileMode::Clamp,
            transform: None,
        }
    }

    /// Flutter's `SweepGradient(center, startAngle, endAngle, colors)` with
    /// implied stops and [`TileMode::Clamp`].
    pub fn sweep(center: Alignment, start_angle: f64, end_angle: f64, colors: &[Color]) -> Self {
        Self::Sweep {
            center,
            start_angle,
            end_angle,
            stops: ColorStop::evenly_spaced(colors),
            tile_mode: TileMode::Clamp,
            transform: None,
        }
    }

    /// Returns a copy with explicit stops in place of the current ones.
    pub fn with_stops(mut self, new_stops: impl Into<Arc<[ColorStop]>>) -> Self {
        match &mut self {
            Self::Linear { stops, .. } | Self::Radial { stops, .. } | Self::Sweep { stops, .. } => {
                *stops = new_stops.into();
            }
        }
        self
    }

    /// Returns a copy with a different tile mode.
    pub fn with_tile_mode(mut self, mode: TileMode) -> Self {
        match &mut self {
            Self::Linear { tile_mode, .. }
            | Self::Radial { tile_mode, .. }
            | Self::Sweep { tile_mode, .. } => {
                *tile_mode = mode;
            }
        }
        self
    }

    /// Returns a copy with an extra transform of the resolved gradient.
    pub fn with_transform(mut self, new_transform: Affine) -> Self {
        match &mut self {
            Self::Linear { transform, .. }
            | Self::Radial { transform, .. }
            | Self::Sweep { transform, .. } => {
                *transform = Some(new_transform);
            }
        }
        self
    }

    /// Returns a copy with a focal point. Only changes radial gradients.
    pub fn with_focal(mut self, point: Alignment, radius: f64) -> Self {
        if let Self::Radial {
            focal, focal_radius, ..
        } = &mut self
        {
            *focal = Some(point);
            *focal_radius = radius;
        }
        self
    }

    /// The gradient for a box covering `rect`, like Flutter's
    /// `createShader(rect)`.
    ///
    /// Alignments become points within `rect`, and radial radii are
    /// multiplied by the shorter side of `rect`.
    pub fn resolve(&self, rect: Rect) -> Gradient {
        let shortest = rect.size().shortest_side();
        match self {
            Self::Linear {
                begin,
                end,
                stops,
                tile_mode,
                transform,
            } => Gradient::Linear {
                from: begin.within_rect(rect),
                to: end.within_rect(rect),
                stops: Arc::clone(stops),
                tile_mode: *tile_mode,
                transform: *transform,
            },
            Self::Radial {
                center,
                radius,
                focal,
                focal_radius,
                stops,
                tile_mode,
                transform,
            } => Gradient::Radial {
                center: center.within_rect(rect),
                radius: radius * shortest,
                focal: focal.map(|f| f.within_rect(rect)),
                focal_radius: focal_radius * shortest,
                stops: Arc::clone(stops),
                tile_mode: *tile_mode,
                transform: *transform,
            },
            Self::Sweep {
                center,
                start_angle,
                end_angle,
                stops,
                tile_mode,
                transform,
            } => Gradient::Sweep {
                center: center.within_rect(rect),
                start_angle: *start_angle,
                end_angle: *end_angle,
                stops: Arc::clone(stops),
                tile_mode: *tile_mode,
                transform: *transform,
            },
        }
    }
}

/// What fills a shape in place of a solid color.
///
/// Mirrors Flutter's `Shader`. Only gradients so far.
#[derive(Clone, Debug, PartialEq)]
pub enum Shader {
    /// A gradient.
    Gradient(Gradient),
}

impl From<Gradient> for Shader {
    fn from(gradient: Gradient) -> Self {
        Self::Gradient(gradient)
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    const RECT: Rect = Rect::from_ltwh(10.0, 20.0, 100.0, 50.0);

    #[test]
    fn evenly_spaced_matches_flutter_implied_stops() {
        let stops = ColorStop::evenly_spaced(&[Color::RED, Color::GREEN, Color::BLUE]);
        assert_eq!(
            &*stops,
            &[
                ColorStop::new(0.0, Color::RED),
                ColorStop::new(0.5, Color::GREEN),
                ColorStop::new(1.0, Color::BLUE),
            ]
        );
        let five = ColorStop::evenly_spaced(&[Color::BLACK; 5]);
        let offsets: Vec<f64> = five.iter().map(|s| s.offset).collect();
        assert_eq!(offsets, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(
            &*ColorStop::evenly_spaced(&[Color::RED]),
            &[ColorStop::new(0.0, Color::RED)]
        );
        assert!(ColorStop::evenly_spaced(&[]).is_empty());
    }

    #[test]
    fn explicit_offsets_pair_with_colors() {
        let stops = ColorStop::from_colors(&[Color::RED, Color::BLUE], Some(&[0.2, 0.7])).unwrap();
        assert_eq!(
            &*stops,
            &[ColorStop::new(0.2, Color::RED), ColorStop::new(0.7, Color::BLUE)]
        );
        assert_eq!(
            ColorStop::from_colors(&[Color::RED, Color::BLUE], None).unwrap(),
            ColorStop::evenly_spaced(&[Color::RED, Color::BLUE])
        );
        assert_eq!(
            ColorStop::from_colors(&[Color::RED, Color::BLUE], Some(&[0.5])),
            Err(PaintError::StopCountMismatch { colors: 2, stops: 1 })
        );
    }

    #[test]
    fn constructors_and_accessors() {
        let stops = ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]);
        let linear = Gradient::linear(
            Offset::ZERO,
            Offset::new(10.0, 0.0),
            Arc::clone(&stops),
            TileMode::Mirror,
        );
        assert_eq!(linear.stops(), &stops);
        assert_eq!(linear.tile_mode(), TileMode::Mirror);
        assert_eq!(linear.transform(), None);
        let moved = linear
            .with_transform(Affine::scale(2.0, 1.0))
            .with_tile_mode(TileMode::Decal);
        assert_eq!(moved.transform(), Some(Affine::scale(2.0, 1.0)));
        assert_eq!(moved.tile_mode(), TileMode::Decal);

        let radial = Gradient::radial(Offset::new(5.0, 5.0), 3.0, Arc::clone(&stops), TileMode::Clamp)
            .with_focal(Offset::new(4.0, 4.0), 1.0);
        let Gradient::Radial {
            focal, focal_radius, ..
        } = &radial
        else {
            panic!("expected radial");
        };
        assert_eq!(*focal, Some(Offset::new(4.0, 4.0)));
        assert_eq!(*focal_radius, 1.0);

        // A focal point means nothing to a sweep.
        let sweep = Gradient::sweep_full(Offset::ZERO, stops);
        assert_eq!(sweep.clone().with_focal(Offset::ZERO, 1.0), sweep);
        let Gradient::Sweep {
            start_angle,
            end_angle,
            tile_mode,
            ..
        } = sweep
        else {
            panic!("expected sweep");
        };
        assert_eq!((start_angle, end_angle, tile_mode), (0.0, TAU, TileMode::Clamp));
        assert_eq!(TileMode::default(), TileMode::Clamp);
    }

    #[test]
    fn linear_spec_resolves_alignments_in_rect() {
        let spec = GradientSpec::linear(
            Alignment::TOP_LEFT,
            Alignment::BOTTOM_RIGHT,
            &[Color::RED, Color::BLUE],
        );
        let Gradient::Linear {
            from,
            to,
            stops,
            tile_mode,
            transform,
        } = spec.resolve(RECT)
        else {
            panic!("expected linear");
        };
        assert_eq!(from, Offset::new(10.0, 20.0));
        assert_eq!(to, Offset::new(110.0, 70.0));
        assert_eq!(stops, ColorStop::evenly_spaced(&[Color::RED, Color::BLUE]));
        assert_eq!(tile_mode, TileMode::Clamp);
        assert_eq!(transform, None);

        let centered = GradientSpec::linear(Alignment::CENTER_LEFT, Alignment::CENTER_RIGHT, &[Color::RED])
            .resolve(RECT);
        let Gradient::Linear { from, to, .. } = centered else {
            panic!("expected linear");
        };
        assert_eq!(from, Offset::new(10.0, 45.0));
        assert_eq!(to, Offset::new(110.0, 45.0));
    }

    #[test]
    fn radial_spec_scales_by_shortest_side() {
        let spec = GradientSpec::radial(Alignment::CENTER, 0.5, &[Color::RED, Color::BLUE])
            .with_focal(Alignment::TOP_LEFT, 0.1)
            .with_tile_mode(TileMode::Repeated)
            .with_transform(Affine::rotate(PI));
        let Gradient::Radial {
            center,
            radius,
            focal,
            focal_radius,
            tile_mode,
            transform,
            ..
        } = spec.resolve(RECT)
        else {
            panic!("expected radial");
        };
        assert_eq!(center, Offset::new(60.0, 45.0));
        assert_eq!(radius, 25.0);
        assert_eq!(focal, Some(Offset::new(10.0, 20.0)));
        assert_eq!(focal_radius, 5.0);
        assert_eq!(tile_mode, TileMode::Repeated);
        assert_eq!(transform, Some(Affine::rotate(PI)));
    }

    #[test]
    fn sweep_spec_keeps_angles_and_explicit_stops() {
        let stops = ColorStop::from_colors(&[Color::RED, Color::BLUE], Some(&[0.25, 0.75])).unwrap();
        let spec = GradientSpec::sweep(Alignment::BOTTOM_RIGHT, 0.5, 1.5, &[Color::GREEN])
            .with_stops(Arc::clone(&stops));
        assert_eq!(
            spec.resolve(RECT),
            Gradient::sweep(Offset::new(110.0, 70.0), 0.5, 1.5, stops, TileMode::Clamp)
        );
        // Focal points only apply to radial gradients.
        assert_eq!(spec.clone().with_focal(Alignment::CENTER, 1.0), spec);
    }

    #[test]
    fn shader_from_gradient() {
        let g = Gradient::sweep_full(Offset::ZERO, ColorStop::evenly_spaced(&[Color::RED]));
        assert_eq!(Shader::from(g.clone()), Shader::Gradient(g));
    }
}
